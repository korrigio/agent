//! Pictures that the teacher adds to a message: upright, not larger than needed, and in a format that the AI services read.
//! They are untrusted, so the decoders, which are written in safe Rust, get limits.
//!
//! Based on `src-tauri/src/coach/scoresheet_photo.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0.
//! Changed on 2026-12-24: without chess, more formats, small pictures stay as they are, PNG for screenshots, previews.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, Rgb, RgbImage,
    RgbaImage,
};

use crate::ai::PictureFormat;

/// The longer side in pixels. Small handwriting is still readable, and a sheet of paper can be printed from it.
const LONG_SIDE: u32 = 2048;
/// A small picture with more bytes than this is written again.
const MAX_BYTES: usize = 1024 * 1024;
/// Photos with 80 million pixels still fit.
const MAX_DECODED: u64 = 256 * 1024 * 1024;
const MAX_SIDE: u32 = 20_000;
/// The longer side of a preview. The window shows it smaller, but some screens have two pixels for each one.
const PREVIEW_SIDE: u32 = 240;
const QUALITY: u8 = 85;

/// Formats, and the endings that promise them.
const FORMATS: &[(ImageFormat, &[&str])] = &[
    (ImageFormat::Jpeg, &["jpg", "jpeg"]),
    (ImageFormat::Png, &["png"]),
    (ImageFormat::WebP, &["webp"]),
    (ImageFormat::Gif, &["gif"]),
    (ImageFormat::Bmp, &["bmp"]),
];

/// Of all pictures that can be read.
pub fn endings() -> Vec<&'static str> {
    let endings = FORMATS.iter().flat_map(|(_, endings)| *endings);
    endings.copied().collect()
}

#[derive(Debug, PartialEq)]
pub enum Unusable {
    TooLarge,
    Damaged,
}

/// Why a picture cannot be used stands in the log, because the teacher only learns that it is damaged.
impl From<ImageError> for Unusable {
    fn from(error: ImageError) -> Self {
        eprintln!("a picture cannot be used: {error}");
        match error {
            ImageError::Limits(_) => Self::TooLarge,
            _ => Self::Damaged,
        }
    }
}

pub struct Photo {
    pub format: PictureFormat,
    pub bytes: Vec<u8>,
    /// A small JPEG.
    pub preview: Vec<u8>,
}

/// The format of a picture by its content. Nothing for any other file, and a problem if only the ending promises a picture.
pub fn format_of(bytes: &[u8], ending: &str) -> Result<Option<ImageFormat>, Unusable> {
    let is_promised = |endings: &[&str]| endings.contains(&ending);
    let known = image::guess_format(bytes).ok().filter(|format| {
        let mut formats = FORMATS.iter();
        formats.any(|(known, endings)| {
            // A text can begin with the two letters of a BMP.
            known == format && (*format != ImageFormat::Bmp || is_promised(endings))
        })
    });
    match known {
        None if FORMATS.iter().any(|(_, endings)| is_promised(endings)) => Err(Unusable::Damaged),
        known => Ok(known),
    }
}

pub fn prepare(bytes: Vec<u8>, format: ImageFormat) -> Result<Photo, Unusable> {
    let (image, orientation) = decode(&bytes, format)?;
    if let Some(same) = PictureFormat::of(&bytes)
        && orientation == Orientation::NoTransforms
        && image.width().max(image.height()) <= LONG_SIDE
        && bytes.len() <= MAX_BYTES
    {
        let preview = preview(&image)?;
        return Ok(Photo {
            format: same,
            bytes,
            preview,
        });
    }
    upright(image, orientation, format)
}

/// Like `prepare`, but also a small picture loses what a camera has noted.
pub fn without_notes(bytes: &[u8], format: ImageFormat) -> Result<Photo, Unusable> {
    let (image, orientation) = decode(bytes, format)?;
    upright(image, orientation, format)
}

fn decode(bytes: &[u8], format: ImageFormat) -> Result<(DynamicImage, Orientation), Unusable> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    if decoder.total_bytes() > MAX_DECODED {
        return Err(Unusable::TooLarge);
    }
    // Without a note of the camera, or with one that cannot be read, it stays as it is.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((DynamicImage::from_decoder(decoder)?, orientation))
}

fn upright(
    mut image: DynamicImage,
    orientation: Orientation,
    format: ImageFormat,
) -> Result<Photo, Unusable> {
    image.apply_orientation(orientation);
    let is_photo = matches!(format, ImageFormat::Jpeg | ImageFormat::WebP);
    written_again(image, is_photo)
}

