//! A minimal PNG writer, so saving a frame needs no image library.
//!
//! The pixel data is stored uncompressed. Files are large, and that is fine
//! for the occasional screenshot.

use std::io::{self, Write};

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in chunks.iter().flat_map(|c| c.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> io::Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    out.write_all(&crc32(&[kind, data]).to_be_bytes())
}

/// Write `rgb` (three bytes a pixel, rows top to bottom) as a PNG.
pub fn write_rgb(out: &mut impl Write, width: u32, height: u32, rgb: &[u8]) -> io::Result<()> {
    assert_eq!(
        rgb.len(),
        width as usize * height as usize * 3,
        "pixel data does not match size"
    );
    out.write_all(b"\x89PNG\r\n\x1a\n")?;

    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]); // 8 bits a channel, RGB, no interlace
    chunk(out, b"IHDR", &header)?;

    // Each row is prefixed with filter type 0 (none).
    let stride = width as usize * 3;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in rgb.chunks(stride.max(1)) {
        raw.push(0);
        raw.extend_from_slice(row);
    }

    // A zlib stream made of stored (uncompressed) deflate blocks.
    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(u16::MAX as usize).peekable();
    if blocks.peek().is_none() {
        zlib.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(block) = blocks.next() {
        let len = block.len() as u16;
        zlib.push(u8::from(blocks.peek().is_none()));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    chunk(out, b"IDAT", &zlib)?;
    chunk(out, b"IEND", &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(crc32(&[b"1234", b"56789"]), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn a_small_image_has_the_right_shape() {
        let mut png = Vec::new();
        write_rgb(&mut png, 2, 2, &[255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9]).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 2]);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        // signature + IHDR (25) + IDAT (12 + 2 + 5 + 14 + 4) + IEND (12)
        assert_eq!(png.len(), 8 + 25 + 37 + 12);
    }

    #[test]
    fn large_images_split_into_several_blocks() {
        let (w, h) = (200u32, 200u32);
        let mut png = Vec::new();
        write_rgb(&mut png, w, h, &vec![7; (w * h * 3) as usize]).unwrap();
        let raw_len = (w as usize * 3 + 1) * h as usize;
        let blocks = raw_len.div_ceil(u16::MAX as usize);
        assert_eq!(png.len(), 8 + 25 + (12 + 2 + blocks * 5 + raw_len + 4) + 12);
    }
}
