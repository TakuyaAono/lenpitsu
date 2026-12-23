//! Removes records such as where a photo was taken from picture files.
//!
//! The image data is not touched. If there is an orientation, a short Exif with only that is put back.

use crate::Format;

/// The file with its records removed. `None` if the structure of the file cannot be read.
pub fn strip(b: &[u8]) -> Option<Vec<u8>> {
    let turned = Some(crate::orientation(b)).filter(|o| (2..=8).contains(o));
    match Format::of(b)? {
        Format::Jpeg => jpeg(b, turned),
        Format::Png => png(b, turned),
        Format::Gif => gif(b),
        Format::WebP => webp(b, turned),
        Format::Bmp => Some(b.to_vec()),
    }
}

/// Exif with only the orientation (in TIFF form).
fn tiff(turned: u8) -> Vec<u8> {
    let mut v = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    v.extend([turned, 0, 0, 0, 0, 0, 0]);
    v
}

/// One segment of JPEG.
enum Part<'a> {
    /// The marker and the contents after it (without the 2 length bytes).
    Segment(u8, &'a [u8]),
    /// Image data (from the SOS marker to just before the next marker).
    Scan(&'a [u8]),
}

/// Splits JPEG into segments. Stops at the end marker (EOI) (another image may be attached after it).
fn jpeg_parts(b: &[u8]) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut i = 2;
    loop {
        // Padding before a marker
        while b.get(i) == Some(&0xFF) && b.get(i + 1) == Some(&0xFF) {
            i += 1;
        }
        if *b.get(i)? != 0xFF {
            return None;
        }
        let m = *b.get(i + 1)?;
        if m == 0xD9 {
            return Some(out);
        }
        if m == 0x01 || (0xD0..=0xD8).contains(&m) {
            i += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]));
        let body = b.get(i + 4..i + 2 + len)?;
        if m != 0xDA {
            out.push(Part::Segment(m, body));
            i += 2 + len;
            continue;
        }
        let start = i;
        i += 2 + len;
        loop {
            i += b.get(i..)?.iter().position(|c| *c == 0xFF)?;
            match *b.get(i + 1)? {
                0x00 | 0xD0..=0xD7 => i += 2,
                0xFF => i += 1,
                _ => break,
            }
        }
        out.push(Part::Scan(&b[start..i]));
    }
}

fn jpeg(b: &[u8], turned: Option<u8>) -> Option<Vec<u8>> {
    let mut out = vec![0xFF, 0xD8];
    let mut put = |m: u8, body: &[&[u8]]| {
        let n = 2 + body.iter().map(|b| b.len()).sum::<usize>();
        out.extend([0xFF, m]);
        out.extend((n as u16).to_be_bytes());
        body.iter().for_each(|b| out.extend(*b));
    };
    let parts = jpeg_parts(b)?;
    // The JFIF marker must come first, so write the orientation after it
    let jfif = |p: &Part| matches!(p, Part::Segment(0xE0, _));
    let head = usize::from(parts.first().is_some_and(jfif));
    let mut scans = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if i == head && let Some(t) = turned {
            put(0xE1, &[b"Exif\0\0", &tiff(t)]);
        }
        match p {
            // Remove records other than the color information and the color representation (Adobe)
            Part::Segment(0xE2, s) if !s.starts_with(b"ICC_PROFILE\0") => {}
            Part::Segment(0xE1 | 0xE3..=0xED | 0xEF | 0xFE, _) => {}
            Part::Segment(m, s) => put(*m, &[s]),
            Part::Scan(s) => {
                // Tables (DHT and so on) can follow the image data too, so remember the place and insert it
                // later
                scans.push(*s);
                put(0xDA, &[]);
            }
        }
    }
    if scans.is_empty() {
        return None;
    }
    let mut done = Vec::with_capacity(b.len());
    let mut rest = &out[..];
    // The mark for the place to insert is an SOS without contents (`FF DA 00 02`; a real SOS always has
    // contents)
    for s in scans {
        let at = find_hole(rest)?;
        done.extend(&rest[..at]);
        done.extend(s);
        rest = &rest[at + 4..];
    }
    done.extend(rest);
    done.extend([0xFF, 0xD9]);
    Some(done)
}