/// A picture without a file, with four bytes for each pixel.
pub fn from_pixels(width: usize, height: usize, pixels: Vec<u8>) -> Result<Photo, Unusable> {
    let side = |length: usize| u32::try_from(length).map_err(|_| Unusable::TooLarge);
    let image = RgbaImage::from_raw(side(width)?, side(height)?, pixels);
    let image = image.filter(|image| image.width() > 0 && image.height() > 0);
    written_again(image.ok_or(Unusable::Damaged)?.into(), false)
}

/// Without everything that a camera notes, for example the place.
fn written_again(mut image: DynamicImage, is_photo: bool) -> Result<Photo, Unusable> {
    if image.width().max(image.height()) > 2 * LONG_SIDE {
        // Quick and coarse, for what the careful way would need much time and memory.
        image = image.thumbnail(2 * LONG_SIDE, 2 * LONG_SIDE);
    }
    if image.width().max(image.height()) > LONG_SIDE {
        image = image.resize(LONG_SIDE, LONG_SIDE, FilterType::Lanczos3);
    }
    let preview = preview(&image)?;
    if !is_photo {
        // Text on a screenshot stays sharp.
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png)?;
        let png = png.into_inner();
        if png.len() <= MAX_BYTES {
            return Ok(Photo {
                format: PictureFormat::Png,
                bytes: png,
                preview,
            });
        }
    }
    Ok(Photo {
        format: PictureFormat::Jpeg,
        bytes: jpeg(image)?,
        preview,
    })
}

/// A picture that the app has drawn itself, with this length of its longer side.
pub fn smaller(jpeg: &[u8], side: u32) -> Result<Vec<u8>, Unusable> {
    let image = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)?;
    thumbnail(&image, side)
}

fn preview(image: &DynamicImage) -> Result<Vec<u8>, Unusable> {
    thumbnail(image, PREVIEW_SIDE)
}

fn thumbnail(image: &DynamicImage, side: u32) -> Result<Vec<u8>, Unusable> {
    let is_small = image.width().max(image.height()) <= side;
    jpeg(match is_small {
        true => image.clone(),
        false => image.thumbnail(side, side),
    })
}

fn jpeg(image: DynamicImage) -> Result<Vec<u8>, Unusable> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(&on_white(image))?;
    Ok(jpeg)
}

