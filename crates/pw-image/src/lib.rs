//! Lenpitsu: reading pictures.
//!
//! - Checks that the format is accepted, and that the file is not broken or too large ([`import`])
//! - Removes records such as where a photo was taken (Exif, XMP, IPTC, comments) ([`strip`]). The orientation
//!   and the color information (ICC) stay
//! - Decodes for the screen, PDF and docx ([`decode`])
//!
//! The original data is neither shrunk nor re-encoded. Only BMP is turned into PNG (EPUB cannot contain it).

mod strip;

use std::io::Cursor;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};

pub use strip::strip;

/// Upper limit on the number of pixels.
pub const MAX_PIXELS: u64 = 100_000_000;
/// The largest size of one picture (bytes). It matches the limit when reading from an EPUB
/// (`epub_multi::MAX_FILE`). Above it, a picture could be saved but not read.
pub const MAX_BYTES: usize = 256 * 1024 * 1024;

/// Accepted formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    WebP,
    Bmp,
}

impl Format {
    /// Told by the first few bytes of the contents (not by the extension).
    pub fn of(b: &[u8]) -> Option<Self> {
        match b {
            [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some(Self::Png),
            [0xFF, 0xD8, 0xFF, ..] => Some(Self::Jpeg),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Self::WebP),
            [b'B', b'M', ..] => Some(Self::Bmp),
            _ => None,
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
            Self::Bmp => "image/bmp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
        }
    }

    fn inner(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::WebP => ImageFormat::WebP,
            Self::Bmp => ImageFormat::Bmp,
        }
    }
}

/// Why it cannot be inserted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Not an accepted format.
    Unsupported,
    Broken,
    /// It is over [`MAX_PIXELS`] or [`MAX_BYTES`].
    TooBig,
}

/// A picture in a form that can go into a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub format: Format,
    pub bytes: Vec<u8>,
    /// Pixel size when shown according to the orientation.
    pub size: (u32, u32),
}

/// A decoded picture (with the orientation applied). One pixel is the 4 bytes R, G, B, A.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Checks a picture and removes its records. It decodes to the end, so large pictures take time.
pub fn import(bytes: &[u8]) -> Result<Imported, Problem> {
    let format = Format::of(bytes).ok_or(Problem::Unsupported)?;
    let size = probe(bytes)?;
    let (format, bytes) = if format == Format::Bmp {
        let p = decode(bytes, None).ok_or(Problem::Broken)?;
        (Format::Png, p.to_png().ok_or(Problem::Broken)?)
    } else {
        let bytes = strip(bytes).ok_or(Problem::Broken)?;
        decode(&bytes, None).ok_or(Problem::Broken)?;
        (format, bytes)
    };
    if bytes.len() > MAX_BYTES {
        return Err(Problem::TooBig);
    }
    Ok(Imported { format, bytes, size })
}

/// Pixel size when shown. Reads only the header.
pub fn probe(bytes: &[u8]) -> Result<(u32, u32), Problem> {
    let (d, turned) = open(bytes)?;
    let (w, h) = d.dimensions();
    Ok(if swaps(turned) { (h, w) } else { (w, h) })
}

/// Decodes (only the 1st frame of an animation). With `max`, shrinks so that the long side fits in that
/// number of pixels.
pub fn decode(bytes: &[u8], max: Option<u32>) -> Option<Pixels> {
    let (d, turned) = open(bytes).ok()?;
    let mut img = DynamicImage::from_decoder(d).ok()?;
    if let Some(m) = max.filter(|m| img.width().max(img.height()) > *m) {
        img = img.thumbnail(m, m);
    }
    img.apply_orientation(turned);
    let img = img.into_rgba8();
    Some(Pixels { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

fn open(bytes: &[u8]) -> Result<(impl ImageDecoder + '_, Orientation), Problem> {
    let format = Format::of(bytes).ok_or(Problem::Unsupported)?;
    let mut r = ImageReader::with_format(Cursor::new(bytes), format.inner());
    r.no_limits();
    let mut d = r.into_decoder().map_err(|_| Problem::Broken)?;
    let (w, h) = d.dimensions();
    if w == 0 || h == 0 {
        return Err(Problem::Broken);
    }
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(Problem::TooBig);
    }
    let turned = d.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((d, turned))
}

fn swaps(o: Orientation) -> bool {
    use Orientation::*;
    matches!(o, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH)
}

/// Orientation (the Exif value; 1 is as it is).
pub fn orientation(bytes: &[u8]) -> u8 {
    open(bytes).map_or(1, |o| o.1.to_exif())
}

impl Pixels {
    /// Whether any part is transparent.
    pub fn has_alpha(&self) -> bool {
        self.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255)
    }

    pub fn to_png(&self) -> Option<Vec<u8>> {
        let img = RgbaImage::from_raw(self.width, self.height, self.rgba.clone())?;
        let img = DynamicImage::ImageRgba8(img);
        // If nothing is transparent, do not write the alpha channel
        let img = if self.has_alpha() { img } else { DynamicImage::ImageRgb8(img.into_rgb8()) };
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }

    /// Turns a sequence of R, G, B, A (a copied image and so on) into PNG.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        (width > 0 && height > 0 && rgba.len() as u64 == u64::from(width) * u64::from(height) * 4).then_some(Self { width, height, rgba })
    }
}

