use std::{io::Cursor, sync::Arc};

use image::{ColorType, DynamicImage, ImageDecoder, RgbaImage, metadata::Orientation};

use crate::error::{MediaError, MediaFailure};

use super::icc::ImageColor;
use super::{
    AssetKind, CpuMediaFrame, GamutMatrix, ImageMetadata, ImageResolver, LinearMediaFrame,
    MediaFrame, Sniff, sniff,
};

/// The memory the image decoder may use for one image.
const MAX_DECODE_BYTES: u64 = 512 << 20;
/// JPEG and BMP can allocate the declared image even when little data follows. TIFF writes only
/// the strips it decodes, and a Group 4 fax page can hold far more pixels a byte.
const MAX_PIXELS_PER_BYTE: u64 = 1024;
/// The start of a file that tells its format.
const HEAD_BYTES: usize = 64;

#[derive(Debug, Clone)]
struct CachedImage {
    metadata: ImageMetadata,
    frame: MediaFrame,
    color_warning: Option<String>,
}

/// An image file, decoded once. Its embedded ICC profile is honoured: 8-bit sRGB stays as it is
/// decoded, 8-bit colour with the sRGB curve in other primaries is converted on the GPU, and
/// deeper samples or other curves are converted to linear half floats here.
#[derive(Debug, Clone)]
pub struct ImageFileResolver {
    cached: CachedImage,
}

impl ImageFileResolver {
    pub fn open(source: impl Into<String>) -> Result<Self, MediaError> {
        let cached = CachedImage::load(&source.into())?;
        Ok(Self { cached })
    }
}

impl ImageResolver for ImageFileResolver {
    fn metadata(&self) -> ImageMetadata {
        self.cached.metadata
    }

    fn frame(&self) -> Result<MediaFrame, MediaError> {
        Ok(self.cached.frame.clone())
    }

    fn color_warning(&self) -> Option<&str> {
        self.cached.color_warning.as_deref()
    }
}