/// A JPEG has no transparent places, and they would turn black.
fn on_white(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let pixels = image.pixels().flat_map(|pixel| {
        let [red, green, blue, alpha] = pixel.0.map(u16::from);
        [red, green, blue].map(|color| ((color * alpha + 255 * (255 - alpha)) / 255) as u8)
    });
    RgbImage::from_raw(width, height, pixels.collect())
        .unwrap_or_else(|| RgbImage::from_pixel(width, height, Rgb([255; 3])))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The left half is red and the right one blue.
    fn halves(width: u32, height: u32) -> DynamicImage {
        let pixel = |x, _| match x < width / 2 {
            true => Rgb([255, 0, 0]),
            false => Rgb([0, 0, 255]),
        };
        RgbImage::from_fn(width, height, pixel).into()
    }

    fn file(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        image.write_to(&mut file, format).unwrap();
        file.into_inner()
    }

    /// A JPEG in which a camera has noted how it was held, and a word.
    fn from_camera(image: &DynamicImage, orientation: u8) -> Vec<u8> {
        let jpeg = file(image, ImageFormat::Jpeg);
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        exif.extend(b"GEHEIMER ORT");
        let length = (exif.len() + 2) as u16;
        let note = [&[0xff, 0xe1][..], &length.to_be_bytes(), &exif].concat();
        [&jpeg[..2], &note, &jpeg[2..]].concat()
    }

    fn is_red(image: &DynamicImage, x: u32, y: u32) -> bool {
        let pixel = image.to_rgb8()[(x, y)].0;
        pixel[0] > 200 && pixel[2] < 60
    }

    #[test]
    fn a_turned_photo_is_upright_and_does_not_say_where_it_was_taken() {
        // The camera was held so that the picture has to be turned to the right.
        let turned = from_camera(&halves(80, 40), 6);
        assert!(turned.windows(7).any(|part| part == b"GEHEIME"));
        let photo = prepare(turned, ImageFormat::Jpeg).unwrap();
        assert_eq!(photo.format, PictureFormat::Jpeg);
        assert!(!photo.bytes.windows(7).any(|part| part == b"GEHEIME"));
        for picture in [&photo.bytes, &photo.preview] {
            let picture = image::load_from_memory(picture).unwrap();
            assert_eq!((picture.width(), picture.height()), (40, 80));
            assert!(is_red(&picture, 20, 10) && !is_red(&picture, 20, 70));
        }
    }

    #[test]
    fn a_large_picture_becomes_smaller_and_a_small_one_stays() {
        for (size, expected) in [((2600, 1300), (2048, 1024)), ((40, 4096), (20, 2048))] {
            let large = file(&halves(size.0, size.1), ImageFormat::Jpeg);
            let photo = prepare(large, ImageFormat::Jpeg).unwrap();
            let picture = image::load_from_memory(&photo.bytes).unwrap();
            assert_eq!((picture.width(), picture.height()), expected);
            assert!(is_red(&picture, 2, 2), "it is the same picture");
            let preview = image::load_from_memory(&photo.preview).unwrap();
            assert_eq!(preview.width().max(preview.height()), PREVIEW_SIDE);
        }
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let small = file(&halves(60, 30), format);
            let photo = prepare(small.clone(), format).unwrap();
            assert_eq!(photo.bytes, small, "{format:?}");
        }
        // The camera has noted that it is upright.
        let small = from_camera(&halves(60, 30), 1);
        let photo = prepare(small.clone(), ImageFormat::Jpeg).unwrap();
        assert_eq!(photo.bytes, small);
        let photo = without_notes(&small, ImageFormat::Jpeg).unwrap();
        assert!(!photo.bytes.windows(7).any(|part| part == b"GEHEIME"));
        let picture = image::load_from_memory(&photo.bytes).unwrap();
        assert_eq!((picture.width(), picture.height()), (60, 30));
    }

    #[test]
    fn other_formats_become_one_that_the_services_read() {
        for format in [ImageFormat::Gif, ImageFormat::Bmp] {
            let photo = prepare(file(&halves(60, 30), format), format).unwrap();
            assert_eq!(photo.format, PictureFormat::Png, "{format:?}");
            assert_eq!(PictureFormat::of(&photo.bytes), Some(PictureFormat::Png));
        }
    }

    #[test]
    fn a_picture_without_order_becomes_a_jpeg_on_white() {
        // Noise cannot be stored in few bytes, and the last row is transparent.
        let mut last = 1u32;
        let noise = RgbaImage::from_fn(900, 900, |_, y| {
            last = last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = last.to_be_bytes();
            image::Rgba([a, b, c, if y < 880 { 255 } else { 0 }])
        });
        let photo = from_pixels(900, 900, noise.into_raw()).unwrap();
        assert_eq!(photo.format, PictureFormat::Jpeg);
        let picture = image::load_from_memory(&photo.bytes).unwrap().to_rgb8();
        assert!(picture[(450, 895)].0.iter().all(|color| *color > 240));
    }

    #[test]
    fn the_content_says_what_a_picture_is() {
        let png = file(&halves(4, 4), ImageFormat::Png);
        let of = |bytes: &[u8], ending| format_of(bytes, ending);
        assert_eq!(of(&png, "jpg"), Ok(Some(ImageFormat::Png)));
        assert_eq!(of(&png, "txt"), Ok(Some(ImageFormat::Png)));
        assert_eq!(of(b"BMW ist eine Marke", "txt"), Ok(None));
        assert_eq!(of(b"%PDF-1.7", "pdf"), Ok(None));
        for ending in ["png", "jpg", "jpeg", "webp", "gif", "bmp"] {
            assert_eq!(of(b"kein Bild", ending), Err(Unusable::Damaged), "{ending}");
        }
    }

    #[test]
    fn refuses_what_is_broken_or_huge() {
        let refused = |bytes: Vec<u8>| prepare(bytes, ImageFormat::Png).err();
        let png = file(&halves(50, 50), ImageFormat::Png);
        assert_eq!(refused(png[..60].to_vec()), Some(Unusable::Damaged));
        // The header promises a picture that no memory has.
        let with_side = |side: u32| {
            let mut png = png.clone();
            png[16..20].copy_from_slice(&side.to_be_bytes());
            png[20..24].copy_from_slice(&side.to_be_bytes());
            let sum = crc(&png[12..29]);
            png[29..33].copy_from_slice(&sum.to_be_bytes());
            png
        };
        assert_eq!(refused(with_side(30_000)), Some(Unusable::TooLarge));
        assert_eq!(refused(with_side(15_000)), Some(Unusable::TooLarge));
        assert_eq!(from_pixels(2, 2, vec![0; 3]).err(), Some(Unusable::Damaged));
        assert_eq!(from_pixels(0, 0, vec![]).err(), Some(Unusable::Damaged));
    }

    /// The checksum of a part of a PNG.
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
            })
        })
    }
}