/// A picture for software that does not know the orientation (such as some that read docx). PNG, JPEG and GIF
/// without an orientation stay as they are. Others are re-encoded (JPEG as JPEG, keeping the color
/// information).
pub fn plain(bytes: &[u8]) -> Option<(Format, Vec<u8>)> {
    let f = Format::of(bytes)?;
    if matches!(f, Format::Png | Format::Jpeg | Format::Gif) && orientation(bytes) == 1 {
        return Some((f, bytes.to_vec()));
    }
    let p = decode(bytes, None)?;
    if f != Format::Jpeg {
        return Some((Format::Png, p.to_png()?));
    }
    let icc = open(bytes).ok()?.0.icc_profile().ok().flatten();
    let rgb = DynamicImage::ImageRgba8(RgbaImage::from_raw(p.width, p.height, p.rgba)?).into_rgb8();
    let mut out = Vec::new();
    let mut e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
    if let Some(icc) = icc.filter(|p| p.get(16..20) == Some(b"RGB ")) {
        let _ = image::ImageEncoder::set_icc_profile(&mut e, icc);
    }
    e.encode_image(&rgb).ok()?;
    Some((Format::Jpeg, out))
}

/// Information of a JPEG that can go into PDF as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JpegInfo {
    /// Pixel size in the data (without the orientation applied).
    pub width: u32,
    pub height: u32,
    /// 1 (gray) or 3.
    pub components: u8,
    /// Color information.
    pub icc: Option<Vec<u8>>,
}

/// If a JPEG may go into PDF without decoding, its information. `None` for 4-color JPEG and the like.
pub fn jpeg_info(bytes: &[u8]) -> Option<JpegInfo> {
    if Format::of(bytes)? != Format::Jpeg {
        return None;
    }
    let (depth, width, height, components) = strip::jpeg_frame(bytes)?;
    if depth != 8 || !matches!(components, 1 | 3) {
        return None;
    }
    let icc = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg).into_decoder().ok()?.icc_profile().ok().flatten();
    // Do not use a profile whose number of colors does not match ("RGB " or "GRAY")
    let space: &[u8] = if components == 3 { b"RGB " } else { b"GRAY" };
    let icc = icc.filter(|p| p.get(16..20) == Some(space));
    Some(JpegInfo { width, height, components, icc })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A landscape picture with only the top left red.
    pub(crate) fn sample(format: Format) -> Vec<u8> {
        let mut img = RgbaImage::from_pixel(64, 32, image::Rgba([240, 240, 240, 255]));
        for y in 0..16 {
            for x in 0..16 {
                img.put_pixel(x, y, image::Rgba([220, 20, 20, 255]));
            }
        }
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(img).into_rgb8()).write_to(&mut out, format.inner()).unwrap();
        out.into_inner()
    }

    const ALL: [Format; 5] = [Format::Png, Format::Jpeg, Format::Gif, Format::WebP, Format::Bmp];

    #[test]
    fn every_format_is_imported() {
        for f in ALL {
            let b = sample(f);
            assert_eq!(Format::of(&b), Some(f));
            let i = import(&b).unwrap();
            assert_eq!(i.size, (64, 32), "{f:?}");
            assert_eq!(i.format, if f == Format::Bmp { Format::Png } else { f });
            let p = decode(&i.bytes, Some(32)).unwrap();
            assert_eq!((p.width, p.height), (32, 16));
            assert!(p.rgba[0] > 180 && p.rgba[1] < 90, "{f:?}: {:?}", &p.rgba[..4]);
        }
    }

    #[test]
    fn unusable_files_are_told_apart() {
        assert_eq!(import(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), Err(Problem::Unsupported));
        assert_eq!(import(b"\0\0\0\x18ftypheic"), Err(Problem::Unsupported));
        let png = sample(Format::Png);
        assert_eq!(import(&png[..png.len() / 2]), Err(Problem::Broken));
        assert_eq!(import(&png[..20]), Err(Problem::Broken));
        // A PNG with only its size rewritten (the checksum of IHDR is fixed too)
        let mut big = png.clone();
        big[16..20].copy_from_slice(&20_000u32.to_be_bytes());
        big[20..24].copy_from_slice(&20_000u32.to_be_bytes());
        let crc = strip::crc32(&big[12..29]);
        big[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(import(&big), Err(Problem::TooBig));
    }

    #[test]
    fn jpeg_can_go_into_a_pdf_as_it_is() {
        let i = jpeg_info(&sample(Format::Jpeg)).unwrap();
        assert_eq!((i.width, i.height, i.components, i.icc), (64, 32, 3, None));
        assert_eq!(jpeg_info(&sample(Format::Png)), None);
    }

    #[test]
    fn garbage_does_not_panic() {
        // Only the header is genuine; the rest is cut off or broken
        for f in ALL {
            let b = sample(f);
            for n in (0..b.len()).step_by(7) {
                let _ = strip(&b[..n]);
                let _ = import(&b[..n]);
                let mut c = b.clone();
                c[n] ^= 0xFF;
                let _ = import(&c);
                let _ = jpeg_info(&c);
            }
        }
    }
}
