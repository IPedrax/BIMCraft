//! Test helper: the parts of a workbook, inflated.

/// The parts of a zip by name, inflated; and checked against the CRC each header gives.
pub fn unzip(b: &[u8]) -> std::collections::BTreeMap<String, String> {
    use std::io::Read;
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let mut out = std::collections::BTreeMap::new();
    let mut i = 0;
    while u32_at(i) == 0x0403_4b50 {
        let (crc, packed, size, name_len) = (u32_at(i + 14), u32_at(i + 18) as usize, u32_at(i + 22) as usize, u16_at(i + 26));
        let name = String::from_utf8(b[i + 30..i + 30 + name_len].to_vec()).unwrap();
        let start = i + 30 + name_len + u16_at(i + 28);
        // Stored as it is, or deflated; a binary part (a picture) comes back as text a test can only look for words in.
        let mut raw = Vec::new();
        if u16_at(i + 8) == 0 {
            raw = b[start..start + packed].to_vec();
        } else {
            flate2::read::DeflateDecoder::new(&b[start..start + packed]).read_to_end(&mut raw).unwrap();
        }
        let mut c = flate2::Crc::new();
        c.update(&raw);
        assert_eq!((c.sum(), raw.len()), (crc, size), "{name}");
        let text = String::from_utf8_lossy(&raw).to_string();
        out.insert(name, text);
        i = start + packed;
    }
    // The central directory lists them all, each pointing at its part, and the end record says where it is.
    let end = b.len() - 22;
    assert_eq!(u32_at(end), 0x0605_4b50);
    assert_eq!((u16_at(end + 10), u32_at(end + 16) as usize), (out.len(), i));
    let mut names = Vec::new();
    while u32_at(i) == 0x0201_4b50 {
        let name_len = u16_at(i + 28);
        let at = u32_at(i + 42) as usize;
        assert_eq!(u32_at(at), 0x0403_4b50);
        names.push(String::from_utf8(b[i + 46..i + 46 + name_len].to_vec()).unwrap());
        i += 46 + name_len + u16_at(i + 30) + u16_at(i + 32);
    }
    assert_eq!((i, names.len()), (end, out.len()));
    out
}
