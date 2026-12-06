//! Image discovery and the batch resizing pipeline.
//!
//! Everything in this module is independent from the GUI so it can be tested
//! without creating a window.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};

/// The default longest edge of every resized image, in pixels.
pub const DEFAULT_LONG_EDGE: u32 = 1920;

/// One-click long-edge sizes, in pixels.
///
/// 1200 suits email and social media, 1600–1920 most web galleries, 2560 sharp
/// viewing on high-resolution laptops, and 3840 4K screens.
pub const LONG_EDGE_PRESETS: [u32; 5] = [1200, 1600, 1920, 2560, 3840];

/// The smallest and largest long edge that can be typed in.
pub const MIN_LONG_EDGE: u32 = 100;
pub const MAX_LONG_EDGE: u32 = 20_000;

/// Default JPEG quality used when re-encoding photos.
pub const JPEG_QUALITY: u8 = 92;

/// How every image in a batch is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeOptions {
    /// The longest edge of the output, in pixels. Images are never enlarged.
    pub max_edge: u32,
    /// The quality used when a JPEG has to be re-encoded.
    pub jpeg_quality: u8,
    /// Keep EXIF metadata (camera, capture date, copyright). The colour profile
    /// is always kept because dropping it changes how colours look.
    pub keep_metadata: bool,
}

impl Default for ResizeOptions {
    fn default() -> Self {
        Self {
            max_edge: DEFAULT_LONG_EDGE,
            jpeg_quality: JPEG_QUALITY,
            keep_metadata: true,
        }
    }
}

/// Parses a typed long edge, accepting values like `2400` or `2400 px`.
pub fn parse_long_edge(input: &str) -> Option<u32> {
    let digits = input.trim().trim_end_matches("px").trim();
    digits
        .parse::<u32>()
        .ok()
        .filter(|edge| (MIN_LONG_EDGE..=MAX_LONG_EDGE).contains(edge))
}

/// Why a user-entered folder name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderNameError {
    Empty,
    NotAllowed,
    InvalidCharacters,
    TrailingDotOrSpace,
    TooLong,
    Reserved,
}

/// Why an image could not be processed.
#[derive(Debug, Clone)]
pub enum ProcessError {
    Open(String),
    Read(String),
    Unsupported,
    Gif,
    Decode(String),
    Copy(String),
    Encode(String),
    Panic,
}

/// A successfully processed file.
#[derive(Debug, Clone)]
pub struct ProcessedImage {
    pub source_width: u32,
    pub source_height: u32,
    pub width: u32,
    pub height: u32,
    pub source_bytes: u64,
    pub output_bytes: u64,
}

/// The files found after expanding a drop.
#[derive(Debug, Default)]
pub struct CollectedImages {
    pub images: Vec<PathBuf>,
    /// Files and folders that could not be read or are not images.
    pub skipped: usize,
}

/// Expands files and folders into a sorted, de-duplicated list of images.
pub fn collect_images(paths: &[PathBuf]) -> CollectedImages {
    let mut collected = CollectedImages::default();
    let mut seen = HashSet::new();

    for path in paths {
        visit(path, 0, &mut collected, &mut seen);
    }

    collected
        .images
        .sort_by_key(|path| path.file_name().map(|name| name.to_ascii_lowercase()));

    collected
}

fn visit(path: &Path, depth: usize, collected: &mut CollectedImages, seen: &mut HashSet<String>) {
    // Hidden files inside dropped folders are system clutter (`.DS_Store`,
    // and the `._IMG_1234.jpg` resource forks macOS writes to exFAT cards).
    // Ignore them silently instead of reporting them as skipped or failed.
    let hidden = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'));
    if depth > 0 && hidden {
        return;
    }

    if depth > 16 {
        collected.skipped += 1;
        return;
    }

    if path.is_dir() {
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    visit(&entry.path(), depth + 1, collected, seen);
                }
            }
            Err(_) => collected.skipped += 1,
        }
        return;
    }

    if !path.is_file() {
        collected.skipped += 1;
        return;
    }

    if !is_supported_extension(path) {
        collected.skipped += 1;
        return;
    }

    // Windows paths are case-insensitive; normalising also prevents duplicates
    // when someone drops both a folder and one of its files.
    let key = path.to_string_lossy().to_lowercase();
    if seen.insert(key) {
        collected.images.push(path.to_path_buf());
    } else {
        collected.skipped += 1;
    }
}