impl CachedImage {
    fn load(source: &str) -> Result<Self, MediaError> {
        let encoded = std::fs::read(source).map_err(|err| {
            MediaFailure::from_io(source, "image", &err).wanting(&[AssetKind::Image])
        })?;
        let associated_alpha = declares_associated_alpha(&encoded);
        let head = encoded[..encoded.len().min(HEAD_BYTES)].to_vec();
        let length = encoded.len() as u64;
        let failure = |err: image::ImageError| {
            image_failure(source, &head, &err).wanting(&[AssetKind::Image])
        };
        // The decoder owns the file's bytes and frees them once it no longer reads them.
        let reader = image::ImageReader::new(Cursor::new(encoded))
            .with_guessed_format()
            .map_err(|err| failure(err.into()))?;
        let format = reader.format();
        let mut decoder = reader.into_decoder().map_err(failure)?;
        let color_type = decoder.color_type();
        let (width, height) = decoder.dimensions();
        let pixels = u64::from(width) * u64::from(height);
        let allowed = length.saturating_mul(MAX_PIXELS_PER_BYTE);
        let bounded = match format {
            Some(image::ImageFormat::Jpeg) => Some("JPEG"),
            Some(image::ImageFormat::Bmp) => Some("BMP"),
            _ => None,
        };
        if let Some(name) = bounded
            && pixels > allowed
        {
            return Err(MediaFailure::too_large(
                source,
                format!(
                    "the {name} declares {width} x {height} pixels, above the limit of {allowed} \
                     pixels for a file of {length} bytes"
                ),
                allowed,
                Some(pixels),
            )
            .wanting(&[AssetKind::Image])
            .into());
        }
        let has_alpha = color_type.has_alpha();
        let straight_alpha = has_alpha && !associated_alpha;
        let (color, color_warning) = match decoder.icc_profile() {
            Ok(None) => (ImageColor::SRGB, None),
            Ok(Some(profile)) => match ImageColor::of_profile(&profile, !color_type.has_color()) {
                Ok(color) => (color, None),
                Err(why) => (ImageColor::SRGB, Some(why)),
            },
            Err(error) => (
                ImageColor::SRGB,
                Some(format!(
                    "its ICC profile can't be read ({error}), so it is read as sRGB"
                )),
            ),
        };
        // An image tagged with an orientation, as phone photos are, is shown upright.
        let orientation = orientation(&mut decoder);
        let decoded = decoder.total_bytes();
        let quarter_turn = matches!(
            orientation,
            Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH
        );
        // A quarter turn is made beside the image it turns, once the decoder's own buffers are
        // freed.
        if quarter_turn {
            image::Limits::default()
                .reserve(decoded.saturating_mul(2))
                .map_err(failure)?;
        }
        let ingest = Ingest::of(color_type, &color, straight_alpha);
        // 8-bit samples that aren't given a quarter turn are decoded into their RGBA buffer.
        let direct = !quarter_turn && matches!(ingest, Ingest::Rgba8 { .. });
        let output = if direct {
            pixels.saturating_mul(4)
        } else {
            ingest.peak_bytes(color_type, decoded, pixels)
        };
        let mut limits = image::Limits::default();
        limits.reserve(output).map_err(failure)?;
        decoder.set_limits(limits).map_err(failure)?;
        let mut image = if direct {
            Self::decode_rgba8(decoder).map(DynamicImage::ImageRgba8)
        } else {
            DynamicImage::from_decoder(decoder)
        }
        .map_err(failure)?;
        image.apply_orientation(orientation);
        let (width, height) = (image.width(), image.height());
        let linear = |rgba| {
            MediaFrame::LinearRgba(Arc::new(LinearMediaFrame {
                rgba,
                width,
                height,
            }))
        };
        let premultiplied = has_alpha && !straight_alpha;
        let frame = match ingest {
            Ingest::Rgba8 { gamut: None } => {
                let frame = rgba8_frame(image);
                if straight_alpha {
                    MediaFrame::RawRgba(frame)
                } else {
                    MediaFrame::CpuRgba(frame)
                }
            }
            Ingest::Rgba8 { gamut: Some(gamut) } => MediaFrame::WideRgba {
                gamut: GamutMatrix(gamut.map(|row| row.map(|value| value as f32))),
                frame: rgba8_frame(image),
            },
            Ingest::Linear16 => {
                linear(color.to_linear(image.into_rgba16().into_raw(), premultiplied))
            }
            Ingest::LinearFloat => {
                linear(color.float_to_linear(&image.into_rgba32f().into_raw(), premultiplied))
            }
        };
        Ok(Self {
            metadata: ImageMetadata { width, height },
            frame,
            color_warning,
        })
    }

    /// `decoder`'s 8-bit samples decoded into an RGBA buffer and widened to RGBA there.
    fn decode_rgba8(decoder: impl ImageDecoder) -> image::ImageResult<RgbaImage> {
        let (width, height) = decoder.dimensions();
        let channels = usize::from(decoder.color_type().channel_count());
        let insufficient = || {
            image::ImageError::Limits(image::error::LimitError::from_kind(
                image::error::LimitErrorKind::InsufficientMemory,
            ))
        };
        let decoded = usize::try_from(decoder.total_bytes()).map_err(|_| insufficient())?;
        let pixels = decoded / channels;
        let mut rgba = vec![0; pixels.checked_mul(4).ok_or_else(insufficient)?];
        decoder.read_image(&mut rgba[..decoded])?;
        // Each pixel is written at or past where its samples were, so going back to front reads
        // every pixel before it is overwritten.
        if channels < 4 {
            for pixel in (0..pixels).rev() {
                let at = pixel * channels;
                let texel = match channels {
                    1 => [rgba[at], rgba[at], rgba[at], u8::MAX],
                    2 => [rgba[at], rgba[at], rgba[at], rgba[at + 1]],
                    _ => [rgba[at], rgba[at + 1], rgba[at + 2], u8::MAX],
                };
                rgba[pixel * 4..][..4].copy_from_slice(&texel);
            }
        }
        RgbaImage::from_raw(width, height, rgba).ok_or_else(insufficient)
    }
}

