// SPDX-License-Identifier: MIT
use super::*;

fn chunk(tag: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut out = (content.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(tag);
    out.extend_from_slice(content);
    out.extend_from_slice(&crc32fast::hash(&out[4..]).to_be_bytes());
    out
}

#[test]
fn indexed_powerpoint_samples_and_profile() {
    use std::io::Write;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    // A true two-colour image. Sub reconstruction reaches index two
    // although every compressed-row input sample is zero or one.
    let mut row = vec![0; SIZE[0] as usize + 1];
    row[0] = 1;
    row[40] = 1;
    row[80] = 1;
    for _ in 0..SIZE[1] {
        encoder.write_all(&row).unwrap();
    }
    let data = encoder.finish().unwrap();
    let palette = chunk(b"PLTE", &[8, 8, 8, 8, 8, 8, 220, 230, 240]);
    let profile = chunk(b"sRGB", &[0]);
    let make = |metadata: &[u8]| {
        [
            b"\x89PNG\r\n\x1a\n".to_vec(),
            chunk(b"IHDR", &[0, 0, 6, 64, 0, 0, 3, 132, 8, 3, 0, 0, 0]),
            profile.clone(),
            chunk(b"gAMA", &45455u32.to_be_bytes()),
            metadata.to_vec(),
            chunk(b"pHYs", &[0, 0, 18, 116, 0, 0, 18, 116, 1]),
            chunk(b"IDAT", &data),
            chunk(b"IEND", &[]),
        ]
        .concat()
    };
    image_check(&make(&palette)).unwrap();
    for metadata in [
        vec![],
        chunk(b"PLTE", &[]),
        chunk(b"PLTE", &[0; 10]),
        chunk(b"PLTE", &[0; 771]),
        chunk(b"PLTE", &[0, 0, 0, 255, 255, 255]),
        [palette.clone(), palette.clone()].concat(),
        [profile.clone(), palette.clone()].concat(),
        [palette.clone(), chunk(b"bKGD", &[3])].concat(),
        [palette.clone(), chunk(b"cHRM", &[0; 32])].concat(),
        [palette.clone(), chunk(b"iTXt", b"note")].concat(),
    ] {
        assert!(image_check(&make(&metadata)).is_err());
    }
    let mut extra = data;
    extra.push(0);
    assert!(indexed_samples(&extra, 3).is_err());
}

#[test]
#[ignore = "requires the three pinned synthetic direct-render fixtures, no Office invocation"]
fn synthetic_render_regression() {
    let dir = std::path::PathBuf::from(std::env::var_os("SWARM_SLIDE_FIXTURE").unwrap());
    for (i, digest) in [
        "01a6f92fa2bdb81ace90a3737369629316ab6e26b27de2d5c92f0f9fbfbe0d1f",
        "d46abee7c5328890df3feafae989c4fa4d47c48a5eee15095208533e4027b0a5",
        "636189d44356a47490f037bd5c0c833295c8d34bbfde2f64fffaf8f386b2f08f",
    ]
    .iter()
    .enumerate()
    {
        picture(&dir, i + 1, digest).unwrap();
    }
}

fn image(filled: bool) -> Vec<u8> {
    let mut canvas = image::RgbImage::new(SIZE[0], SIZE[1]);
    if filled {
        for x in 10..400 {
            canvas.put_pixel(x, 50, image::Rgb([60, 120, 50]));
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    canvas.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn reject_blank_broken_and_polyglot_images() {
    image_check(&image(true)).unwrap();
    assert!(image_check(&image(false)).is_err());
    let mut data = image(true);
    data.push(0);
    assert!(image_check(&data).is_err());
    data.pop();
    data[30] ^= 1;
    assert!(image_check(&data).is_err());
    for n in 0..45 {
        assert!(image_check(&data[..n]).is_err());
    }
}

#[test]
fn closed_requires_every_ordered_file_and_the_original_source() {
    let dir = std::env::temp_dir().join(format!("swarmos-render-{}", token()));
    fs::create_dir(&dir).unwrap();
    let mut p = Progress::default();
    let digest = hash("input");
    let open = format!("powerpoint|open|1|{digest}");
    let close = format!("powerpoint|closed|1|{digest}");
    let raster = image(true);
    let slide = format!("powerpoint|slide|1|{}", hash(&raster));
    let mut step = |line: &str| p.receive(line, &dir, &digest, 1);
    assert!(step(&slide).is_err());
    assert!(step(&open.replace("|1|", "|2|")).is_err());
    assert!(step(&open.replace(&digest, &hash("changed"))).is_err());
    assert!(step(&open).is_ok());
    assert!(step(&open).is_err());
    assert!(step(&close).is_err());
    assert!(step(&slide).is_err());
    let file = dir.join("Slide-01.png");
    create(&file, &raster).unwrap();
    assert!(step(&slide.replace("|1|", "|2|")).is_err());
    assert!(step(&slide.replace(&hash(&raster), &hash("other"))).is_err());
    assert!(step(&slide).is_ok());
    assert!(step(&slide).is_err());
    assert!(step(&close).is_ok());
    assert!(step(&close).is_err());
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}