/// Walks the segments to find the place of the SOS without contents.
fn find_hole(b: &[u8]) -> Option<usize> {
    let mut i = if b.starts_with(&[0xFF, 0xD8]) { 2 } else { 0 };
    loop {
        let len = usize::from(u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]));
        if b[i + 1] == 0xDA {
            return Some(i);
        }
        i += 2 + len;
    }
}

/// Shape of the JPEG image (bits per color, width, height, number of colors).
pub(crate) fn jpeg_frame(b: &[u8]) -> Option<(u8, u32, u32, u8)> {
    jpeg_parts(b)?.iter().find_map(|p| match p {
        Part::Segment(0xC0..=0xC2, [d, h1, h2, w1, w2, n, ..]) => {
            Some((*d, u16::from_be_bytes([*w1, *w2]).into(), u16::from_be_bytes([*h1, *h2]).into(), *n))
        }
        _ => None,
    })
}

fn png(b: &[u8], turned: Option<u8>) -> Option<Vec<u8>> {
    let mut out = b[..8].to_vec();
    let mut i = 8;
    let mut waiting = turned;
    loop {
        let len = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let end = i.checked_add(len)?.checked_add(12)?;
        let chunk = b.get(i..end)?;
        let name = &chunk[4..8];
        if name == b"IDAT" && let Some(t) = waiting.take() {
            let mut body = b"eXIf".to_vec();
            body.extend(tiff(t));
            out.extend((body.len() as u32 - 4).to_be_bytes());
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        }
        if !matches!(name, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME") {
            out.extend(chunk);
        }
        if name == b"IEND" {
            return Some(out);
        }
        i = end;
    }
}