/// The orientation `decoder`'s image is tagged with. Some encoders start a WebP's EXIF chunk with
/// the marker a JPEG's has, which `ImageDecoder::orientation` doesn't read past.
fn orientation(decoder: &mut impl ImageDecoder) -> Orientation {
    let marked = decoder
        .exif_metadata()
        .ok()
        .flatten()
        .and_then(|exif| Orientation::from_exif_chunk(exif.strip_prefix(b"Exif\0\0")?));
    marked.unwrap_or_else(|| decoder.orientation().unwrap_or(Orientation::NoTransforms))
}

/// What an image's samples become.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ingest {
    /// 8-bit RGBA as decoded, sRGB or with the sRGB curve in `gamut`'s primaries, which the GPU
    /// converts.
    Rgba8 { gamut: Option<[[f64; 3]; 3]> },
    /// Linear half floats, converted from 16-bit samples in place.
    Linear16,
    /// Linear half floats, converted from float samples.
    LinearFloat,
}

impl Ingest {
    fn of(color_type: ColorType, color: &ImageColor, straight_alpha: bool) -> Self {
        let eight_bit = matches!(
            color_type,
            ColorType::L8 | ColorType::La8 | ColorType::Rgb8 | ColorType::Rgba8
        );
        // The GPU converts primaries of straight colour only.
        let gpu_gamut = color.gamut.is_none() || straight_alpha || !color_type.has_alpha();
        match color_type {
            ColorType::Rgb32F | ColorType::Rgba32F => Self::LinearFloat,
            _ if eight_bit && color.curves.is_none() && gpu_gamut => {
                Self::Rgba8 { gamut: color.gamut }
            }
            _ => Self::Linear16,
        }
    }

    /// The memory decoding an image of `color_type`, whose samples take `decoded` bytes, and
    /// converting its `pixels` take at once. An 8-bit image's expansion to RGBA isn't counted.
    fn peak_bytes(self, color_type: ColorType, decoded: u64, pixels: u64) -> u64 {
        let (rgba_type, texel_bytes, converted) = match self {
            Self::Rgba8 { .. } => return decoded,
            Self::Linear16 => (ColorType::Rgba16, 8, 0),
            Self::LinearFloat => (ColorType::Rgba32F, 16, pixels.saturating_mul(8)),
        };
        if color_type == rgba_type {
            return decoded.saturating_add(converted);
        }
        let rgba = pixels.saturating_mul(texel_bytes);
        decoded
            .saturating_add(rgba)
            .max(rgba.saturating_add(converted))
    }
}

fn rgba8_frame(image: DynamicImage) -> Arc<CpuMediaFrame> {
    let rgba = image.into_rgba8();
    Arc::new(CpuMediaFrame {
        row_bytes: rgba.width() as usize * 4,
        width: rgba.width(),
        height: rgba.height(),
        rgba: Arc::new(rgba.into_raw()),
    })
}

/// Why the file `source`, which starts with `encoded`, isn't an image that can be decoded.
fn image_failure(source: &str, encoded: &[u8], error: &image::ImageError) -> MediaFailure {
    use image::error::{ImageError, LimitErrorKind};

    match error {
        ImageError::Limits(limit) if matches!(limit.kind(), LimitErrorKind::InsufficientMemory) => {
            MediaFailure::too_large(
                source,
                "decoding and converting the image needs more memory than the 512 MiB one image \
                 may",
                MAX_DECODE_BYTES,
                None,
            )
        }
        ImageError::Unsupported(_) if image::guess_format(encoded).is_err() => {
            match sniff(encoded).other_than(AssetKind::Image) {
                Some(found) => MediaFailure::wrong_kind(
                    source,
                    &[AssetKind::Image],
                    found,
                    "the file is not an image",
                ),
                None if sniff(encoded) == Sniff::Kind(AssetKind::Image) => {
                    MediaFailure::unsupported(source, "this image format is not one Lumen reads")
                }
                None => {
                    MediaFailure::decode(source, "the file is not in a recognised image format")
                }
            }
        }
        ImageError::Unsupported(_) => MediaFailure::unsupported(source, error.to_string()),
        _ => MediaFailure::decode(source, format!("failed decoding image: {error}")),
    }
}