fn is_supported_extension(path: &Path) -> bool {
    matches!(
        ImageFormat::from_path(path),
        Ok(ImageFormat::Jpeg
            | ImageFormat::Png
            | ImageFormat::WebP
            | ImageFormat::Gif
            | ImageFormat::Bmp
            | ImageFormat::Tiff
            | ImageFormat::Ico
            | ImageFormat::Pnm
            | ImageFormat::Tga
            | ImageFormat::Dds
            | ImageFormat::Hdr
            | ImageFormat::Farbfeld
            | ImageFormat::Qoi)
    )
}

/// Calculates the output size, only ever shrinking an image.
pub fn fit_within(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    if width == 0 || height == 0 || max_edge == 0 || width.max(height) <= max_edge {
        return (width, height);
    }

    let (width64, height64, max_edge64) =
        (u64::from(width), u64::from(height), u64::from(max_edge));

    if width >= height {
        let scaled_height = ((height64 * max_edge64 + width64 / 2) / width64).max(1) as u32;
        (max_edge, scaled_height)
    } else {
        let scaled_width = ((width64 * max_edge64 + height64 / 2) / height64).max(1) as u32;
        (scaled_width, max_edge)
    }
}

/// Decodes, resizes, and re-encodes a single image.
pub fn process_image(
    input: &Path,
    output: &Path,
    options: &ResizeOptions,
) -> Result<ProcessedImage, ProcessError> {
    let reader = ImageReader::open(input)
        .map_err(|error| ProcessError::Open(error.to_string()))?
        .with_guessed_format()
        .map_err(|error| ProcessError::Read(error.to_string()))?;

    let source_format = reader.format().ok_or(ProcessError::Unsupported)?;
    let source_bytes = fs::metadata(input)
        .map(|metadata| metadata.len())
        .unwrap_or_default();

    if source_format == ImageFormat::Gif {
        return Err(ProcessError::Gif);
    }

    let mut decoder = reader
        .into_decoder()
        .map_err(|error| ProcessError::Decode(error.to_string()))?;

    // Cameras store rotation in EXIF instead of rotating the pixels. Read the
    // orientation first so the dimensions we reason about match what a browser
    // will display.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let exif = decoder.exif_metadata().ok().flatten();
    let icc_profile = decoder.icc_profile().ok().flatten();

    let (raw_width, raw_height) = decoder.dimensions();
    let (source_width, source_height) = if rotates_dimensions(orientation) {
        (raw_height, raw_width)
    } else {
        (raw_width, raw_height)
    };
    let (width, height) = fit_within(source_width, source_height, options.max_edge);
    let output_format = ImageFormat::from_path(output).unwrap_or(source_format);

    let quality_differs =
        output_format == ImageFormat::Jpeg && options.jpeg_quality != JPEG_QUALITY;
    let unchanged = (width, height) == (source_width, source_height)
        && output_format == source_format
        && !quality_differs;

    let processed = |output_bytes| ProcessedImage {
        source_width,
        source_height,
        width,
        height,
        source_bytes,
        output_bytes,
    };

    if unchanged {
        // Nothing to resize: copying the original bytes avoids a generation of
        // JPEG loss and keeps the file exactly as it was.
        let nothing_to_strip = exif.is_none()
            && orientation == Orientation::NoTransforms
            && source_format != ImageFormat::Jpeg;

        if options.keep_metadata || nothing_to_strip {
            drop(decoder);
            write_atomically(output, |writer| {
                let mut source = File::open(input)?;
                std::io::copy(&mut source, writer).map(|_| ())
            })
            .map_err(|error| ProcessError::Copy(error.to_string()))?;
            return Ok(processed(file_size(output)));
        }

        // Metadata can be stripped from a JPEG without re-encoding, as long as
        // no EXIF rotation has to be baked into the pixels first.
        if source_format == ImageFormat::Jpeg && orientation == Orientation::NoTransforms {
            if let Some(stripped) = fs::read(input)
                .ok()
                .and_then(|bytes| strip_jpeg_metadata(&bytes))
            {
                drop(decoder);
                write_atomically(output, |writer| writer.write_all(&stripped))
                    .map_err(|error| ProcessError::Copy(error.to_string()))?;
                return Ok(processed(file_size(output)));
            }
        }
    }

    let mut image = DynamicImage::from_decoder(decoder)
        .map_err(|error| ProcessError::Decode(error.to_string()))?;
    image.apply_orientation(orientation);

    if (width, height) != (image.width(), image.height()) {
        image = image.resize_exact(width, height, FilterType::Lanczos3);
    }

    // The pixels are already rotated, so the EXIF orientation must be reset or
    // viewers would rotate the photo a second time.
    let exif = exif.filter(|_| options.keep_metadata).map(|mut exif| {
        let _ = Orientation::remove_from_exif_chunk(&mut exif);
        exif
    });

    save_image(
        &image,
        output,
        output_format,
        options.jpeg_quality,
        icc_profile,
        exif,
    )?;

    Ok(processed(file_size(output)))
}

