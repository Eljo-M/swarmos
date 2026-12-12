// SPDX-License-Identifier: MIT
//! A single public index and a fixed set of thumbnail origins. No model output,
//! HTML, redirect or image metadata is ever interpreted as an instruction.
use super::*;
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, ImageFormat, ImageReader, Limits};
use reqwest::{blocking::Client, Url};
use serde_json::Value;
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};

pub(super) const BUSY: &str = "The image service is busy. Please try again later.";
const BLOCK: &str =
    "Choose a short, public photo subject without addresses, account details or search operators.";
pub(super) fn check(r: &Request) -> Result<()> {
    let q = &r.query;
    if !(1..=12).contains(&r.count) || !(1..=r.count).contains(&r.workers) {
        return Err("Choose between 1 and 12 pictures and at most one worker per picture.".into());
    }
    if q.trim() != q
        || q.chars().count() > 88
        || !q.chars().any(char::is_alphabetic)
        || q.split_whitespace().count() > 12
        || q.split_whitespace().any(|w| w.len() > 48)
        || !q.chars().all(|c| c.is_alphanumeric() || " -'’".contains(c))
        || q.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() > 5)
        || q.contains("  ")
        || !q.starts_with(char::is_alphanumeric)
        || q.split(|c: char| !c.is_alphanumeric()).any(|w| {
            matches!(
                w.to_lowercase().as_str(),
                "password"
                    | "passphrase"
                    | "credentials"
                    | "apikey"
                    | "bearer"
                    | "secret"
                    | "private"
                    | "token"
                    | "sk"
                    | "ssn"
                    | "mailto"
                    | "porn"
                    | "nsfw"
                    | "nude"
                    | "nudes"
            )
        })
    {
        return Err(BLOCK.into());
    }
    Ok(())
}
pub(super) fn client() -> Result<Client> {
    Client::builder()
        .user_agent(
            "SwarmOSDesktop/0.1 (https://github.com/Eljo-M/swarmos; independent research client)",
        )
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(16))
        .build()
        .map_err(|_| "Could not start the secure image client.".into())
}
pub(super) fn allowed(url: &str, source: bool) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    if url.len() > 2000
        || u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || url != u.as_str()
        || url.contains(['"', '\\', '<', '>', ' '])
        || url.to_lowercase().contains("%00")
    {
        return false;
    }
    if source {
        u.host_str() == Some("commons.wikimedia.org")
            && u.path().starts_with("/wiki/File:")
            && u.path().len() > 11
    } else {
        matches!(
            u.host_str(),
            Some("upload.wikimedia.org" | "thumb.wikimedia.org")
        ) && u.path().starts_with("/wikipedia/commons/")
            && [".jpg", ".jpeg", ".png"]
                .iter()
                .any(|ext| u.path().to_lowercase().ends_with(ext))
    }
}
fn read(client: &Client, url: Url, index: bool, stop: &AtomicBool) -> Result<Vec<u8>> {
    running(stop)?;
    let limit = if index {
        3 * 1024 * 1024
    } else {
        4 * 1024 * 1024
    };
    let mut res = client
        .get(url)
        .header(
            "Accept",
            if index {
                "application/json"
            } else {
                "image/jpeg, image/png"
            },
        )
        .send()
        .map_err(|_| "Could not reach Wikimedia Commons. Check the connection.")?;
    running(stop)?;
    if matches!(res.status().as_u16(), 429 | 503) {
        return Err(BUSY.into());
    }
    if res.status().as_u16() != 200 {
        return Err(format!(
            "Wikimedia returned HTTP {}.",
            res.status().as_u16()
        ));
    }
    let mime = res
        .headers()
        .get("content-type")
        .and_then(|m| m.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    if (index && mime != "application/json")
        || (!index && !matches!(mime, "image/jpeg" | "image/png"))
        || res.content_length().is_some_and(|n| n > limit as u64)
    {
        return Err("Unexpected Wikimedia response type or size.".into());
    }
    let mut data = Vec::new();
    let mut part = [0; 16384];
    loop {
        running(stop)?;
        let n = res
            .read(&mut part)
            .map_err(|_| "The Wikimedia response was interrupted.")?;
        if n == 0 {
            break;
        }
        if data.len() + n > limit {
            return Err("Response too large.".into());
        }
        data.extend_from_slice(&part[..n])
    }
    Ok(data)
}
pub(super) fn lookup(c: &Client, q: &str, stop: &AtomicBool) -> Result<Vec<Candidate>> {
    let mut url =
        Url::parse("https://commons.wikimedia.org/w/api.php").map_err(|_| "Invalid index")?;
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("generator", "search"),
        ("gsrsearch", &format!("{q} filetype:bitmap")),
        ("gsrnamespace", "6"),
        ("gsrlimit", "50"),
        ("prop", "imageinfo"),
        ("iiprop", "url|mime|size|sha1|extmetadata"),
        (
            "iiextmetadatafilter",
            "LicenseShortName|Artist|ImageDescription",
        ),
        ("iiurlwidth", "960"),
    ]);
    let raw = read(c, url, true, stop)?;
    let value: Value =
        serde_json::from_slice(&raw).map_err(|_| "Wikimedia returned an unreadable response.")?;
    if value.get("error").is_some() {
        return Err("The Wikimedia search was rejected.".into());
    }
    Ok(candidates(&value, q))
}
fn strip(value: &str, n: usize) -> String {
    let mut tag = false;
    let plain=value.chars().take(4000).filter(|ch|{
        match *ch{'<'=>{tag=true;false},'>'=>{tag=false;false},_=>!tag&&!ch.is_control()&&!matches!(*ch,'\u{202a}'..='\u{202e}'|'\u{200b}'..='\u{200f}'|'\u{2060}'..='\u{206f}')}
    }).collect::<String>().replace("&amp;","&").replace("&quot;","\"").replace("&#39;","'").replace("&nbsp;"," ");
    plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(n)
        .collect()
}
fn terms(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .map(|v| {
            if v.len() > 4 && v.ends_with("ies") {
                format!("{}y", &v[..v.len() - 3])
            } else if v.len() > 3 && v.ends_with('s') && !v.ends_with("ss") {
                v[..v.len() - 1].into()
            } else {
                v.into()
            }
        })
        .collect()
}
// Use names in the index to disambiguate everyday synonyms without
// broadening what is sent to the search provider.
fn related(w: &str) -> &'static [&'static str] {
    match w {
        "bunny" => &["rabbit", "lapin"],
        "rabbit" => &["bunny", "lapin"],
        "puppy" => &["pup"],
        "kitten" => &["kitty"],
        "pup" => &["puppy"],
        "airplane" | "aeroplane" => &["plane", "aircraft"],
        "aircraft" => &["airplane", "aeroplane"],
        "car" => &["automobile"],
        "bicycle" => &["bike"],
        "automobile" => &["car"],
        "orca" => &["killerwhale"],
        "cougar" => &["puma"],
        "puma" => &["cougar"],
        _ => &[],
    }
}
fn candidates(v: &Value, q: &str) -> Vec<Candidate> {
    let Some(pages) = v["query"]["pages"].as_array() else {
        return vec![];
    };
    let mut ordered = pages.iter().take(50).collect::<Vec<_>>();
    ordered.sort_by_key(|p| p["index"].as_u64().unwrap_or(999));
    let mut sources = HashSet::new();
    let mut urls = HashSet::new();
    let mut hashes = HashSet::new();
    let mut series = HashSet::new();
    let words = terms(q);
    let mut ranked = vec![];
    for page in ordered {
        let info = &page["imageinfo"][0];
        if !matches!(info["mime"].as_str(), Some("image/jpeg" | "image/png")) || page["ns"] != 6 {
            continue;
        }
        let title = page["title"]
            .as_str()
            .unwrap_or_default()
            .strip_prefix("File:")
            .unwrap_or_default();
        let title = strip(title.rsplit_once('.').map_or(title, |p| p.0), 140);
        let meta = |name: &str, n| {
            strip(
                info["extmetadata"][name]["value"]
                    .as_str()
                    .unwrap_or_default(),
                n,
            )
        };
        let license = meta("LicenseShortName", 70);
        let author = meta("Artist", 130);
        let description = meta("ImageDescription", 450);
        let lower = title.to_lowercase();
        if title.is_empty()
            || license.is_empty()
            || author.is_empty()
            || [
                " illustration",
                "cartoon",
                "logo",
                "icon",
                "nudity",
                "pornograph",
                "explicit sex",
                "erotic",
                "sexual",
                "naked",
                "nsfw",
                "nude ",
                "diagram",
                "screenshot",
                "watermark",
                "collage",
                "photomontage",
                "(map)",
            ]
            .iter()
            .any(|word| lower.contains(word))
        {
            continue;
        }
        let names = terms(&title);
        let tags = terms(&description);
        let relevance = words
            .iter()
            .map(|w| {
                if names.contains(w) {
                    3
                } else if tags.contains(w) {
                    2
                } else if names.iter().any(|n| related(w).contains(&n.as_str()))
                    && !names.iter().any(|n| {
                        matches!(
                            n.as_str(),
                            "hole" | "den" | "footprint" | "track" | "statue" | "plush" | "toy"
                        )
                    })
                {
                    1
                } else {
                    0
                }
            })
            .sum::<usize>();
        if relevance == 0 {
            continue;
        }
        let src = info["descriptionurl"].as_str().unwrap_or_default();
        let thumb = info["thumburl"]
            .as_str()
            .unwrap_or("")
            .split('?')
            .next()
            .unwrap_or_default();
        let digest = info["sha1"].as_str().unwrap_or("");
        if !allowed(src, true)
            || !allowed(thumb, false)
            || digest.is_empty()
            || !sources.insert(src)
            || !urls.insert(thumb)
            || !hashes.insert(digest)
        {
            continue;
        }
        let stem = names
            .iter()
            .filter(|n| !n.chars().all(char::is_numeric))
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let repeat = !series.insert(stem);
        let rank = page["index"].as_u64().unwrap_or(999);
        let score = (repeat, usize::MAX - relevance, rank);
        ranked.push((
            score,
            Candidate {
                title,
                license,
                author,
                source: src.to_owned(),
                thumbnail: thumb.to_owned(),
            },
        ))
    }
    ranked.sort_by_key(|p| p.0);
    ranked.into_iter().map(|p| p.1).collect()
}