/// Whether `encoded` is a TIFF whose `ExtraSamples` tag says its pixels are already premultiplied.
/// TIFF is the only format `image` decodes that can declare this.
fn declares_associated_alpha(encoded: &[u8]) -> bool {
    const ASSOCIATED_ALPHA: u16 = 1;
    if image::guess_format(encoded).ok() != Some(image::ImageFormat::Tiff) {
        return false;
    }
    let Ok(mut decoder) = tiff::decoder::Decoder::new(Cursor::new(encoded)) else {
        return false;
    };
    decoder
        .find_tag_unsigned_vec::<u16>(tiff::tags::Tag::ExtraSamples)
        .is_ok_and(|samples| {
            samples.is_some_and(|samples| samples.first() == Some(&ASSOCIATED_ALPHA))
        })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use ::image::{ImageBuffer, Rgba};

    #[test]
    fn image_file_resolver_caches_decoded_image_handles() {
        let path = temp_png_path();
        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_pixel(2, 1, Rgba([128, 64, 32, 128]))
            .save(&path)
            .expect("write png fixture");

        let resolver = ImageFileResolver::open(path.to_string_lossy().to_string())
            .expect("open image resolver");
        let metadata = resolver.metadata();
        assert_eq!(metadata.width, 2);
        assert_eq!(metadata.height, 1);

        let MediaFrame::RawRgba(first) = resolver.frame().expect("first resolve") else {
            panic!("expected a straight-alpha frame");
        };
        let MediaFrame::RawRgba(second) = resolver.frame().expect("second resolve") else {
            panic!("expected a straight-alpha frame");
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.width, 2);
        assert_eq!(first.height, 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_jpeg_is_turned_upright_by_its_exif_orientation() {
        use ::image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};

        // A little-endian TIFF block with one entry: Orientation (0x0112), a SHORT of 6, which
        // shows the coded image turned 90 degrees clockwise.
        let mut exif = vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0];
        exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        // White on the left and black on the right, which end up on top and below.
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 100);
        encoder.set_exif_metadata(exif).expect("exif");
        encoder
            .write_image(&[255, 255, 255, 0, 0, 0], 2, 1, ExtendedColorType::Rgb8)
            .expect("encode jpeg");

        let resolver = open(&jpeg, "jpg").expect("open jpeg");
        let metadata = resolver.metadata();
        assert_eq!((metadata.width, metadata.height), (1, 2));
        let MediaFrame::CpuRgba(frame) = resolver.frame().expect("resolve") else {
            panic!("expected an opaque frame");
        };
        assert_eq!((frame.width, frame.height), (1, 2));
        assert!(
            frame.rgba[0] > 200 && frame.rgba[4] < 55,
            "{:?}",
            frame.rgba
        );
    }

    #[test]
    fn jpeg_and_bmp_pixel_limits_apply_before_decoding() {
        use ::image::{
            ExtendedColorType, ImageEncoder,
            codecs::{bmp::BmpEncoder, jpeg::JpegEncoder},
        };

        let pixels = [200; 16 * 16 * 3];
        let mut jpeg = Vec::new();
        JpegEncoder::new(&mut jpeg)
            .write_image(&pixels, 16, 16, ExtendedColorType::Rgb8)
            .expect("encode jpeg");
        let frame = jpeg.windows(2).position(|marker| marker == [0xFF, 0xC0]);
        let frame = frame.expect("a baseline frame header");
        jpeg[frame + 5..][..4].copy_from_slice(&[0x2E, 0xE0, 0x2E, 0xE0]);
        let mut bmp = Vec::new();
        BmpEncoder::new(&mut bmp)
            .write_image(&pixels, 16, 16, ExtendedColorType::Rgb8)
            .expect("encode bmp");
        bmp[18..26].copy_from_slice(&[0xE0, 0x2E, 0, 0, 0xE0, 0x2E, 0, 0]);
        for (file, extension) in [(jpeg, "jpg"), (bmp, "bmp")] {
            let error = open(&file, extension).expect_err("12000 x 12000 pixels in a small file");
            assert!(
                matches!(&error, MediaError::Failed(failure)
                    if matches!(failure.reason, crate::error::MediaReason::TooLarge { .. })),
                "{extension}: {error}"
            );
        }
    }

    #[test]
    fn a_tiff_declaring_more_pixels_than_its_strips_hold_fails_to_decode() {
        for compression in [1u16, 8] {
            let mut tiff = tiff_pixel([30, 60, 100, 128], 0);
            // 4000 x 4000 pixels in one strip of 4 bytes, raw or deflated.
            for value_at in [18, 30, 102] {
                tiff[value_at..][..2].copy_from_slice(&4000u16.to_le_bytes());
            }
            tiff[54..56].copy_from_slice(&compression.to_le_bytes());
            let error = open(&tiff, "tiff").expect_err("4 bytes of 16 million pixels");
            assert!(
                matches!(&error, MediaError::Failed(failure)
                    if matches!(failure.reason, crate::error::MediaReason::Decode { .. })),
                "compression {compression}: {error}"
            );
        }
    }

    #[test]
    fn an_animated_webp_is_turned_upright_past_its_exif_marker() {
        // Two 3x2 frames, the first black with a red top left, saved by Pillow 13.0.0 with
        // `frame.save("anim.webp", save_all=True, append_images=[second], lossless=True,
        // exif=exif, duration=100)`, where `exif[0x112] = 6`.
        const WEBP: &[u8] = b"RIFF\xae\x00\x00\x00WEBPVP8X\n\x00\x00\x00\n\x00\x00\x00\x02\
            \x00\x00\x01\x00\x00ANIM\x06\x00\x00\x00\x00\x00\x00\x00\x00\x00ANMF*\x00\x00\x00\
            \x00\x00\x00\x00\x00\x00\x02\x00\x00\x01\x00\x00d\x00\x00\x02VP8L\x11\x00\x00\x00\
            /\x02@\x00\x00\x0f\x10\xf3\x1f\xf3\x1f\x86\t\x88\xe8\x7f\x04\x00ANMF(\x00\x00\x00\
            \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00d\x00\x00\x00VP8L\x0f\x00\x00\x00/\
            \x00\x00\x00\x00\x07\xd0\xff\x88\xfe\x07\"\xa2\xff\x01\x00EXIF \x00\x00\x00Exif\x00\
            \x00MM\x00*\x00\x00\x00\x08\x00\x01\x01\x12\x00\x03\x00\x00\x00\x01\x00\x06\x00\x00\
            \x00\x00\x00\x00";

        let resolver = open(WEBP, "webp").expect("open webp");
        let metadata = resolver.metadata();
        assert_eq!((metadata.width, metadata.height), (2, 3));
        let MediaFrame::CpuRgba(frame) = resolver.frame().expect("resolve") else {
            panic!("expected an opaque frame");
        };
        // The coded top left is shown at the top right.
        assert_eq!(frame.rgba[..8], [0, 0, 0, 255, 255, 0, 0, 255]);
    }

    /// One uncompressed RGBA8 pixel whose alpha `ExtraSamples` declares.
    fn tiff_pixel(pixel: [u8; 4], extra_samples: u16) -> Vec<u8> {
        const BITS_OFFSET: u32 = 134;
        const PIXEL_OFFSET: u32 = 142;
        let entries: [(u16, u16, u32, u32); 10] = [
            (256, 3, 1, 1),                    // ImageWidth
            (257, 3, 1, 1),                    // ImageLength
            (258, 3, 4, BITS_OFFSET),          // BitsPerSample
            (259, 3, 1, 1),                    // Compression: none
            (262, 3, 1, 2),                    // PhotometricInterpretation: RGB
            (273, 4, 1, PIXEL_OFFSET),         // StripOffsets
            (277, 3, 1, 4),                    // SamplesPerPixel
            (278, 3, 1, 1),                    // RowsPerStrip
            (279, 4, 1, 4),                    // StripByteCounts
            (338, 3, 1, extra_samples.into()), // ExtraSamples
        ];
        let mut bytes = vec![b'I', b'I', 42, 0, 8, 0, 0, 0];
        bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in entries {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&kind.to_le_bytes());
            bytes.extend_from_slice(&count.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(bytes.len(), BITS_OFFSET as usize);
        for _ in 0..4 {
            bytes.extend_from_slice(&8u16.to_le_bytes());
        }
        bytes.extend_from_slice(&pixel);
        bytes
    }

    #[test]
    fn only_tiffs_declared_associated_are_premultiplied() {
        for (extra_samples, premultiplied) in [(1, true), (2, false)] {
            let path = temp_png_path().with_extension("tiff");
            fs::write(&path, tiff_pixel([30, 60, 100, 128], extra_samples)).expect("write tiff");
            let resolver =
                ImageFileResolver::open(path.to_string_lossy().to_string()).expect("open tiff");
            let frame = resolver.frame().expect("resolve");
            let (MediaFrame::CpuRgba(cpu) | MediaFrame::RawRgba(cpu)) = &frame else {
                panic!("expected a CPU frame");
            };
            assert_eq!(cpu.rgba[..4], [30, 60, 100, 128]);
            assert_eq!(
                matches!(frame, MediaFrame::CpuRgba(_)),
                premultiplied,
                "ExtraSamples {extra_samples}"
            );
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn grey_and_rgb_samples_are_widened_to_rgba_as_decoded() {
        use ::image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

        let samples: Vec<u8> = (0..18).map(|index| (index * 37 % 256) as u8).collect();
        for color in [
            ExtendedColorType::L8,
            ExtendedColorType::La8,
            ExtendedColorType::Rgb8,
        ] {
            let mut file = Vec::new();
            let channels = usize::from(color.channel_count());
            PngEncoder::new(&mut file)
                .write_image(&samples[..6 * channels], 3, 2, color)
                .expect("encode PNG");
            let expected = ::image::load_from_memory(&file)
                .expect("decode")
                .into_rgba8();
            let frame = open(&file, "png").expect("open").frame().expect("frame");
            let (MediaFrame::CpuRgba(cpu) | MediaFrame::RawRgba(cpu)) = &frame else {
                panic!("expected a CPU frame");
            };
            assert_eq!(*cpu.rgba, expected.into_raw(), "{color:?}");
        }
    }

    fn open(file: &[u8], extension: &str) -> Result<ImageFileResolver, MediaError> {
        let path = temp_png_path().with_extension(extension);
        fs::write(&path, file).expect("write image");
        let resolver = ImageFileResolver::open(path.to_string_lossy().to_string());
        let _ = fs::remove_file(path);
        resolver
    }

    #[test]
    fn float_tiff_samples_keep_light_above_one_and_drop_what_isnt_a_number() {
        use ::image::{ExtendedColorType, ImageEncoder, codecs::tiff::TiffEncoder};

        let samples: [f32; 8] = [2.0, 0.5, -0.25, 1.0, f32::NAN, f32::INFINITY, 0.0, 1.0];
        let mut file = Vec::new();
        TiffEncoder::new(Cursor::new(&mut file))
            .write_image(
                bytemuck::cast_slice(&samples),
                2,
                1,
                ExtendedColorType::Rgba32F,
            )
            .expect("encode float TIFF");
        let frame = open(&file, "tiff").expect("open").frame().expect("frame");
        let MediaFrame::LinearRgba(frame) = frame else {
            panic!("a float TIFF is linear half floats");
        };
        let light: Vec<f32> = frame.rgba.iter().map(|value| value.to_f32()).collect();
        let srgb_to_linear = crate::gpu::color::srgb_to_linear;
        let close = |got: f32, expected: f32| (got - expected).abs() <= expected * 1e-3;
        assert!(
            close(light[0], srgb_to_linear(2.0)) && light[0] > 4.0,
            "{light:?}"
        );
        assert!(close(light[1], srgb_to_linear(0.5)), "{light:?}");
        assert_eq!(light[2..], [0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    }

    fn temp_png_path() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        std::env::temp_dir().join(format!("lumen-image-resolver-{unique}.png"))
    }
}
