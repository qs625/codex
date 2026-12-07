use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::LazyLock;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use utils_string::approx_bytes_for_tokens;
use image::ColorType;
use image::DynamicImage;
use image::GenericImageView;
use image::ImageEncoder;
use image::ImageFormat;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use lru::LruCache;
use sha1::Digest;
use sha1::Sha1;

/// Maximum width or height used when resizing images before uploading.
pub const MAX_DIMENSION: u32 = 2048;

/// Maximum original-detail image patches used by the model-visible byte estimator.
pub const ORIGINAL_IMAGE_MAX_PATCHES: usize = 10_000;

/// Per-image encoded-byte budget for inline data URLs that enter the model
/// context. 600 KiB of image bytes becomes ~800 KiB of base64, inside the
/// 700-900 KiB target.
pub const INLINE_IMAGE_TARGET_BYTES: usize = 600 * 1024;

/// Whole-request inline-image budget, in encoded image bytes (before base64).
/// Kept well under the default 7.2 MB request limit so text, tools and
/// reasoning still fit. Shared by the request projection and the byte gate.
pub const INLINE_IMAGE_BATCH_BUDGET_BYTES: usize = 3 * 1024 * 1024;

/// Lower bound for a per-image budget when a request carries many images.
pub const INLINE_IMAGE_MIN_TARGET_BYTES: usize = 96 * 1024;

const ORIGINAL_IMAGE_PATCH_SIZE: u32 = 32;
const ORIGINAL_IMAGE_ESTIMATE_CACHE_SIZE: usize = 32;

pub mod error;

pub use crate::error::ImageProcessingError;