fn file_size(path: &Path) -> u64 {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or_default()
}

fn rotates_dimensions(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

fn save_image(
    image: &DynamicImage,
    output: &Path,
    format: ImageFormat,
    jpeg_quality: u8,
    icc_profile: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
) -> Result<(), ProcessError> {
    // An embedded profile only makes sense if it describes the colour model
    // that is actually written (a CMYK profile on RGB pixels would be wrong).
    // JPEG and WebP outputs are written as RGB or greyscale.
    let grey = !image.color().has_color();
    let icc_profile = icc_profile.filter(|profile| icc_matches(profile, grey));

    write_atomically(output, |writer| {
        let result = match format {
            ImageFormat::Jpeg => encode_with_metadata(
                image,
                JpegEncoder::new_with_quality(&mut *writer, jpeg_quality.clamp(1, 100)),
                icc_profile,
                exif,
            ),
            ImageFormat::Png => {
                encode_with_metadata(image, PngEncoder::new(&mut *writer), icc_profile, exif)
            }
            ImageFormat::WebP => encode_with_metadata(
                image,
                WebPEncoder::new_lossless(&mut *writer),
                icc_profile,
                exif,
            ),
            ImageFormat::Tiff => {
                encode_with_metadata(image, TiffEncoder::new(&mut *writer), icc_profile, exif)
            }
            _ => image.write_to(&mut *writer, format),
        };

        result.map_err(std::io::Error::other)
    })
    .map_err(|error| ProcessError::Encode(error.to_string()))
}

fn encode_with_metadata(
    image: &DynamicImage,
    mut encoder: impl ImageEncoder,
    icc_profile: Option<Vec<u8>>,
    exif: Option<Vec<u8>>,
) -> image::ImageResult<()> {
    // Encoders that cannot store metadata report `Unsupported`; the image is
    // still worth writing in that case.
    if let Some(profile) = icc_profile {
        let _ = encoder.set_icc_profile(profile);
    }
    if let Some(exif) = exif {
        let _ = encoder.set_exif_metadata(exif);
    }
    image.write_with_encoder(encoder)
}

/// Checks that an ICC profile describes RGB (or greyscale) data.
pub fn icc_matches(profile: &[u8], grey: bool) -> bool {
    match profile.get(16..20) {
        Some(b"RGB ") => !grey,
        Some(b"GRAY") => grey,
        _ => false,
    }
}

/// Writes to a temporary file next to `output` and renames it into place, so
/// a failed or interrupted write never leaves a half-written photo behind.
fn write_atomically(
    output: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let file_name = output
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_owned());
    let temporary = output.with_file_name(format!(".{file_name}.partial"));

    let result = (|| {
        let mut writer = BufWriter::new(File::create(&temporary)?);
        write(&mut writer)?;
        writer.flush()?;
        drop(writer);
        fs::rename(&temporary, output)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result
}

/// Removes EXIF, XMP, IPTC and comment segments from a JPEG without touching
/// the compressed image data. The colour profile (APP2) and the segments that
/// affect decoding (JFIF, Adobe) are kept.
///
/// Returns `None` if the data is not a JPEG this function can walk safely.
pub fn strip_jpeg_metadata(data: &[u8]) -> Option<Vec<u8>> {
    if data.get(0..2)? != [0xFF, 0xD8] {
        return None;
    }

    let mut output = Vec::with_capacity(data.len());
    output.extend_from_slice(&[0xFF, 0xD8]);
    let mut index = 2;

    loop {
        if *data.get(index)? != 0xFF {
            return None;
        }

        // Markers may be preceded by any number of 0xFF fill bytes.
        while *data.get(index)? == 0xFF {
            index += 1;
        }

        let marker = data[index];
        index += 1;

        match marker {
            // Standalone markers without a length.
            0x01 | 0xD0..=0xD8 => output.extend_from_slice(&[0xFF, marker]),
            // Start of scan or end of image: everything after is copied as-is.
            0xD9 | 0xDA => {
                output.extend_from_slice(&[0xFF, marker]);
                output.extend_from_slice(&data[index..]);
                return Some(output);
            }
            _ => {
                let length_bytes = data.get(index..index + 2)?;
                let length = usize::from(u16::from_be_bytes([length_bytes[0], length_bytes[1]]));
                if length < 2 {
                    return None;
                }
                let segment = data.get(index..index + length)?;
                index += length;

                // APP1 = EXIF/XMP, APP13 = IPTC/Photoshop, COM = comment.
                if !matches!(marker, 0xE1 | 0xED | 0xFE) {
                    output.extend_from_slice(&[0xFF, marker]);
                    output.extend_from_slice(segment);
                }
            }
        }
    }
}

/// Picks a file name that does not overwrite an existing file.
///
/// `taken` contains lower-cased names already reserved during this batch.
pub fn unique_output_path(dir: &Path, file_name: &str, taken: &mut HashSet<String>) -> PathBuf {
    let source = Path::new(file_name);
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("image");
    let extension = source.extension().and_then(|extension| extension.to_str());

    for number in 1..=10_000 {
        let candidate = match (number, extension) {
            (1, Some(extension)) => format!("{stem}.{extension}"),
            (1, None) => stem.to_owned(),
            (_, Some(extension)) => format!("{stem} ({number}).{extension}"),
            (_, None) => format!("{stem} ({number})"),
        };

        let key = candidate.to_lowercase();
        let path = dir.join(&candidate);

        if !taken.contains(&key) && !path.exists() {
            taken.insert(key);
            return path;
        }
    }

    // Practically unreachable, but never loop forever.
    let fallback = format!("{stem}-{}", std::process::id());
    taken.insert(fallback.to_lowercase());
    dir.join(fallback)
}

/// Checks a user-entered folder name and returns it without surrounding space.
pub fn validate_folder_name(name: &str) -> Result<String, FolderNameError> {
    let name = name.trim();

    if name.is_empty() {
        return Err(FolderNameError::Empty);
    }

    if name == "." || name == ".." {
        return Err(FolderNameError::NotAllowed);
    }

    if name.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            )
    }) {
        return Err(FolderNameError::InvalidCharacters);
    }

    if name.ends_with('.') || name.ends_with(' ') {
        return Err(FolderNameError::TrailingDotOrSpace);
    }

    if name.chars().count() > 120 {
        return Err(FolderNameError::TooLong);
    }

    // CON, NUL, COM1, etc. are reserved on Windows even when an extension is
    // added, so compare the part before the first dot.
    let reserved_stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let is_reserved = matches!(reserved_stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || reserved_stem
            .strip_prefix("COM")
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=9).contains(&number))
        || reserved_stem
            .strip_prefix("LPT")
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=9).contains(&number));

    if is_reserved {
        return Err(FolderNameError::Reserved);
    }

    Ok(name.to_owned())
}