pub(super) struct Picture {
    pub data: Vec<u8>,
    pub input_hash: String,
    pub finger: u64,
    pub width: u32,
    pub height: u32,
}
pub(super) fn fetch(c: &Client, url: &str, stop: &AtomicBool) -> Result<Picture> {
    if !allowed(url, false) {
        return Err("Unapproved photo host.".into());
    }
    let data = read(
        c,
        Url::parse(url).map_err(|_| "Invalid thumbnail")?,
        false,
        stop,
    )?;
    running(stop)?;
    decode(&data)
}
fn decode(raw: &[u8]) -> Result<Picture> {
    let fmt = image::guess_format(raw).map_err(|_| "Unrecognized file.")?;
    if !matches!(fmt, ImageFormat::Jpeg | ImageFormat::Png) {
        return Err("Unsupported file type.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(raw), fmt);
    reader.limits(limits);
    let mut pic = reader
        .decode()
        .map_err(|_| "Image rejected during decoding.")?;
    if pic.width().min(pic.height()) < 96 {
        return Err("Thumbnail too small.".into());
    }
    let tiny = pic.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut finger = 0u64;
    for row in tiny.rows() {
        for (a, b) in row.clone().zip(row.skip(1)) {
            finger = (finger << 1) | u64::from(a[0] > b[0]);
        }
    }
    if pic.width().max(pic.height()) > 960 {
        pic = pic.resize(960, 960, FilterType::Triangle)
    }
    let mut data = vec![];
    JpegEncoder::new_with_quality(&mut data, 89)
        .encode_image(&pic.to_rgb8())
        .map_err(|_| "Image conversion failed.")?;
    Ok(Picture {
        data,
        input_hash: hash(raw),
        finger,
        width: pic.width(),
        height: pic.height(),
    })
}
