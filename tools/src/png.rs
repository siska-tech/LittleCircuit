//! Uncompressed PNG files; enough for tests and for ffmpeg.
use littlecircuit_engine::format::crc32;

/// `pixels` are RGB565, `scale` repeats each pixel.
pub fn encode(pixels: &[u16], width: usize, scale: usize) -> Vec<u8> {
    let height = pixels.len() / width;
    let mut raw = vec![];
    for row in pixels.chunks(width) {
        let mut line = vec![0u8];
        for &p in row {
            let (r, g, b) = (p >> 11, p >> 5 & 63, p & 31);
            let rgb = [(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8];
            (0..scale).for_each(|_| line.extend(rgb));
        }
        (0..scale).for_each(|_| raw.extend(&line));
    }
    let mut z = vec![0x78, 1];
    let blocks = raw.chunks(65535).count();
    for (i, b) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == blocks) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [kind.as_slice(), data].concat();
        out.extend(&body);
        out.extend((!crc32(!0, &body)).to_be_bytes());
    };
    let mut head = vec![];
    head.extend(((width * scale) as u32).to_be_bytes());
    head.extend(((height * scale) as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &z);
    chunk(b"IEND", b"");
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn chunks_have_the_standard_checksum() {
        let file = super::encode(&[0; 4], 2, 1);
        // The well-known last twelve bytes of every PNG file.
        assert_eq!(file[file.len() - 12..], *b"\0\0\0\0IEND\xae\x42\x60\x82");
    }
}