#[derive(Debug, Clone)]
pub struct EncodedImage {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

impl EncodedImage {
    pub fn into_data_url(self) -> String {
        let encoded = BASE64_STANDARD.encode(&self.bytes);
        format!("data:{};base64,{encoded}", self.mime)
    }
}

pub fn decode_base64_image_bytes(
    payload: impl AsRef<[u8]>,
) -> Result<Vec<u8>, base64::DecodeError> {
    BASE64_STANDARD.decode(payload)
}

/// Returns the base64 payload for inline image data URLs that are eligible for image-cost
/// estimation.
pub fn base64_image_data_url_payload(url: &str) -> Option<&str> {
    if !url
        .get(.."data:".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"))
    {
        return None;
    }
    let comma_index = url.find(',')?;
    let metadata = &url[..comma_index];
    let payload = &url[comma_index + 1..];

    let metadata_without_scheme = &metadata["data:".len()..];
    let mut metadata_parts = metadata_without_scheme.split(';');
    let mime_type = metadata_parts.next().unwrap_or_default();
    let has_base64_marker = metadata_parts.any(|part| part.eq_ignore_ascii_case("base64"));
    if !mime_type
        .get(.."image/".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"))
    {
        return None;
    }
    if !has_base64_marker {
        return None;
    }
    Some(payload)
}

/// Estimates model-visible bytes for a `detail: "original"` inline image data URL.
///
/// Returns `None` when the URL is not a supported base64 image data URL or when image dimensions
/// cannot be decoded.
pub fn estimate_original_image_data_url_bytes(image_url: &str) -> Option<i64> {
    let key = sha1_digest(image_url.as_bytes());
    ORIGINAL_IMAGE_ESTIMATE_CACHE.get_or_insert_with(key, || {
        let payload = match base64_image_data_url_payload(image_url) {
            Some(payload) => payload,
            None => {
                tracing::trace!("skipping original-detail estimate for non-base64 image data URL");
                return None;
            }
        };
        let bytes = match decode_base64_image_bytes(payload) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::trace!("failed to decode original-detail image payload: {error}");
                return None;
            }
        };
        let (width, height) = match dimensions_from_memory(&bytes) {
            Ok(dimensions) => dimensions,
            Err(error) => {
                tracing::trace!("failed to decode original-detail image bytes: {error}");
                return None;
            }
        };
        let width = i64::from(width);
        let height = i64::from(height);
        let patch_size = i64::from(ORIGINAL_IMAGE_PATCH_SIZE);
        let patches_wide = width.saturating_add(patch_size.saturating_sub(1)) / patch_size;
        let patches_high = height.saturating_add(patch_size.saturating_sub(1)) / patch_size;
        let patch_count = patches_wide.saturating_mul(patches_high);
        let patch_count = usize::try_from(patch_count).unwrap_or(usize::MAX);
        let patch_count = patch_count.min(ORIGINAL_IMAGE_MAX_PATCHES);
        Some(i64::try_from(approx_bytes_for_tokens(patch_count)).unwrap_or(i64::MAX))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptImageMode {
    ResizeToFit,
    Original,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ImageCacheKey {
    digest: [u8; 20],
    mode: PromptImageMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CompressedImageCacheKey {
    digest: [u8; 20],
    target_bytes: usize,
    kind: CompressedImageKind,
}

/// Which encoder family produced a cached compression result. The two variants
/// pick different codecs for the same source bytes, so they must not share an
/// entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CompressedImageKind {
    Any,
    PngOnly,
}

struct ImageLruCache<K, V> {
    inner: Mutex<LruCache<K, V>>,
}

impl<K, V> ImageLruCache<K, V>
where
    K: Eq + std::hash::Hash,
{
    fn new(capacity: NonZeroUsize) -> Self {
        Self {
            inner: Mutex::new(LruCache::new(capacity)),
        }
    }

    fn get_or_insert_with(&self, key: K, value: impl FnOnce() -> V) -> V
    where
        V: Clone,
    {
        let Ok(mut guard) = self.inner.lock() else {
            return value();
        };
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
        let value = value();
        guard.put(key, value.clone());
        value
    }

    fn get_or_try_insert_with<E>(
        &self,
        key: K,
        value: impl FnOnce() -> Result<V, E>,
    ) -> Result<V, E>
    where
        V: Clone,
    {
        let Ok(mut guard) = self.inner.lock() else {
            return value();
        };
        if let Some(cached) = guard.get(&key) {
            return Ok(cached.clone());
        }
        let value = value()?;
        guard.put(key, value.clone());
        Ok(value)
    }

    #[cfg(test)]
    fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.clear();
        }
    }
}

static IMAGE_CACHE: LazyLock<ImageLruCache<ImageCacheKey, EncodedImage>> =
    LazyLock::new(|| ImageLruCache::new(NonZeroUsize::new(32).unwrap_or(NonZeroUsize::MIN)));

static COMPRESSED_IMAGE_CACHE: LazyLock<
    ImageLruCache<CompressedImageCacheKey, Option<EncodedImage>>,
> = LazyLock::new(|| ImageLruCache::new(NonZeroUsize::new(32).unwrap_or(NonZeroUsize::MIN)));

static ORIGINAL_IMAGE_ESTIMATE_CACHE: LazyLock<ImageLruCache<[u8; 20], Option<i64>>> =
    LazyLock::new(|| {
        ImageLruCache::new(
            NonZeroUsize::new(ORIGINAL_IMAGE_ESTIMATE_CACHE_SIZE).unwrap_or(NonZeroUsize::MIN),
        )
    });

pub fn load_for_prompt_bytes(
    path: &Path,
    file_bytes: Vec<u8>,
    mode: PromptImageMode,
) -> Result<EncodedImage, ImageProcessingError> {
    let path_buf = path.to_path_buf();

    let key = ImageCacheKey {
        digest: sha1_digest(&file_bytes),
        mode,
    };

    IMAGE_CACHE.get_or_try_insert_with(key, move || {
        let format = match image::guess_format(&file_bytes) {
            Ok(ImageFormat::Png) => Some(ImageFormat::Png),
            Ok(ImageFormat::Jpeg) => Some(ImageFormat::Jpeg),
            Ok(ImageFormat::Gif) => Some(ImageFormat::Gif),
            Ok(ImageFormat::WebP) => Some(ImageFormat::WebP),
            _ => None,
        };

        let dynamic = image::load_from_memory(&file_bytes)
            .map_err(|source| ImageProcessingError::decode_error(&path_buf, source))?;

        let (width, height) = dynamic.dimensions();

        let encoded = if mode == PromptImageMode::Original
            || (width <= MAX_DIMENSION && height <= MAX_DIMENSION)
        {
            if let Some(format) = format.filter(|format| can_preserve_source_bytes(*format)) {
                let mime = format_to_mime(format);
                EncodedImage {
                    bytes: file_bytes,
                    mime,
                    width,
                    height,
                }
            } else {
                let (bytes, output_format) = encode_image(&dynamic, ImageFormat::Png)?;
                let mime = format_to_mime(output_format);
                EncodedImage {
                    bytes,
                    mime,
                    width,
                    height,
                }
            }
        } else {
            let resized = dynamic.resize(MAX_DIMENSION, MAX_DIMENSION, FilterType::Triangle);
            let target_format = format
                .filter(|format| can_preserve_source_bytes(*format))
                .unwrap_or(ImageFormat::Png);
            let (bytes, output_format) = encode_image(&resized, target_format)?;
            let mime = format_to_mime(output_format);
            EncodedImage {
                bytes,
                mime,
                width: resized.width(),
                height: resized.height(),
            }
        };

        Ok(encoded)
    })
}

pub fn dimensions_from_memory(bytes: &[u8]) -> Result<(u32, u32), ImageProcessingError> {
    let dynamic = image::load_from_memory(bytes)
        .map_err(|source| ImageProcessingError::DecodeMemory { source })?;
    Ok(dynamic.dimensions())
}

/// Per-image target for a batch that carries `count` inline images.
///
/// A single image gets [`INLINE_IMAGE_TARGET_BYTES`]; a crowded request splits
/// [`INLINE_IMAGE_BATCH_BUDGET_BYTES`] instead, never going below
/// [`INLINE_IMAGE_MIN_TARGET_BYTES`].
pub fn inline_image_target_bytes(count: usize) -> usize {
    if count <= 1 {
        return INLINE_IMAGE_TARGET_BYTES;
    }
    (INLINE_IMAGE_BATCH_BUDGET_BYTES / count)
        .clamp(INLINE_IMAGE_MIN_TARGET_BYTES, INLINE_IMAGE_TARGET_BYTES)
}

/// Compress one inline base64 image data URL to fit `target_bytes`.
///
/// `target_bytes` counts decoded image bytes, i.e. the payload that becomes
/// base64 on the wire. Images that already fit the dimension and byte budget are
/// returned byte-for-byte (same string). Anything that is not a decodable inline
/// image is also returned unchanged; callers must never lose an attachment
/// because compression failed.
pub fn compress_inline_image_data_url(image_url: &str, target_bytes: usize) -> String {
    let Some(payload) = base64_image_data_url_payload(image_url) else {
        return image_url.to_string();
    };
    let Ok(bytes) = decode_base64_image_bytes(payload) else {
        return image_url.to_string();
    };
    let Some((width, height)) = header_dimensions(&bytes) else {
        return image_url.to_string();
    };
    if bytes.len() <= target_bytes && width <= MAX_DIMENSION && height <= MAX_DIMENSION {
        return image_url.to_string();
    }

    let key = CompressedImageCacheKey {
        digest: sha1_digest(&bytes),
        target_bytes,
        kind: CompressedImageKind::Any,
    };
    let encoded = COMPRESSED_IMAGE_CACHE.get_or_insert_with(key, || {
        match compress_image_bytes(&bytes, target_bytes) {
            // Never make the request larger than it already was: a lossless
            // WebP re-encode of a small, flat PNG can exceed the source PNG,
            // and a candidate that missed the budget must not be shipped just
            // because it was the smallest one we could produce. Drop those
            // here so a cached entry is always a strict improvement.
            Ok(encoded) if encoded.bytes.len() < bytes.len() => Some(encoded),
            Ok(_) => None,
            Err(error) => {
                tracing::warn!(
                    original_bytes = bytes.len(),
                    %error,
                    "failed to compress inline image; sending original bytes"
                );
                None
            }
        }
    });
    match encoded {
        Some(encoded) => encoded.into_data_url(),
        None => image_url.to_string(),
    }
}

/// Like [`compress_inline_image_data_url`], but only ever emits PNG.
///
/// `ImageGenerationCall.result` is bare base64 that consumers wrap as
/// `data:image/png;base64,...`, so switching to JPEG/WebP there would change
/// the declared MIME type. This variant downscales and re-encodes losslessly,
/// and returns the original when that would not shrink the payload.
pub fn compress_inline_png_data_url(image_url: &str, target_bytes: usize) -> String {
    let Some(payload) = base64_image_data_url_payload(image_url) else {
        return image_url.to_string();
    };
    let Ok(bytes) = decode_base64_image_bytes(payload) else {
        return image_url.to_string();
    };
    let Some((width, height)) = header_dimensions(&bytes) else {
        return image_url.to_string();
    };
    if width <= MAX_DIMENSION && height <= MAX_DIMENSION && bytes.len() <= target_bytes {
        return image_url.to_string();
    }
    let key = CompressedImageCacheKey {
        digest: sha1_digest(&bytes),
        target_bytes,
        kind: CompressedImageKind::PngOnly,
    };
    let encoded = COMPRESSED_IMAGE_CACHE.get_or_insert_with(key, || {
        compress_png_bytes(&bytes, target_bytes)
    });
    match encoded {
        Some(encoded) => encoded.into_data_url(),
        None => image_url.to_string(),
    }
}

/// Lossless PNG-only compression. Returns the smallest shrinking candidate, or
/// `None` when nothing beats the source bytes.
fn compress_png_bytes(bytes: &[u8], target_bytes: usize) -> Option<EncodedImage> {
    let Ok(dynamic) = image::load_from_memory(bytes) else {
        return None;
    };
    let (width, height) = dynamic.dimensions();
    let (source_width, source_height) = (width, height);
    let initial_scale = if width.max(height) > MAX_DIMENSION {
        f64::from(MAX_DIMENSION) / f64::from(width.max(height))
    } else {
        1.0
    };
    let mut best: Option<EncodedImage> = None;
    for extra in [1.0_f64, 0.75, 0.5625] {
        let scale = initial_scale * extra;
        let width = ((f64::from(source_width) * scale).round() as u32).max(1);
        let height = ((f64::from(source_height) * scale).round() as u32).max(1);
        let resized = if width == dynamic.width() && height == dynamic.height() {
            std::borrow::Cow::Borrowed(&dynamic)
        } else {
            std::borrow::Cow::Owned(dynamic.resize_exact(width, height, FilterType::Triangle))
        };
        let Ok(encoded) = encode_png_best(&resized) else {
            continue;
        };
        let candidate = EncodedImage {
            bytes: encoded,
            mime: format_to_mime(ImageFormat::Png),
            width: resized.width(),
            height: resized.height(),
        };
        if candidate.bytes.len() < bytes.len() && candidate.bytes.len() <= target_bytes {
            return Some(candidate);
        }
        if candidate.bytes.len() < bytes.len()
            && best
                .as_ref()
                .is_none_or(|best| candidate.bytes.len() < best.bytes.len())
        {
            best = Some(candidate);
        }
    }
    best
}

fn encode_png_best(image: &DynamicImage) -> Result<Vec<u8>, ImageProcessingError> {
    use image::codecs::png::CompressionType;
    use image::codecs::png::FilterType as PngFilter;
    let mut buffer = Vec::new();
    let rgba = image.to_rgba8();
    let encoder =
        PngEncoder::new_with_quality(&mut buffer, CompressionType::Best, PngFilter::Adaptive);
    encoder
        .write_image(
            rgba.as_raw(),
            image.width(),
            image.height(),
            ColorType::Rgba8.into(),
        )
        .map_err(|source| ImageProcessingError::Encode {
            format: ImageFormat::Png,
            source,
        })?;
    Ok(buffer)
}

/// Dimensions from the image header only. Falls back to a full decode for
/// formats whose header the `image` crate cannot inspect cheaply.
fn header_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()
        && let Ok(dimensions) = reader.into_dimensions()
    {
        return Some(dimensions);
    }
    dimensions_from_memory(bytes).ok()
}

/// Encodes the smallest result it can produce within a bounded number of
/// attempts. Returns the best candidate even when it still exceeds the target.
fn compress_image_bytes(
    bytes: &[u8],
    target_bytes: usize,
) -> Result<EncodedImage, ImageProcessingError> {
    let dynamic = image::load_from_memory(bytes)
        .map_err(|source| ImageProcessingError::DecodeMemory { source })?;
    let (width, height) = dynamic.dimensions();
    // A decoded PNG is almost always RGBA even when every pixel is opaque.
    // Only real transparency forces the lossless/WebP path; an opaque
    // screenshot can use JPEG and shrink by an order of magnitude.
    let has_alpha = dynamic.color().has_alpha() && {
        let rgba = dynamic.to_rgba8();
        rgba.pixels().any(|pixel| pixel[3] < 255)
    };
    let longest_edge = width.max(height);
    let initial_scale = if longest_edge > MAX_DIMENSION {
        f64::from(MAX_DIMENSION) / f64::from(longest_edge)
    } else {
        1.0
    };
    // Two extra shrink steps (0.75, 0.5625) on top of the dimension cap.
    let scales = [1.0, 0.75, 0.5625];
    let jpeg_qualities = [85u8, 75, 65];
    let mut best: Option<EncodedImage> = None;

    for scale in scales.iter() {
        let scale = initial_scale * scale;
        let width = ((f64::from(width) * scale).round() as u32).max(1);
        let height = ((f64::from(height) * scale).round() as u32).max(1);
        let resized = if width == dynamic.width() && height == dynamic.height() {
            std::borrow::Cow::Borrowed(&dynamic)
        } else {
            std::borrow::Cow::Owned(dynamic.resize_exact(width, height, FilterType::Triangle))
        };

        let mut candidates: Vec<(Vec<u8>, ImageFormat)> = Vec::new();
        if has_alpha {
            // Lossless WebP is the only alpha-preserving WebP encoder in
            // `image` 0.25, and JPEG would destroy transparency, so alpha
            // images never fall back to JPEG.
            if let Ok((bytes, format)) = encode_image(&resized, ImageFormat::WebP) {
                candidates.push((bytes, format));
            }
        } else {
            for quality in jpeg_qualities {
                if let Ok(bytes) = encode_jpeg_with_quality(&resized, quality) {
                    candidates.push((bytes, ImageFormat::Jpeg));
                }
            }
        }

        for (encoded, format) in candidates {
            let candidate = EncodedImage {
                bytes: encoded,
                mime: format_to_mime(format),
                width: resized.width(),
                height: resized.height(),
            };
            if candidate.bytes.len() <= target_bytes {
                return Ok(candidate);
            }
            if best
                .as_ref()
                .is_none_or(|best| candidate.bytes.len() < best.bytes.len())
            {
                best = Some(candidate);
            }
        }
    }

    let best = best.ok_or_else(|| ImageProcessingError::UnsupportedImageFormat {
        mime: "inline image".to_string(),
    })?;
    if best.bytes.len() > target_bytes {
        tracing::warn!(
            original_bytes = bytes.len(),
            final_bytes = best.bytes.len(),
            target_bytes,
            mime = %best.mime,
            "inline image still exceeds its byte budget after compression"
        );
    }
    Ok(best)
}

fn encode_jpeg_with_quality(
    image: &DynamicImage,
    quality: u8,
) -> Result<Vec<u8>, ImageProcessingError> {
    let mut buffer = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut buffer, quality);
    encoder
        .encode_image(image)
        .map_err(|source| ImageProcessingError::Encode {
            format: ImageFormat::Jpeg,
            source,
        })?;
    Ok(buffer)
}

fn sha1_digest(bytes: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    let result = hasher.finalize();
    let mut out = [0; 20];
    out.copy_from_slice(&result);
    out
}

fn can_preserve_source_bytes(format: ImageFormat) -> bool {
    // Public API docs explicitly call out non-animated GIF support only.
    // Preserve byte-for-byte only for formats we can safely pass through.
    matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    )
}