/// Formats a byte count for the file list.
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;

    let bytes = bytes as f64;

    // Switch to MB a little early so sizes never read "1000 KB".
    if bytes >= 1000.0 * KIB {
        format!("{:.1} MB", bytes / MIB)
    } else if bytes >= KIB {
        format!("{:.0} KB", bytes / KIB)
    } else {
        format!("{bytes:.0} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// A minimal little-endian EXIF (TIFF) chunk holding only an orientation.
    fn exif_with_orientation(orientation: u8) -> Vec<u8> {
        vec![
            0x49,
            0x49,
            0x2A,
            0x00,
            0x08,
            0x00,
            0x00,
            0x00, // header, IFD at 8
            0x01,
            0x00, // one entry
            0x12,
            0x01,
            0x03,
            0x00,
            0x01,
            0x00,
            0x00,
            0x00, // Orientation, SHORT, 1
            orientation,
            0x00,
            0x00,
            0x00, // value
            0x00,
            0x00,
            0x00,
            0x00, // no next IFD
        ]
    }

    /// A fake but well-formed-enough RGB ICC profile header.
    fn rgb_icc_profile() -> Vec<u8> {
        let mut profile = vec![0u8; 132];
        profile[0..4].copy_from_slice(&132u32.to_be_bytes());
        profile[16..20].copy_from_slice(b"RGB ");
        profile[36..40].copy_from_slice(b"acsp");
        profile
    }

    fn write_jpeg_with_metadata(path: &Path, width: u32, height: u32, orientation: u8) {
        let mut source = RgbImage::new(width, height);
        source.put_pixel(0, 0, Rgb([255, 0, 0]));

        let mut encoder =
            JpegEncoder::new_with_quality(BufWriter::new(File::create(path).unwrap()), 92);
        encoder.set_icc_profile(rgb_icc_profile()).unwrap();
        encoder
            .set_exif_metadata(exif_with_orientation(orientation))
            .unwrap();
        DynamicImage::ImageRgb8(source)
            .write_with_encoder(encoder)
            .unwrap();
    }

    /// Dimensions, EXIF and ICC profile of a written test image.
    type Metadata = ((u32, u32), Option<Vec<u8>>, Option<Vec<u8>>);

    fn read_metadata(path: &Path) -> Metadata {
        let mut decoder = ImageReader::open(path)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .into_decoder()
            .unwrap();
        let exif = decoder.exif_metadata().unwrap();
        let icc = decoder.icc_profile().unwrap();
        (decoder.dimensions(), exif, icc)
    }

    #[test]
    fn formats_byte_counts() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(70 * 1024), "70 KB");
        assert_eq!(format_bytes(1000 * 1024), "1.0 MB");
        assert_eq!(format_bytes(6 * 1024 * 1024), "6.0 MB");
    }

    #[test]
    fn parses_long_edges() {
        assert_eq!(parse_long_edge("2400"), Some(2400));
        assert_eq!(parse_long_edge(" 1080 px "), Some(1080));
        assert_eq!(parse_long_edge("50"), None);
        assert_eq!(parse_long_edge("abc"), None);
        assert_eq!(parse_long_edge("999999"), None);
    }

    #[test]
    fn icc_profiles_must_match_the_colour_model() {
        let rgb = rgb_icc_profile();
        assert!(icc_matches(&rgb, false));
        assert!(!icc_matches(&rgb, true));

        let mut cmyk = rgb.clone();
        cmyk[16..20].copy_from_slice(b"CMYK");
        assert!(!icc_matches(&cmyk, false));
        assert!(!icc_matches(&[1, 2, 3], false));
    }

    #[test]
    fn keeps_colour_profile_and_resets_orientation() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("rotated.jpg");
        let output = temp.path().join("out.jpg");

        // Stored landscape, displayed portrait (orientation 6 = rotate 90°).
        write_jpeg_with_metadata(&input, 300, 200, 6);

        let options = ResizeOptions {
            max_edge: 150,
            ..ResizeOptions::default()
        };
        let result = process_image(&input, &output, &options).unwrap();
        assert_eq!((result.width, result.height), (100, 150));

        let (dimensions, exif, icc) = read_metadata(&output);
        assert_eq!(dimensions, (100, 150), "pixels are rotated upright");
        assert_eq!(icc, Some(rgb_icc_profile()), "colour profile is kept");
        let exif = exif.expect("EXIF is kept");
        assert_eq!(
            Orientation::from_exif_chunk(&exif),
            Some(Orientation::NoTransforms),
            "orientation is reset so viewers do not rotate twice"
        );
    }

    #[test]
    fn strips_exif_but_keeps_colour_profile() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("rotated.jpg");
        let output = temp.path().join("out.jpg");
        write_jpeg_with_metadata(&input, 300, 200, 6);

        let options = ResizeOptions {
            max_edge: 150,
            keep_metadata: false,
            ..ResizeOptions::default()
        };
        process_image(&input, &output, &options).unwrap();

        let (dimensions, exif, icc) = read_metadata(&output);
        assert_eq!(dimensions, (100, 150));
        assert_eq!(exif, None);
        assert_eq!(icc, Some(rgb_icc_profile()));
    }

    #[test]
    fn strips_small_jpegs_without_reencoding() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("small.jpg");
        let output = temp.path().join("out.jpg");
        write_jpeg_with_metadata(&input, 64, 48, 1);

        let options = ResizeOptions {
            keep_metadata: false,
            ..ResizeOptions::default()
        };
        process_image(&input, &output, &options).unwrap();

        let (dimensions, exif, icc) = read_metadata(&output);
        assert_eq!(dimensions, (64, 48));
        assert_eq!(exif, None);
        assert_eq!(icc, Some(rgb_icc_profile()));
        assert_eq!(
            image::open(&input).unwrap().to_rgb8(),
            image::open(&output).unwrap().to_rgb8(),
            "pixels are untouched"
        );
        assert!(fs::metadata(&output).unwrap().len() < fs::metadata(&input).unwrap().len());
    }

    #[test]
    fn rejects_non_jpeg_data_when_stripping() {
        assert_eq!(strip_jpeg_metadata(b"not a jpeg"), None);
        assert_eq!(strip_jpeg_metadata(&[0xFF, 0xD8, 0xFF, 0xE1, 0x00]), None);
    }

    #[test]
    fn leaves_no_temporary_files_behind() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("in.png");
        let output_dir = temp.path().join("out");
        fs::create_dir(&output_dir).unwrap();
        RgbImage::new(2400, 1600).save(&input).unwrap();

        process_image(
            &input,
            &output_dir.join("in.png"),
            &ResizeOptions::default(),
        )
        .unwrap();

        let names: Vec<_> = fs::read_dir(&output_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("in.png")]);
    }

    #[test]
    fn fit_within_shrinks_landscape_images() {
        assert_eq!(fit_within(4000, 3000, 1920), (1920, 1440));
    }

    #[test]
    fn fit_within_shrinks_portrait_images() {
        assert_eq!(fit_within(3000, 4000, 1920), (1440, 1920));
    }

    #[test]
    fn fit_within_never_enlarges_images() {
        assert_eq!(fit_within(800, 600, 1920), (800, 600));
        assert_eq!(fit_within(1920, 1080, 1920), (1920, 1080));
    }

    #[test]
    fn fit_within_keeps_tiny_dimension() {
        assert_eq!(fit_within(10_000, 1, 1920), (1920, 1));
    }

    #[test]
    fn folder_names_are_validated() {
        assert_eq!(
            validate_folder_name("  web-ready  "),
            Ok("web-ready".to_owned())
        );
        assert!(validate_folder_name("").is_err());
        assert!(validate_folder_name("   ").is_err());
        assert!(validate_folder_name("bad/name").is_err());
        assert!(validate_folder_name("bad:name").is_err());
        assert!(validate_folder_name("trailing.").is_err());
        assert!(validate_folder_name("CON").is_err());
        assert!(validate_folder_name("lpt9.images").is_err());
        assert!(validate_folder_name("console").is_ok());
    }

    #[test]
    fn output_names_do_not_collide() {
        let temp = tempfile::tempdir().unwrap();
        let mut taken = HashSet::new();

        let first = unique_output_path(temp.path(), "photo.jpg", &mut taken);
        let second = unique_output_path(temp.path(), "PHOTO.JPG", &mut taken);
        let third = unique_output_path(temp.path(), "photo.jpg", &mut taken);

        assert_eq!(first.file_name().unwrap(), "photo.jpg");
        assert_eq!(second.file_name().unwrap(), "PHOTO (2).JPG");
        assert_eq!(third.file_name().unwrap(), "photo (3).jpg");
    }

    #[test]
    fn output_names_avoid_existing_files() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("photo.png"), b"existing").unwrap();

        let mut taken = HashSet::new();
        let path = unique_output_path(temp.path(), "photo.png", &mut taken);

        assert_eq!(path.file_name().unwrap(), "photo (2).png");
    }

    #[test]
    fn collects_images_recursively() {
        let temp = tempfile::tempdir().unwrap();
        let nested = temp.path().join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(temp.path().join("one.png"), b"not really an image").unwrap();
        fs::write(nested.join("two.JPG"), b"not really an image").unwrap();
        fs::write(temp.path().join("notes.txt"), b"ignore me").unwrap();
        fs::write(temp.path().join(".DS_Store"), b"finder clutter").unwrap();
        fs::write(nested.join("._two.JPG"), b"resource fork").unwrap();

        let collected = collect_images(&[temp.path().to_path_buf()]);

        assert_eq!(collected.images.len(), 2);
        assert_eq!(collected.skipped, 1);
    }

    #[test]
    fn processes_a_real_image() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("large.png");
        let output = temp.path().join("web-ready.png");

        let mut source = RgbImage::new(3000, 2000);
        source.put_pixel(0, 0, Rgb([255, 0, 0]));
        source.save(&input).unwrap();

        let result = process_image(&input, &output, &ResizeOptions::default()).unwrap();

        assert_eq!((result.source_width, result.source_height), (3000, 2000));
        assert_eq!((result.width, result.height), (1920, 1280));
        assert!(output.exists());
        assert!(result.output_bytes > 0);
    }

    #[test]
    fn leaves_small_images_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let input = temp.path().join("small.jpg");
        let output = temp.path().join("copy.jpg");

        RgbImage::new(640, 480).save(&input).unwrap();
        let result = process_image(&input, &output, &ResizeOptions::default()).unwrap();

        assert_eq!((result.width, result.height), (640, 480));
        assert_eq!(
            fs::read(&input).unwrap(),
            fs::read(&output).unwrap(),
            "images that need no resizing should be copied without re-encoding"
        );
    }
}
