// SPDX-License-Identifier: MIT
//! Validate the small PNG subset produced by the two pinned Chrome viewports
//! before any screenshot enters a receipt or a WebView. Never decompress
//! metadata, accept an animation, or allocate from untrusted dimensions.
use super::*;
use flate2::{Decompress, FlushDecompress, Status};

fn ensure(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
fn word(data: &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(data.try_into().map_err(|_| BAD)?))
}
pub(super) fn verify_png(file: &[u8], size: [u32; 2]) -> Result<()> {
    ensure(VIEWS.contains(&size) && file.len() <= 1024 * 1024)?;
    let mut tail = file.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or(BAD)?;
    let mut stride = 0;
    let mut compressed = Vec::new();
    let mut fields = std::collections::HashSet::<[u8; 4]>::new();
    loop {
        ensure(tail.len() >= 12)?;
        let count = word(&tail[..4])? as usize;
        ensure(count <= tail.len() - 12)?;
        let tag = &tail[4..8];
        let body = &tail[8..8 + count];
        ensure(crc32fast::hash(&tail[4..8 + count]) == word(&tail[8 + count..12 + count])?)?;
        tail = &tail[12 + count..];
        if stride == 0 {
            ensure(
                tag == b"IHDR"
                    && count == 13
                    && word(&body[..4])? == size[0]
                    && word(&body[4..8])? == size[1]
                    && body[8] == 8
                    && matches!(body[9], 2 | 6)
                    && body[10..] == [0, 0, 0],
            )?;
            stride = 1 + size[0] as usize * if body[9] == 2 { 3 } else { 4 };
        } else if tag == b"IDAT" {
            compressed.extend_from_slice(body);
        } else if tag == b"IEND" {
            ensure(count == 0 && tail.is_empty() && !compressed.is_empty())?;
            break;
        } else {
            ensure(
                compressed.is_empty()
                    && fields.insert(tag.try_into().map_err(|_| BAD)?)
                    && match tag {
                        b"sRGB" => count == 1 && body[0] <= 3,
                        b"gAMA" => count == 4,
                        b"cHRM" => count == 32,
                        b"pHYs" => count == 9 && body[8] <= 1,
                        _ => false,
                    },
            )?;
        }
    }
    let expected = stride * size[1] as usize;
    let mut pixels = vec![0u8; expected + 1];
    let mut z = Decompress::new(true);
    let status = z
        .decompress(&compressed, &mut pixels, FlushDecompress::Finish)
        .map_err(|_| BAD)?;
    ensure(
        status == Status::StreamEnd
            && z.total_in() == compressed.len() as u64
            && z.total_out() == expected as u64
            && pixels[..expected]
                .chunks_exact(stride)
                .all(|scan| scan[0] <= 4),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn chunk(tag: &[u8], data: &[u8]) -> Vec<u8> {
        let mut c = (data.len() as u32).to_be_bytes().to_vec();
        c.extend(tag);
        c.extend(data);
        c.extend(crc32fast::hash(&c[4..]).to_be_bytes());
        c
    }

    #[test]
    fn reject_crc_polyglots_metadata_and_oversized_payloads() {
        let size = VIEWS[1];
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(size[0], size[1])
            .write_to(&mut buffer, image::ImageFormat::Png)
            .unwrap();
        let raw = buffer.into_inner();
        verify_png(&raw, size).unwrap();
        assert!(verify_png(&raw, VIEWS[0]).is_err());
        let mut corrupted = raw.clone();
        corrupted[30] ^= 0x80;
        assert!(verify_png(&corrupted, size).is_err());
        let mut bad = raw.clone();
        bad.extend(b"extra");
        assert!(verify_png(&bad, size).is_err());
        for extra in [
            chunk(b"iTXt", b"untrusted"),
            chunk(b"pHYs", &[0; 60]),
            chunk(b"acTL", &[0; 8]),
            chunk(b"IDAT", b"oversized"),
        ] {
            let mut bad = raw.clone();
            bad.splice(33..33, extra);
            assert!(verify_png(&bad, size).is_err());
        }
        let mut trailing = raw.clone();
        trailing.splice(raw.len() - 12..raw.len() - 12, chunk(b"IDAT", b"bad"));
        assert!(verify_png(&trailing, size).is_err());
        for end in [0, 3, 7, 8, 31, 32, 40, raw.len() - 1] {
            assert!(verify_png(&raw[..end], size).is_err());
        }
    }
}