fn encode_image(
    image: &DynamicImage,
    preferred_format: ImageFormat,
) -> Result<(Vec<u8>, ImageFormat), ImageProcessingError> {
    let target_format = match preferred_format {
        ImageFormat::Jpeg => ImageFormat::Jpeg,
        ImageFormat::WebP => ImageFormat::WebP,
        _ => ImageFormat::Png,
    };

    let mut buffer = Vec::new();

    match target_format {
        ImageFormat::Png => {
            let rgba = image.to_rgba8();
            let encoder = PngEncoder::new(&mut buffer);
            encoder
                .write_image(
                    rgba.as_raw(),
                    image.width(),
                    image.height(),
                    ColorType::Rgba8.into(),
                )
                .map_err(|source| ImageProcessingError::Encode {
                    format: target_format,
                    source,
                })?;
        }
        ImageFormat::Jpeg => {
            let mut encoder = JpegEncoder::new_with_quality(&mut buffer, 85);
            encoder
                .encode_image(image)
                .map_err(|source| ImageProcessingError::Encode {
                    format: target_format,
                    source,
                })?;
        }
        ImageFormat::WebP => {
            let rgba = image.to_rgba8();
            let encoder = WebPEncoder::new_lossless(&mut buffer);
            encoder
                .write_image(
                    rgba.as_raw(),
                    image.width(),
                    image.height(),
                    ColorType::Rgba8.into(),
                )
                .map_err(|source| ImageProcessingError::Encode {
                    format: target_format,
                    source,
                })?;
        }
        _ => unreachable!("unsupported target_format should have been handled earlier"),
    }

    Ok((buffer, target_format))
}