pub(crate) fn crc32(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for x in b {
        c ^= u32::from(*x);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn gif(b: &[u8]) -> Option<Vec<u8>> {
    let table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
    // End of a sequence of sub-blocks (which ends with length 0)
    let blocks = |mut i: usize| -> Option<usize> {
        loop {
            let n = usize::from(*b.get(i)?);
            i += n + 1;
            if n == 0 {
                return Some(i);
            }
        }
    };
    let mut i = 13 + table(*b.get(10)?);
    let mut out = b.get(..i)?.to_vec();
    loop {
        let (end, keep) = match *b.get(i)? {
            0x3B => {
                out.push(0x3B);
                return Some(out);
            }
            0x2C => (blocks(i + 10 + table(*b.get(i + 9)?) + 1)?, true),
            0x21 => {
                // Remove comments and XMP (the looping setting stays)
                let xmp = b.get(i + 3..i + 11) == Some(b"XMP Data");
                (blocks(i + 2)?, !(b.get(i + 1) == Some(&0xFE) || xmp))
            }
            _ => return None,
        };
        let part = b.get(i..end)?;
        if keep {
            out.extend(part);
        }
        i = end;
    }
}

fn webp(b: &[u8], turned: Option<u8>) -> Option<Vec<u8>> {
    let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
    let total = (u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize).checked_add(8)?.min(b.len());
    let mut i = 12;
    let mut extended = false;
    while i + 8 <= total {
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let end = i.checked_add(8)?.checked_add(len)?.checked_add(len & 1)?;
        // Some files lack the 1 byte of padding at the end
        let part = b.get(i..end).or_else(|| b.get(i..end - (len & 1)))?;
        if !matches!(&part[..4], b"EXIF" | b"XMP ") {
            let at = out.len();
            out.extend(part);
            if &part[..4] == b"VP8X" {
                extended = true;
                let flags = out.get_mut(at + 8)?;
                *flags = (*flags & !0x0C) | if turned.is_some() { 0x08 } else { 0 };
            }
        }
        i = end;
    }
    if extended && let Some(t) = turned {
        let t = tiff(t);
        out.extend(b"EXIF");
        out.extend((t.len() as u32).to_le_bytes());
        out.extend(&t);
        out.extend(std::iter::repeat_n(0, t.len() & 1));
    }
    let n = (out.len() as u32 - 8).to_le_bytes();
    out[4..8].copy_from_slice(&n);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sample;

    /// Exif with orientation 6 and a record of the location.
    fn secret(prefix: &[u8]) -> Vec<u8> {
        let mut v = prefix.to_vec();
        v.extend(tiff(6));
        v.extend(b"GPS-SECRET");
        v
    }

    fn has(b: &[u8], s: &[u8]) -> bool {
        b.windows(s.len()).any(|w| w == s)
    }

    #[test]
    fn jpeg_keeps_only_the_direction_and_colors() {
        let plain = sample(Format::Jpeg);
        let mut b = plain[..2].to_vec();
        let mut put = |m: u8, body: &[u8]| {
            b.extend([0xFF, m]);
            b.extend((body.len() as u16 + 2).to_be_bytes());
            b.extend(body);
        };
        put(0xE1, &secret(b"Exif\0\0"));
        put(0xE1, b"http://ns.adobe.com/xap/1.0/\0XMP-SECRET");
        put(0xED, b"Photoshop 3.0\0IPTC-SECRET");
        put(0xE2, b"MPF\0MPF-SECRET");
        put(0xE2, b"ICC_PROFILE\0\x01\x01color");
        put(0xFE, b"COMMENT-SECRET");
        b.extend(&plain[2..]);
        b.extend(b"TRAILING-SECRET");
        let s = strip(&b).unwrap();
        assert!(has(&b, b"SECRET") && !has(&s, b"SECRET"));
        assert!(has(&s, b"ICC_PROFILE"));
        assert_eq!(crate::orientation(&s), 6);
        // Shown rotated 90 degrees to the right. The red at the top left goes to the top right
        let i = crate::import(&b).unwrap();
        assert_eq!(i.size, (32, 64));
        let p = crate::decode(&i.bytes, None).unwrap();
        let at = |x: usize, y: usize| p.rgba[(y * 32 + x) * 4 + 1];
        assert!(at(28, 4) < 90 && at(4, 4) > 200);
        // The image data does not change
        assert!(has(&s, &plain[plain.len() - 60..]));
        // Without records, it stays as it is
        assert_eq!(strip(&plain).unwrap(), plain);
    }

    #[test]
    fn png_gif_and_webp_lose_their_records() {
        let png = sample(Format::Png);
        let mut b = png[..33].to_vec();
        for (n, body) in [(b"eXIf", secret(b"")), (b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0SECRET".to_vec()), (b"tEXt", b"a\0SECRET".to_vec())] {
            let mut c = n.to_vec();
            c.extend(body);
            b.extend((c.len() as u32 - 4).to_be_bytes());
            b.extend(&c);
            b.extend(crc32(&c).to_be_bytes());
        }
        b.extend(&png[33..]);
        let s = strip(&b).unwrap();
        assert!(!has(&s, b"SECRET"));
        assert_eq!(crate::orientation(&s), crate::orientation(&b));
        assert!(crate::import(&b).is_ok());
        assert_eq!(strip(&png).unwrap(), png);

        let gif = sample(Format::Gif);
        let mut b = gif[..gif.len() - 1].to_vec();
        b.extend(b"\x21\xFE\x06SECRET\0");
        b.extend(b"\x21\xFF\x0BXMP DataXMP\x06SECRET\0;SECRET");
        let s = strip(&b).unwrap();
        assert!(!has(&s, b"SECRET"));
        assert!(crate::import(&b).is_ok());

        let webp = sample(Format::WebP);
        let mut b = b"RIFF\0\0\0\0WEBPVP8X\x0A\0\0\0\x0C\0\0\0\x3F\0\0\x1F\0\0".to_vec();
        b.extend(&webp[12..]);
        let e = secret(b"");
        b.extend(b"EXIF");
        b.extend((e.len() as u32).to_le_bytes());
        b.extend(&e);
        b.extend(b"XMP \x06\0\0\0SECRET");
        let n = (b.len() as u32 - 8).to_le_bytes();
        b[4..8].copy_from_slice(&n);
        let s = strip(&b).unwrap();
        assert!(!has(&s, b"SECRET"));
        assert_eq!(crate::orientation(&s), 6);
        assert_eq!(crate::import(&b).unwrap().size, (32, 64));
    }
}
