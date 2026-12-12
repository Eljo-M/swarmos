// SPDX-License-Identifier: MIT
use crate::proof::{hash, Result};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Serialize, Debug)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub bytes: u64,
    pub parts: usize,
    #[serde(skip)]
    pub path: PathBuf,
}
fn list(dir: &Path) -> Vec<PathBuf> {
    if dir.is_symlink() {
        return Vec::new();
    }
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .take(2048)
        .collect()
}
fn add(files: &mut Vec<Model>, file: &Path, provider: &str, display: Option<String>) {
    let Some(name) = file.file_name().and_then(|f| f.to_str()) else {
        return;
    };
    let lower = name.to_ascii_lowercase();
    if file.is_symlink()
        || !file.is_file()
        || lower.starts_with("mmproj")
        || lower.contains("vocab-")
        || lower.contains("qwen-image")
        || lower.starts_with("z-image")
        || lower.contains("clip-vit")
        || lower.contains("projector")
    {
        return;
    }
    let mut size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut parts = 1;
    let mut title = name.trim_end_matches(".gguf").to_string();
    if let Some((front, number)) = title.rsplit_once("-of-") {
        if let Some((stem, first)) = front.rsplit_once('-') {
            if number.len() == 5 && first.len() == 5 && number.chars().all(|c| c.is_ascii_digit()) {
                if first != "00001" {
                    return;
                }
                parts = number.parse().unwrap_or(0);
                if !(1..=128).contains(&parts) {
                    return;
                }
                for i in 2..=parts {
                    let shard = file.with_file_name(format!("{stem}-{i:05}-of-{number}.gguf"));
                    if !shard.is_file() || shard.is_symlink() {
                        return;
                    }
                    size = size.saturating_add(shard.metadata().map(|m| m.len()).unwrap_or(0));
                }
                title = stem.to_string()
            }
        }
    }
    if size == 0 {
        return;
    }
    let id = hash(file.to_string_lossy().to_lowercase());
    if files.iter().any(|m| m.id == id) {
        return;
    }
    files.push(Model {
        id,
        label: display.unwrap_or(title),
        provider: provider.into(),
        bytes: size,
        parts,
        path: file.to_path_buf(),
    })
}
fn gguf(dir: &Path, level: u8, origin: &str, out: &mut Vec<Model>, left: &mut usize) {
    if level == 0 || *left == 0 || dir.is_symlink() {
        return;
    }
    *left -= 1;
    for f in list(dir) {
        if f.is_symlink() {
            continue;
        }
        if f.is_dir() {
            if !matches!(
                f.file_name().and_then(|v| v.to_str()),
                Some("blobs" | "refs" | ".git" | ".cache" | "manifests")
            ) {
                gguf(&f, level - 1, origin, out, left)
            }
        } else if f
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gguf"))
        {
            add(out, &f, origin, None)
        }
    }
}
fn ollama(root: &Path, out: &mut Vec<Model>) {
    if root.is_symlink() || root.join("blobs").is_symlink() {
        return;
    }
    let mut queue = vec![root.join("manifests")];
    for _ in 0..768 {
        let Some(f) = queue.pop() else { break };
        if f.is_symlink() {
            continue;
        }
        if f.is_dir() {
            queue.extend(list(&f));
            continue;
        }
        if !f
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 1024 * 1024)
        {
            continue;
        }
        let Some(v) = fs::read(&f)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        else {
            continue;
        };
        let Some(layers) = v["layers"].as_array() else {
            continue;
        };
        for l in layers {
            if l["mediaType"] != "application/vnd.ollama.image.model" {
                continue;
            }
            let Some(d) = l["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")) else {
                continue;
            };
            if d.len() != 64 || !d.bytes().all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let file = root.join("blobs").join(format!("sha256-{d}"));
            let model = f
                .parent()
                .and_then(|p| p.file_name())
                .unwrap_or_default()
                .to_string_lossy();
            let tag = f.file_name().unwrap_or_default().to_string_lossy();
            add(out, &file, "Ollama", Some(format!("{model}:{tag}")))
        }
    }
}
pub fn discover() -> Vec<Model> {
    let mut out = vec![];
    let mut hubs = BTreeSet::new();
    let here = std::env::current_exe().unwrap_or_default();
    if let Some(p) = here.parent() {
        gguf(&p.join("models"), 2, "Bundled", &mut out, &mut 64)
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let oroot = home.join(".ollama/models");
        ollama(&oroot, &mut out);
        hubs.insert(home.join(".cache/huggingface/hub"));
        for (name, path) in [
            ("LM Studio", ".lmstudio/models"),
            ("Unsloth", ".unsloth/studio/models"),
            ("Downloads", "Downloads"),
        ] {
            gguf(
                &home.join(path),
                if name == "Downloads" { 1 } else { 4 },
                name,
                &mut out,
                &mut 180,
            )
        }
    }
    for var in ["OLLAMA_MODELS", "HF_HOME", "HF_HUB_CACHE"] {
        if let Some(d) = std::env::var_os(var).map(PathBuf::from) {
            if !d.is_absolute() || d.to_string_lossy().starts_with('\\') {
                continue;
            }
            match var {
                "OLLAMA_MODELS" => ollama(&d, &mut out),
                "HF_HOME" => {
                    hubs.insert(d.join("hub"));
                }
                _ => {
                    hubs.insert(d);
                }
            }
        }
    }
    for h in hubs {
        gguf(&h, 6, "Hugging Face", &mut out, &mut 480)
    }
    out.sort_by_key(|m| {
        (
            m.provider != "Bundled",
            m.provider != "Ollama",
            m.label.to_lowercase(),
        )
    });
    out
}
pub fn browse(folder: bool) -> Result<Vec<Model>> {
    let mut out = vec![];
    if folder {
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("Locate the Ollama models folder or a GGUF library")
            .pick_folder()
        {
            crate::audit::directory(&dir)?;
            ollama(&dir, &mut out);
            gguf(&dir, 6, "Folder", &mut out, &mut 512);
        }
    } else if let Some(file) = rfd::FileDialog::new()
        .add_filter("GGUF", &["gguf"])
        .pick_file()
    {
        crate::audit::directory(file.parent().ok_or("Pick a local model")?)?;
        add(&mut out, &file, "Selected", None)
    }
    Ok(out)
}
#[test]
fn inventory_does_not_load() {
    let root = std::env::temp_dir().join(crate::audit::token());
    let man = root.join("manifests/registry.ollama.ai/library/example");
    fs::create_dir_all(&man).unwrap();
    fs::create_dir(root.join("blobs")).unwrap();
    let d = "a".repeat(64);
    fs::write(man.join("test"),serde_json::to_vec(&serde_json::json!({"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":format!("sha256:{d}")}]})).unwrap()).unwrap();
    fs::write(
        root.join("blobs").join(format!("sha256-{d}")),
        b"metadata-only",
    )
    .unwrap();
    for n in [
        "example-00001-of-00002.gguf",
        "example-00002-of-00002.gguf",
        "mmproj.gguf",
        "missing-00001-of-00002.gguf",
    ] {
        fs::write(root.join(n), b"metadata").unwrap()
    }
    let mut found = vec![];
    ollama(&root, &mut found);
    gguf(&root, 2, "Test", &mut found, &mut 10);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].label, "example:test");
    assert_eq!(found[1].bytes, 16);
}