fn format_to_mime(format: ImageFormat) -> String {
    match format {
        ImageFormat::Jpeg => "image/jpeg".to_string(),
        ImageFormat::Gif => "image/gif".to_string(),
        ImageFormat::WebP => "image/webp".to_string(),
        _ => "image/png".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use image::GenericImageView;
    use image::ImageBuffer;
    use image::Rgba;

    fn image_bytes(image: &ImageBuffer<Rgba<u8>, Vec<u8>>, format: ImageFormat) -> Vec<u8> {
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image.clone())
            .write_to(&mut encoded, format)
            .expect("encode image to bytes");
        encoded.into_inner()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn returns_original_image_when_within_bounds() {
        for (format, mime) in [
            (ImageFormat::Png, "image/png"),
            (ImageFormat::WebP, "image/webp"),
        ] {
            let image = ImageBuffer::from_pixel(64, 32, Rgba([10u8, 20, 30, 255]));
            let original_bytes = image_bytes(&image, format);

            let encoded = load_for_prompt_bytes(
                Path::new("in-memory-image"),
                original_bytes.clone(),
                PromptImageMode::ResizeToFit,
            )
            .expect("process image");

            assert_eq!(encoded.width, 64);
            assert_eq!(encoded.height, 32);
            assert_eq!(encoded.mime, mime);
            assert_eq!(encoded.bytes, original_bytes);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downscales_large_image() {
        for (format, mime) in [
            (ImageFormat::Png, "image/png"),
            (ImageFormat::WebP, "image/webp"),
        ] {
            let image = ImageBuffer::from_pixel(4096, 2048, Rgba([200u8, 10, 10, 255]));
            let original_bytes = image_bytes(&image, format);

            let processed = load_for_prompt_bytes(
                Path::new("in-memory-image"),
                original_bytes,
                PromptImageMode::ResizeToFit,
            )
            .expect("process image");

            assert!(processed.width <= MAX_DIMENSION);
            assert!(processed.height <= MAX_DIMENSION);
            assert_eq!(processed.mime, mime);

            let detected_format =
                image::guess_format(&processed.bytes).expect("detect resized output format");
            assert_eq!(detected_format, format);

            let loaded = image::load_from_memory(&processed.bytes)
                .expect("read resized bytes back into image");
            assert_eq!(loaded.dimensions(), (processed.width, processed.height));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downscales_tall_image_to_fit_square_bounds() {
        let image = ImageBuffer::from_pixel(1024, 4096, Rgba([200u8, 10, 10, 255]));
        let original_bytes = image_bytes(&image, ImageFormat::Png);

        let processed = load_for_prompt_bytes(
            Path::new("in-memory-image"),
            original_bytes,
            PromptImageMode::ResizeToFit,
        )
        .expect("process image");

        assert_eq!(processed.width, 512);
        assert_eq!(processed.height, MAX_DIMENSION);
        assert_eq!(processed.mime, "image/png");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn preserves_large_image_in_original_mode() {
        let image = ImageBuffer::from_pixel(4096, 2048, Rgba([180u8, 30, 30, 255]));
        let original_bytes = image_bytes(&image, ImageFormat::Png);

        let processed = load_for_prompt_bytes(
            Path::new("in-memory-image"),
            original_bytes.clone(),
            PromptImageMode::Original,
        )
        .expect("process image");

        assert_eq!(processed.width, 4096);
        assert_eq!(processed.height, 2048);
        assert_eq!(processed.mime, "image/png");
        assert_eq!(processed.bytes, original_bytes);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fails_cleanly_for_invalid_images() {
        let err = load_for_prompt_bytes(
            Path::new("in-memory-image"),
            b"not an image".to_vec(),
            PromptImageMode::ResizeToFit,
        )
        .expect_err("invalid image should fail");
        assert!(matches!(
            err,
            ImageProcessingError::Decode { .. }
                | ImageProcessingError::UnsupportedImageFormat { .. }
        ));
    }

    #[test]
    fn returns_dimensions_from_memory() {
        let image = ImageBuffer::from_pixel(17, 23, Rgba([10u8, 20, 30, 255]));
        let bytes = image_bytes(&image, ImageFormat::Png);

        let dimensions = dimensions_from_memory(&bytes).expect("decode dimensions");

        assert_eq!(dimensions, (17, 23));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reprocesses_updated_file_contents() {
        {
            IMAGE_CACHE.clear();
        }

        let first_image = ImageBuffer::from_pixel(32, 16, Rgba([20u8, 120, 220, 255]));
        let first_bytes = image_bytes(&first_image, ImageFormat::Png);

        let first = load_for_prompt_bytes(
            Path::new("in-memory-image"),
            first_bytes,
            PromptImageMode::ResizeToFit,
        )
        .expect("process first image");

        let second_image = ImageBuffer::from_pixel(96, 48, Rgba([50u8, 60, 70, 255]));
        let second_bytes = image_bytes(&second_image, ImageFormat::Png);

        let second = load_for_prompt_bytes(
            Path::new("in-memory-image"),
            second_bytes,
            PromptImageMode::ResizeToFit,
        )
        .expect("process updated image");

        assert_eq!(first.width, 32);
        assert_eq!(first.height, 16);
        assert_eq!(second.width, 96);
        assert_eq!(second.height, 48);
        assert_ne!(second.bytes, first.bytes);
    }

    fn data_url(bytes: &[u8], mime: &str) -> String {
        format!("data:{mime};base64,{}", BASE64_STANDARD.encode(bytes))
    }

    fn detail_rich_png(width: u32, height: u32) -> Vec<u8> {
        let mut image = ImageBuffer::from_pixel(width, height, Rgba([250u8, 250, 250, 255]));
        for y in 0..height {
            for x in 0..width {
                let pixel = if (x / 3 + y / 3) % 2 == 0 {
                    Rgba([16u8, 16, 16, 255])
                } else {
                    Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 233) as u8, 255])
                };
                image.put_pixel(x, y, pixel);
            }
        }
        image_bytes(&image, ImageFormat::Png)
    }

    #[test]
    fn compresses_detail_rich_screenshot_under_budget() {
        let original = detail_rich_png(2048, 1286);
        assert!(
            original.len() > 300 * 1024,
            "fixture must be large enough to be meaningful: {}",
            original.len()
        );
        let url = data_url(&original, "image/png");

        let compressed = compress_inline_image_data_url(&url, 600 * 1024);

        assert!(compressed.starts_with("data:image/"));
        let payload = base64_image_data_url_payload(&compressed).expect("inline payload");
        let bytes = decode_base64_image_bytes(payload).expect("decode compressed");
        assert!(
            bytes.len() <= 600 * 1024,
            "compressed to {} bytes",
            bytes.len()
        );
        let (width, height) = dimensions_from_memory(&bytes).expect("dimensions");
        assert!(width.max(height) <= MAX_DIMENSION);
        assert!(compressed.len() < url.len());
    }

    #[test]
    fn small_images_are_returned_byte_for_byte() {
        let image = ImageBuffer::from_pixel(200, 200, Rgba([10u8, 20, 30, 255]));
        let bytes = image_bytes(&image, ImageFormat::Png);
        let url = data_url(&bytes, "image/png");

        let compressed = compress_inline_image_data_url(&url, INLINE_IMAGE_TARGET_BYTES);

        assert_eq!(compressed, url);
    }

    #[test]
    fn compression_never_returns_a_larger_payload() {
        // A flat, oversized-but-tiny PNG: resizing + lossless WebP can be
        // bigger than the source, so the guard must return the original.
        let image = ImageBuffer::from_pixel(4096, 4096, Rgba([255u8, 255, 255, 255]));
        let bytes = image_bytes(&image, ImageFormat::Png);
        let url = data_url(&bytes, "image/png");

        let compressed = compress_inline_image_data_url(&url, 64 * 1024);

        assert!(
            compressed.len() <= url.len(),
            "compression must never grow the payload: {} -> {}",
            url.len(),
            compressed.len()
        );
    }

    #[test]
    fn alpha_is_preserved_when_compressing() {
        let mut image = ImageBuffer::from_pixel(2048, 1286, Rgba([0u8, 0, 0, 0]));
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let alpha = if (x + y) % 2 == 0 { 0 } else { 255 };
            *pixel = Rgba([200, 40, 10, alpha]);
        }
        let bytes = image_bytes(&image, ImageFormat::Png);
        let url = data_url(&bytes, "image/png");

        let compressed = compress_inline_image_data_url(&url, 96 * 1024);

        let payload = base64_image_data_url_payload(&compressed).expect("inline payload");
        let decoded = image::load_from_memory(&decode_base64_image_bytes(payload).unwrap())
            .expect("decode compressed");
        assert!(decoded.color().has_alpha());
        let rgba = decoded.to_rgba8();
        assert!(
            rgba.pixels().any(|pixel| pixel[3] < 255),
            "alpha channel must survive compression"
        );
    }

    #[test]
    fn cache_key_includes_the_byte_budget() {
        let original = detail_rich_png(1024, 768);
        let url = data_url(&original, "image/png");

        let tight = compress_inline_image_data_url(&url, 64 * 1024);
        let loose = compress_inline_image_data_url(&url, INLINE_IMAGE_TARGET_BYTES);

        assert_ne!(
            tight, loose,
            "different budgets must not share a cache entry"
        );
    }

    #[test]
    fn png_only_compression_keeps_png_and_does_not_share_the_generic_cache_entry() {
        let mut image = ImageBuffer::from_pixel(2048, 1286, Rgba([0u8, 0, 0, 0]));
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let alpha = if (x + y) % 2 == 0 { 0 } else { 255 };
            *pixel = Rgba([(x % 251) as u8, (y % 241) as u8, 120, alpha]);
        }
        let bytes = image_bytes(&image, ImageFormat::Png);
        let url = data_url(&bytes, "image/png");

        // The alpha image forces the generic path onto lossless WebP, so the
        // two calls must not reuse each other's cached result.
        let generic = compress_inline_image_data_url(&url, 96 * 1024);
        let png_only = compress_inline_png_data_url(&url, 96 * 1024);

        assert!(
            png_only.starts_with("data:image/png;base64,"),
            "png-only path must keep the PNG MIME type: {}",
            &png_only[..png_only.len().min(32)]
        );
        assert!(generic.starts_with("data:image/"));
        assert_ne!(generic, png_only);
        let payload = base64_image_data_url_payload(&png_only).expect("inline payload");
        let decoded = decode_base64_image_bytes(payload).expect("decode");
        assert!(decoded.len() < bytes.len(), "png-only path must shrink");
    }

    #[test]
    fn inline_image_target_splits_the_batch_budget() {
        assert_eq!(inline_image_target_bytes(0), INLINE_IMAGE_TARGET_BYTES);
        assert_eq!(inline_image_target_bytes(1), INLINE_IMAGE_TARGET_BYTES);
        assert_eq!(
            inline_image_target_bytes(10),
            INLINE_IMAGE_BATCH_BUDGET_BYTES / 10
        );
        // A few images still get the full per-image budget, not a tiny slice.
        assert_eq!(inline_image_target_bytes(4), INLINE_IMAGE_TARGET_BYTES);
        assert_eq!(
            inline_image_target_bytes(10_000),
            INLINE_IMAGE_MIN_TARGET_BYTES
        );
    }
}
