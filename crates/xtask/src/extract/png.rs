//! Indexed PNG decoding for extracted graphics.
//!
//! [`decode`] accepts non-interlaced, indexed images with 2-, 4-, or 8-bit
//! pixels (and 4-bit grayscale images, whose inverted samples are the indices) and PNG's standard compression and filter methods. It verifies each
//! parsed chunk's CRC, ignores unknown ancillary chunks, rejects unknown
//! critical chunks and any byte following the `IEND` chunk, and returns
//! unpacked palette-index pixels in scanline order. [`decode_palette`] reads
//! an embedded `PLTE` chunk for assets whose in-game palette comes from the
//! PNG itself.
//!
//! A `PLTE` with more than `2^bit_depth` entries is malformed (PNG 1.2
//! §4.1.2). [`decode`] refuses it; libpng truncates it, so
//! [`decode_truncating_palette`] and [`decode_palette`] do the same for the
//! upstream PNGs that ship one.

use std::fmt;

use super::inflate::{self, InflateError};
use super::jasc_pal::Rgb888;

/// An error produced while decoding a PNG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngError {
    /// The PNG signature is missing or invalid.
    BadSignature,
    /// A chunk is incomplete or a required `IHDR`, `IDAT`, or `IEND` chunk is
    /// missing.
    Truncated,
    /// The `IHDR` describes an unsupported image shape.
    Unsupported(&'static str),
    /// The `IDAT` stream could not be inflated.
    Inflate(InflateError),
    /// A scanline has an unknown filter type.
    BadFilterType(u8),
    /// The inflated data does not contain every declared scanline. Carries
    /// the exact length IHDR's dimensions and bit depth imply and the
    /// inflated data's actual length.
    PixelDataTooShort {
        /// The exact length implied by the IHDR dimensions and bit depth.
        expected: usize,
        /// The inflated data's actual length.
        actual: usize,
    },
    /// The inflated data contains more bytes than every declared scanline
    /// accounts for; a well-formed PNG's IDAT stream inflates to exactly
    /// `scanline_size * height` bytes, so a longer payload is malformed
    /// rather than a valid image with trailing data to discard. Carries the
    /// exact length IHDR's dimensions and bit depth imply and the inflated
    /// data's actual length.
    PixelDataTooLong {
        /// The exact length implied by the IHDR dimensions and bit depth.
        expected: usize,
        /// The inflated data's actual length.
        actual: usize,
    },
    /// A chunk's CRC does not match its type and data.
    ChunkCrcMismatch([u8; 4]),
    /// One or more bytes followed the `IEND` chunk, PNG's required
    /// terminator.
    TrailingData,
    /// A chunk type this decoder does not recognize has its critical bit
    /// set, so it may carry semantics required to interpret the image.
    UnknownCriticalChunk([u8; 4]),
    /// A chunk type has a byte outside ASCII `A-Z`/`a-z`, which PNG 1.2 §3.3
    /// forbids and libpng's `check_chunk_name` refuses.
    InvalidChunkType([u8; 4]),
    /// The `PLTE` chunk is missing, empty, or contains a partial RGB entry.
    MissingOrBadPalette,
    /// The `PLTE` chunk exceeds PNG's 256-entry limit.
    TooManyPaletteEntries(usize),
    /// The `PLTE` chunk has more entries than the `IHDR` bit depth can index
    /// (at most `2^bit_depth`; PNG 1.2 §4.1.2).
    PaletteExceedsBitDepth {
        /// The number of `PLTE` entries.
        count: usize,
        /// The `IHDR` bit depth.
        bit_depth: u8,
    },
    /// The image's colour type may not carry a `PLTE` chunk (PNG 1.2 §4.1.2:
    /// it must not appear for colour types 0 and 4).
    PaletteForbiddenForColorType(u8),
    /// A critical chunk appears out of the order, or more often than, PNG
    /// allows, or `IEND` carries data.
    MalformedChunkStructure([u8; 4]),
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadSignature => write!(f, "not a PNG file (bad signature)"),
            Self::Truncated => write!(f, "PNG file truncated or missing a required chunk"),
            Self::Unsupported(what) => write!(f, "unsupported PNG shape: {what}"),
            Self::Inflate(err) => write!(f, "PNG IDAT stream: {err}"),
            Self::BadFilterType(byte) => write!(f, "invalid PNG scanline filter type {byte}"),
            Self::PixelDataTooShort { expected, actual } => write!(
                f,
                "PNG pixel data too short: IHDR dimensions imply exactly {expected} bytes, got {actual}"
            ),
            Self::PixelDataTooLong { expected, actual } => write!(
                f,
                "PNG pixel data too long: IHDR dimensions imply exactly {expected} bytes, got {actual}"
            ),
            Self::ChunkCrcMismatch(kind) => write!(
                f,
                "PNG {} chunk CRC mismatch",
                String::from_utf8_lossy(kind)
            ),
            Self::TrailingData => write!(f, "PNG has trailing data after its IEND chunk"),
            Self::UnknownCriticalChunk(kind) => write!(
                f,
                "PNG has unrecognized critical chunk {}",
                String::from_utf8_lossy(kind)
            ),
            Self::InvalidChunkType(kind) => write!(
                f,
                "PNG chunk type {} has a byte that is not an ASCII letter",
                kind.escape_ascii()
            ),
            Self::MalformedChunkStructure(kind) => write!(
                f,
                "PNG chunk {} is misplaced, repeated, or malformed",
                String::from_utf8_lossy(kind)
            ),
            Self::MissingOrBadPalette => {
                write!(
                    f,
                    "PNG has no PLTE chunk, an empty PLTE chunk, or a PLTE length that isn't a multiple of 3"
                )
            }
            Self::TooManyPaletteEntries(count) => write!(
                f,
                "PNG PLTE chunk declares {count} entries: the format allows at most 256"
            ),
            Self::PaletteExceedsBitDepth { count, bit_depth } => write!(
                f,
                "PNG PLTE chunk declares {count} entries: a {bit_depth}-bit indexed image can index at most {}",
                1usize << bit_depth
            ),
            Self::PaletteForbiddenForColorType(color_type) => write!(
                f,
                "PNG has a PLTE chunk, which colour type {color_type} images must not carry"
            ),
        }
    }
}

impl std::error::Error for PngError {}

impl From<InflateError> for PngError {
    fn from(err: InflateError) -> Self {
        Self::Inflate(err)
    }
}

/// A decoded indexed-colour bitmap in PNG scanline order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The source PNG's bit depth; each pixel is unpacked to one byte.
    pub bit_depth: u8,
    /// Palette indices in row-major order.
    pub pixels: Vec<u8>,
    /// Embedded `PLTE` entries in index order, or empty when `PLTE` is absent.
    pub palette: Vec<[u8; 3]>,
}

const SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
const CHUNK_LENGTH_SIZE: usize = size_of::<u32>();
const CHUNK_KIND_SIZE: usize = 4;
const CHUNK_HEADER_SIZE: usize = CHUNK_LENGTH_SIZE + CHUNK_KIND_SIZE;
const CHUNK_CRC_SIZE: usize = size_of::<u32>();
const IHDR_SIZE: usize = 13;
const IHDR: [u8; CHUNK_KIND_SIZE] = *b"IHDR";
const PLTE: [u8; CHUNK_KIND_SIZE] = *b"PLTE";
const IDAT: [u8; CHUNK_KIND_SIZE] = *b"IDAT";
const IEND: [u8; CHUNK_KIND_SIZE] = *b"IEND";
const INDEXED_COLOR_TYPE: u8 = 3;
/// `gbagfx` has no palette to read from a grayscale image and instead takes
/// each 4-bit sample inverted (`15 - sample`) as the palette index
/// (`tools/gbagfx/gfx.c`, `ConvertToTiles4Bpp`), so such an image decodes like
/// an indexed one that carries no `PLTE`.
const GRAYSCALE_COLOR_TYPE: u8 = 0;
const GRAYSCALE_INDEX_MAX: u8 = 15;
const DEFLATE_COMPRESSION_METHOD: u8 = 0;
const ADAPTIVE_FILTER_METHOD: u8 = 0;
const NO_INTERLACE: u8 = 0;
const ADAM7_INTERLACE: u8 = 1;
const ONE_BIT_DEPTH: u8 = 1;
const TWO_BIT_DEPTH: u8 = 2;
const FOUR_BIT_DEPTH: u8 = 4;
const EIGHT_BIT_DEPTH: u8 = 8;
const RGB_CHANNEL_COUNT: usize = 3;
/// Bit 5 of a chunk type's first byte: 0 for critical (uppercase), 1 for
/// ancillary (lowercase), per the PNG spec's chunk naming conventions.
const CHUNK_ANCILLARY_BIT: u8 = 0x20;
const MAX_PALETTE_ENTRIES: usize = 256;
const CRC32_REFLECTED_ISO_3309_POLYNOMIAL: u32 = 0xEDB8_8320;

#[derive(Clone, Copy, Default, PartialEq)]
enum ChunkStage {
    #[default]
    Start,
    Header,
    Palette,
    ImageData,
    Trailer,
}

impl ChunkStage {
    fn advance(self, kind: [u8; CHUNK_KIND_SIZE], data: &[u8]) -> Result<Self, PngError> {
        let next = match (self, kind) {
            (Self::Start, IHDR) => Some(Self::Header),
            (Self::Header, PLTE) => Some(Self::Palette),
            (Self::Header | Self::Palette | Self::ImageData, IDAT) => Some(Self::ImageData),
            (Self::Start, _)
            | (Self::ImageData, IHDR | PLTE)
            | (Self::Header | Self::Palette | Self::Trailer, IHDR | IDAT)
            | (Self::Palette | Self::Trailer, PLTE) => None,
            (Self::ImageData, _) => Some(Self::Trailer),
            (stage, _) => Some(stage),
        };
        match next {
            Some(stage) if kind != IEND || data.is_empty() => Ok(stage),
            _ => Err(PngError::MalformedChunkStructure(kind)),
        }
    }
}

struct Chunk<'a> {
    kind: [u8; CHUNK_KIND_SIZE],
    data: &'a [u8],
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..u8::BITS {
            let low_bit_mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (CRC32_REFLECTED_ISO_3309_POLYNOMIAL & low_bit_mask);
        }
    }
    !crc
}

fn read_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("caller supplies four bytes"))
}

fn read_chunks(mut rest: &[u8]) -> Result<Vec<Chunk<'_>>, PngError> {
    let mut chunks = Vec::new();
    let mut saw_iend = false;
    let mut stage = ChunkStage::default();
    while !rest.is_empty() {
        let header = rest.get(..CHUNK_HEADER_SIZE).ok_or(PngError::Truncated)?;
        let data_len = read_u32(&header[..CHUNK_LENGTH_SIZE]) as usize;
        let kind: [u8; CHUNK_KIND_SIZE] = header[CHUNK_LENGTH_SIZE..]
            .try_into()
            .expect("chunk header contains a four-byte type");
        // libpng validates the name as soon as it reads the chunk header
        // (`png_read_chunk_header`, pngrutil.c:213-215), before the data and
        // CRC, so a malformed name outranks a bad CRC or a truncated body.
        // Only the letter rule is applied; a lowercase reserved third byte is
        // left to the stage machine, as PNG 1.2 §3.3 tells decoders not to
        // complain about it (libpng 1.6.51 refuses it, no upstream asset has one).
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Err(PngError::InvalidChunkType(kind));
        }
        let data_start = CHUNK_HEADER_SIZE;
        let data_end = data_start
            .checked_add(data_len)
            .ok_or(PngError::Truncated)?;
        let crc_end = data_end
            .checked_add(CHUNK_CRC_SIZE)
            .ok_or(PngError::Truncated)?;
        if rest.len() < crc_end {
            return Err(PngError::Truncated);
        }
        let stored_crc = read_u32(&rest[data_end..crc_end]);
        let crc_input = &rest[CHUNK_LENGTH_SIZE..data_end];
        if crc32(crc_input) != stored_crc {
            return Err(PngError::ChunkCrcMismatch(kind));
        }
        let is_known = matches!(kind, IHDR | PLTE | IDAT | IEND);
        if !is_known && kind[0] & CHUNK_ANCILLARY_BIT == 0 {
            return Err(PngError::UnknownCriticalChunk(kind));
        }
        let data = &rest[data_start..data_end];
        stage = stage.advance(kind, data)?;
        let is_end = kind == IEND;
        chunks.push(Chunk { kind, data });
        rest = &rest[crc_end..];
        if is_end {
            saw_iend = true;
            break;
        }
    }
    if !saw_iend {
        return Err(PngError::Truncated);
    }
    if !rest.is_empty() {
        return Err(PngError::TrailingData);
    }
    Ok(chunks)
}

struct Header {
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    compression_method: u8,
    filter_method: u8,
    interlace_method: u8,
}

impl Header {
    fn parse(data: &[u8]) -> Result<Self, PngError> {
        let data: &[u8; IHDR_SIZE] = data.try_into().map_err(|_| PngError::Truncated)?;
        let &[width_0, width_1, width_2, width_3, height_0, height_1, height_2, height_3, bit_depth, color_type, compression_method, filter_method, interlace_method] =
            data;

        Ok(Self {
            width: u32::from_be_bytes([width_0, width_1, width_2, width_3]),
            height: u32::from_be_bytes([height_0, height_1, height_2, height_3]),
            bit_depth,
            color_type,
            compression_method,
            filter_method,
            interlace_method,
        })
    }

    fn validate(&self) -> Result<(), PngError> {
        if self.width == 0 || self.height == 0 {
            return Err(PngError::Unsupported("width or height is zero"));
        }
        match self.color_type {
            INDEXED_COLOR_TYPE => {}
            GRAYSCALE_COLOR_TYPE if self.bit_depth == FOUR_BIT_DEPTH => {}
            GRAYSCALE_COLOR_TYPE => {
                return Err(PngError::Unsupported("grayscale image is not 4-bit"));
            }
            _ => return Err(PngError::Unsupported("colour type is not 3 (indexed)")),
        }
        if !matches!(
            self.bit_depth,
            TWO_BIT_DEPTH | FOUR_BIT_DEPTH | EIGHT_BIT_DEPTH
        ) {
            return Err(PngError::Unsupported("bit depth is not 2, 4, or 8"));
        }
        if self.compression_method != DEFLATE_COMPRESSION_METHOD {
            return Err(PngError::Unsupported("compression method is not 0"));
        }
        if self.filter_method != ADAPTIVE_FILTER_METHOD {
            return Err(PngError::Unsupported("filter method is not 0"));
        }
        if self.interlace_method != NO_INTERLACE {
            return Err(PngError::Unsupported("image is interlaced"));
        }
        scanline_layout(self.width as usize, self.height as usize, self.bit_depth)?;
        Ok(())
    }
}

/// The largest width or height a PNG `IHDR` may carry (PNG 1.2 §11.2.2).
const PNG_MAX_DIMENSION: u32 = i32::MAX as u32;

impl Header {
    /// The `IHDR` checks palette extraction needs. `decode_palette` reads no
    /// pixels, so it skips the pixel decoder's shape limits (the 2, 4, and
    /// 8-bit depths, Adam7 interlacing, scanline size) and, like pinned
    /// `ReadPngPalette` (`tools/gbagfx/convert_png.c`), asks only for a
    /// well-formed indexed image, which includes the 1-bit depth and Adam7
    /// interlacing (interlace method 0 or 1).
    fn validate_palette_source(&self) -> Result<(), PngError> {
        if self.width == 0 || self.height == 0 {
            return Err(PngError::Unsupported("width or height is zero"));
        }
        // PNG 1.2 §11.2.2 caps both dimensions at 2^31 - 1; libpng rejects a
        // larger IHDR before it reads PLTE, so the palette path must too.
        if self.width > PNG_MAX_DIMENSION || self.height > PNG_MAX_DIMENSION {
            return Err(PngError::Unsupported("width or height exceeds 2^31 - 1"));
        }
        if self.color_type != INDEXED_COLOR_TYPE {
            return Err(PngError::Unsupported("colour type is not 3 (indexed)"));
        }
        if !matches!(
            self.bit_depth,
            ONE_BIT_DEPTH | TWO_BIT_DEPTH | FOUR_BIT_DEPTH | EIGHT_BIT_DEPTH
        ) {
            return Err(PngError::Unsupported(
                "indexed bit depth is not 1, 2, 4, or 8",
            ));
        }
        if self.compression_method != DEFLATE_COMPRESSION_METHOD {
            return Err(PngError::Unsupported("compression method is not 0"));
        }
        if self.filter_method != ADAPTIVE_FILTER_METHOD {
            return Err(PngError::Unsupported("filter method is not 0"));
        }
        if !matches!(self.interlace_method, NO_INTERLACE | ADAM7_INTERLACE) {
            return Err(PngError::Unsupported("interlace method is not 0 or 1"));
        }
        Ok(())
    }
}

/// The maximum inflated pixel data this decoder accepts, matching the
/// decompressed-size limit [`inflate::inflate_zlib`] already enforces: no
/// real `IDAT` stream this decoder inflates can exceed it, so `IHDR`
/// dimensions implying more are unsatisfiable by any legitimate PNG and are
/// rejected up front rather than after an inflate pass. GBA assets are far
/// smaller than this bound.
const MAX_PIXEL_DATA_BYTES: usize = 64 * 1024 * 1024;

/// Computes the scanline byte layout `width`, `height`, and `bit_depth`
/// imply: each packed row's byte count, the filter-prefixed scanline size,
/// and the exact inflated length a well-formed image of this shape has.
///
/// Uses checked arithmetic throughout so that on hosts where `usize` is
/// narrower than 64 bits, an extreme `IHDR` cannot wrap the computed sizes
/// into a small number before the later length checks can catch it.
///
/// # Errors
///
/// Returns [`PngError::Unsupported`] when the computation overflows `usize`
/// or when the resulting length would exceed [`MAX_PIXEL_DATA_BYTES`].
fn scanline_layout(
    width: usize,
    height: usize,
    bit_depth: u8,
) -> Result<(usize, usize, usize), PngError> {
    const OVERFLOW: PngError =
        PngError::Unsupported("IHDR dimensions overflow scanline size arithmetic");
    const TOO_LARGE: PngError =
        PngError::Unsupported("IHDR dimensions imply more pixel data than this decoder accepts");

    let packed_row_bytes = width
        .checked_mul(usize::from(bit_depth))
        .map(|bits| bits.div_ceil(8))
        .ok_or(OVERFLOW)?;
    let scanline_size = FILTER_PREFIX_SIZE
        .checked_add(packed_row_bytes)
        .ok_or(OVERFLOW)?;
    let expected_len = scanline_size.checked_mul(height).ok_or(OVERFLOW)?;
    if expected_len > MAX_PIXEL_DATA_BYTES {
        return Err(TOO_LARGE);
    }
    Ok((packed_row_bytes, scanline_size, expected_len))
}

/// How [`decode`] treats a `PLTE` with more entries than the bit depth can
/// index (PNG 1.2 §4.1.2 forbids one).
#[derive(Clone, Copy, PartialEq, Eq)]
enum OversizePalette {
    /// Fail with [`PngError::PaletteExceedsBitDepth`].
    Reject,
    /// Keep the first `2^bit_depth` entries, as libpng's `png_handle_PLTE`
    /// does.
    Truncate,
}

/// Decode a PNG file's bytes into an [`IndexedImage`].
///
/// A `PLTE` with more than `2^bit_depth` entries is malformed (PNG 1.2
/// §4.1.2) and is refused. Use [`decode_truncating_palette`] for the upstream
/// PNGs that ship one.
///
/// # Errors
///
/// Returns [`PngError`] when framing, the supported image shape, compressed
/// data, scanline filters, or an optional palette is invalid.
pub fn decode(data: &[u8]) -> Result<IndexedImage, PngError> {
    decode_with(data, OversizePalette::Reject)
}

/// Like [`decode`], but a `PLTE` longer than the `2^bit_depth` slots the image
/// can address is truncated to those first slots rather than refused, as
/// [`decode_palette`] does and libpng's `png_handle_PLTE` does. Upstream ships
/// 24 such 4-bit PNGs (for example `graphics/birch_speech/shadow.png`, 32
/// entries). The returned `palette` is the truncated one, so a caller that
/// counts `PLTE` entries must use [`decode`].
///
/// # Errors
///
/// Returns [`PngError`] for everything [`decode`] does except an oversize
/// `PLTE`.
pub fn decode_truncating_palette(data: &[u8]) -> Result<IndexedImage, PngError> {
    decode_with(data, OversizePalette::Truncate)
}

fn decode_with(data: &[u8], oversize: OversizePalette) -> Result<IndexedImage, PngError> {
    let rest = data
        .strip_prefix(&SIGNATURE)
        .ok_or(PngError::BadSignature)?;
    let chunks = read_chunks(rest)?;

    let ihdr = chunks
        .iter()
        .find(|chunk| chunk.kind == IHDR)
        .ok_or(PngError::Truncated)?;
    let header = Header::parse(ihdr.data)?;
    header.validate()?;

    let mut idat = Vec::new();
    for chunk in &chunks {
        if chunk.kind == IDAT {
            idat.extend_from_slice(chunk.data);
        }
    }
    if idat.is_empty() {
        return Err(PngError::Truncated);
    }

    let raw = inflate::inflate_zlib(&idat)?;
    let mut pixels = defilter_and_unpack(&raw, header.width, header.height, header.bit_depth)?;
    if header.color_type == GRAYSCALE_COLOR_TYPE {
        for pixel in &mut pixels {
            *pixel = GRAYSCALE_INDEX_MAX - *pixel;
        }
    }
    let palette = match chunks.iter().find(|chunk| chunk.kind == PLTE) {
        Some(chunk) => {
            let entries = header.parse_palette(chunk.data)?;
            match oversize {
                OversizePalette::Reject => header.reject_oversize(entries)?,
                OversizePalette::Truncate => header.truncate_to_addressable(entries),
            }
        }
        None => Vec::new(),
    };

    Ok(IndexedImage {
        width: header.width,
        height: header.height,
        bit_depth: header.bit_depth,
        pixels,
        palette,
    })
}

impl Header {
    /// Parses a `PLTE` chunk's data for this header. PNG 1.2 §4.1.2 forbids
    /// `PLTE` for greyscale images (colour types 0 and 4) and permits it as a
    /// suggested palette for truecolour (types 2 and 6); this decoder accepts
    /// it only for indexed images (type 3), the one use the extracted assets
    /// have. §11.2.3 fixes the length. The `2^bit_depth` limit (§4.1.2) is
    /// applied after parsing, by [`Self::reject_oversize`] or
    /// [`Self::truncate_to_addressable`].
    fn parse_palette(&self, data: &[u8]) -> Result<Vec<[u8; 3]>, PngError> {
        if self.color_type != INDEXED_COLOR_TYPE {
            return Err(PngError::PaletteForbiddenForColorType(self.color_type));
        }
        parse_plte(data)
    }
}

impl Header {
    /// The palette slots an image of this bit depth can address (PNG 1.2
    /// §4.1.2): the one cap [`Self::reject_oversize`] and
    /// [`Self::truncate_to_addressable`] share.
    fn addressable_palette_entries(&self) -> usize {
        1usize << self.bit_depth
    }

    fn reject_oversize(&self, entries: Vec<[u8; 3]>) -> Result<Vec<[u8; 3]>, PngError> {
        if entries.len() > self.addressable_palette_entries() {
            return Err(PngError::PaletteExceedsBitDepth {
                count: entries.len(),
                bit_depth: self.bit_depth,
            });
        }
        Ok(entries)
    }

    fn truncate_to_addressable(&self, mut entries: Vec<[u8; 3]>) -> Vec<[u8; 3]> {
        entries.truncate(self.addressable_palette_entries());
        entries
    }
}

fn parse_plte(data: &[u8]) -> Result<Vec<[u8; 3]>, PngError> {
    if data.is_empty() || !data.len().is_multiple_of(RGB_CHANNEL_COUNT) {
        return Err(PngError::MissingOrBadPalette);
    }
    let count = data.len() / RGB_CHANNEL_COUNT;
    if count > MAX_PALETTE_ENTRIES {
        return Err(PngError::TooManyPaletteEntries(count));
    }
    Ok(data
        .chunks_exact(RGB_CHANNEL_COUNT)
        .map(|channels| [channels[0], channels[1], channels[2]])
        .collect())
}

const FILTER_PREFIX_SIZE: usize = 1;
const INDEXED_FILTER_PIXEL_STRIDE: usize = 1;
const FILTER_NONE: u8 = 0;
const FILTER_SUB: u8 = 1;
const FILTER_UP: u8 = 2;
const FILTER_AVERAGE: u8 = 3;
const FILTER_PAETH: u8 = 4;
const NIBBLES_PER_BYTE: usize = 2;
const HIGH_NIBBLE_SHIFT: u32 = 4;
const NIBBLE_MASK: u8 = 0x0F;
const TWO_BIT_INDICES_PER_BYTE: usize = 4;
const TWO_BIT_INDEX_MASK: u8 = 0b11;

fn defilter_and_unpack(
    raw: &[u8],
    width: u32,
    height: u32,
    bit_depth: u8,
) -> Result<Vec<u8>, PngError> {
    let width = width as usize;
    let height = height as usize;
    let (packed_row_bytes, scanline_size, expected_len) =
        scanline_layout(width, height, bit_depth)?;

    if raw.len() < expected_len {
        return Err(PngError::PixelDataTooShort {
            expected: expected_len,
            actual: raw.len(),
        });
    }
    if raw.len() > expected_len {
        return Err(PngError::PixelDataTooLong {
            expected: expected_len,
            actual: raw.len(),
        });
    }

    let mut previous_row = vec![0u8; packed_row_bytes];
    let mut pixels = Vec::with_capacity(width * height);

    for row in 0..height {
        let row_start = row * scanline_size;
        let filter_type = raw[row_start];
        let filtered_row = &raw[row_start + FILTER_PREFIX_SIZE..row_start + scanline_size];

        let mut current_row = vec![0u8; packed_row_bytes];
        for column in 0..packed_row_bytes {
            let filtered_byte = i32::from(filtered_row[column]);
            // PNG filters sub-byte indexed pixels by packed byte, so every
            // supported depth uses the same one-byte left-neighbor stride.
            let left = if column >= INDEXED_FILTER_PIXEL_STRIDE {
                i32::from(current_row[column - INDEXED_FILTER_PIXEL_STRIDE])
            } else {
                0
            };
            let above = i32::from(previous_row[column]);
            let upper_left = if column >= INDEXED_FILTER_PIXEL_STRIDE {
                i32::from(previous_row[column - INDEXED_FILTER_PIXEL_STRIDE])
            } else {
                0
            };
            let reconstructed = match filter_type {
                FILTER_NONE => filtered_byte,
                FILTER_SUB => filtered_byte + left,
                FILTER_UP => filtered_byte + above,
                FILTER_AVERAGE => filtered_byte + i32::midpoint(left, above),
                FILTER_PAETH => filtered_byte + paeth_predictor(left, above, upper_left),
                other => return Err(PngError::BadFilterType(other)),
            };
            let byte = u8::try_from(reconstructed & i32::from(u8::MAX))
                .expect("reconstructed byte is masked to eight bits");
            current_row[column] = byte;
        }

        unpack_row(&current_row, width, bit_depth, &mut pixels);
        previous_row = current_row;
    }

    Ok(pixels)
}

fn paeth_predictor(left: i32, above: i32, upper_left: i32) -> i32 {
    let estimate = left + above - upper_left;
    let left_distance = (estimate - left).abs();
    let above_distance = (estimate - above).abs();
    let upper_left_distance = (estimate - upper_left).abs();
    if left_distance <= above_distance && left_distance <= upper_left_distance {
        left
    } else if above_distance <= upper_left_distance {
        above
    } else {
        upper_left
    }
}

fn unpack_row(packed: &[u8], width: usize, bit_depth: u8, out: &mut Vec<u8>) {
    match bit_depth {
        EIGHT_BIT_DEPTH => out.extend_from_slice(&packed[..width]),
        FOUR_BIT_DEPTH => {
            for column in 0..width {
                let byte = packed[column / NIBBLES_PER_BYTE];
                let index = if column.is_multiple_of(NIBBLES_PER_BYTE) {
                    byte >> HIGH_NIBBLE_SHIFT
                } else {
                    byte & NIBBLE_MASK
                };
                out.push(index);
            }
        }
        TWO_BIT_DEPTH => {
            for column in 0..width {
                let byte = packed[column / TWO_BIT_INDICES_PER_BYTE];
                let index_in_byte = column % TWO_BIT_INDICES_PER_BYTE;
                let shift = u8::BITS
                    - u32::from(TWO_BIT_DEPTH)
                        * u32::try_from(index_in_byte + 1).expect("index fits in u32");
                let index = (byte >> shift) & TWO_BIT_INDEX_MASK;
                out.push(index);
            }
        }
        _ => unreachable!("bit depth already validated to be 2, 4, or 8"),
    }
}

/// Reads a PNG's embedded palette in index order.
///
/// A `PLTE` longer than the `2^bit_depth` slots the image can address (PNG 1.2
/// §4.1.2 forbids it) is truncated to those first slots rather than rejected,
/// as libpng's `png_handle_PLTE` does when it clamps `num` to the bit depth's
/// palette size. Upstream ships 24 such 4-bit PNGs (for example
/// `graphics/birch_speech/shadow.png`, 32 entries).
///
/// # Errors
///
/// Returns [`PngError`] when framing, a parsed chunk's CRC, the `IHDR`, or the
/// `PLTE` shape is invalid, or when the image is not colour type 3 (indexed):
/// pinned `ReadPngPalette` (`tools/gbagfx/convert_png.c`) reads `PLTE` only
/// from an indexed image, so a suggested palette in a truecolour or grayscale
/// PNG is not a game palette.
pub fn decode_palette(data: &[u8]) -> Result<Vec<Rgb888>, PngError> {
    let rest = data
        .strip_prefix(&SIGNATURE)
        .ok_or(PngError::BadSignature)?;
    let chunks = read_chunks(rest)?;

    let ihdr = chunks
        .iter()
        .find(|chunk| chunk.kind == IHDR)
        .ok_or(PngError::Truncated)?;
    let header = Header::parse(ihdr.data)?;
    header.validate_palette_source()?;

    let plte = chunks
        .iter()
        .find(|chunk| chunk.kind == PLTE)
        .ok_or(PngError::MissingOrBadPalette)?;

    let entries = header.truncate_to_addressable(header.parse_palette(plte.data)?);

    Ok(entries
        .into_iter()
        .map(|[r, g, b]| Rgb888 { r, g, b })
        .collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{decode, decode_palette, decode_truncating_palette, paeth_predictor, PngError};
    use crate::extract::jasc_pal::Rgb888;

    const ADLER_MODULUS: u32 = 65_521;
    const ZLIB_STORED_HEADER: [u8; 2] = [0x78, 0x01];
    const FINAL_STORED_BLOCK_HEADER: u8 = 0b0000_0001;

    fn adler32(data: &[u8]) -> u32 {
        let mut a: u32 = 1;
        let mut b: u32 = 0;
        for &byte in data {
            a = (a + u32::from(byte)) % ADLER_MODULUS;
            b = (b + a) % ADLER_MODULUS;
        }
        (b << 16) | a
    }

    #[test]
    fn crc32_matches_standard_check_value() {
        const ISO_3309_CHECK_VALUE: u32 = 0xCBF4_3926;

        assert_eq!(super::crc32(b"123456789"), ISO_3309_CHECK_VALUE);
    }

    fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&super::crc32(&out[super::CHUNK_LENGTH_SIZE..]).to_be_bytes());
        out
    }

    fn ihdr(bit_depth: u8, color_type: u8, width: u32, height: u32) -> Vec<u8> {
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(bit_depth);
        ihdr.push(color_type);
        ihdr.push(super::DEFLATE_COMPRESSION_METHOD);
        ihdr.push(super::ADAPTIVE_FILTER_METHOD);
        ihdr.push(super::NO_INTERLACE);
        ihdr
    }

    fn stored_zlib(raw: &[u8]) -> Vec<u8> {
        let mut zlib_body = ZLIB_STORED_HEADER.to_vec();
        let len = u16::try_from(raw.len()).unwrap();
        zlib_body.push(FINAL_STORED_BLOCK_HEADER);
        zlib_body.extend_from_slice(&len.to_le_bytes());
        zlib_body.extend_from_slice(&(!len).to_le_bytes());
        zlib_body.extend_from_slice(raw);
        zlib_body.extend_from_slice(&adler32(raw).to_be_bytes());
        zlib_body
    }

    fn indexed_png(
        bit_depth: u8,
        width: u32,
        height: u32,
        raw: &[u8],
        palette: Option<&[u8]>,
    ) -> Vec<u8> {
        png_of_color_type(
            super::INDEXED_COLOR_TYPE,
            bit_depth,
            width,
            height,
            raw,
            palette,
        )
    }

    /// A 4-bit (or other depth) grayscale PNG: samples are the indices.
    pub(crate) fn grayscale_png_from_raw(
        bit_depth: u8,
        width: u32,
        height: u32,
        raw: &[u8],
    ) -> Vec<u8> {
        png_of_color_type(
            super::GRAYSCALE_COLOR_TYPE,
            bit_depth,
            width,
            height,
            raw,
            None,
        )
    }

    fn png_of_color_type(
        color_type: u8,
        bit_depth: u8,
        width: u32,
        height: u32,
        raw: &[u8],
        palette: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut png = Vec::new();
        png.extend_from_slice(&super::SIGNATURE);
        png.extend_from_slice(&chunk(
            super::IHDR,
            &ihdr(bit_depth, color_type, width, height),
        ));
        if let Some(palette) = palette {
            png.extend_from_slice(&chunk(super::PLTE, palette));
        }
        png.extend_from_slice(&chunk(super::IDAT, &stored_zlib(raw)));
        png.extend_from_slice(&chunk(super::IEND, &[]));
        png
    }

    fn indexed_png_from_raw(bit_depth: u8, width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
        indexed_png(bit_depth, width, height, raw, None)
    }

    pub(crate) fn indexed_png_from_raw_with_plte(
        bit_depth: u8,
        width: u32,
        height: u32,
        raw: &[u8],
        plte: &[u8],
    ) -> Vec<u8> {
        indexed_png(bit_depth, width, height, raw, Some(plte))
    }

    pub(crate) fn tiny_indexed_png(
        bit_depth: u8,
        width: u32,
        height: u32,
        packed_rows: &[u8],
    ) -> Vec<u8> {
        let packed_row_bytes = packed_rows.len() / usize::try_from(height).unwrap();
        let mut raw = Vec::new();
        for row in 0..height as usize {
            raw.push(super::FILTER_NONE);
            raw.extend_from_slice(
                &packed_rows[row * packed_row_bytes..(row + 1) * packed_row_bytes],
            );
        }
        indexed_png_from_raw(bit_depth, width, height, &raw)
    }

    fn filtered_indexed_png(
        bit_depth: u8,
        width: u32,
        height: u32,
        rows: &[(u8, &[u8])],
    ) -> Vec<u8> {
        let mut raw = Vec::new();
        for (filter_type, packed) in rows {
            raw.push(*filter_type);
            raw.extend_from_slice(packed);
        }
        indexed_png_from_raw(bit_depth, width, height, &raw)
    }

    #[test]
    fn decodes_8bit_indexed_2x2() {
        let png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 2, 2, &[1, 2, 3, 0]);
        let image = decode(&png).unwrap();
        assert_eq!(image.width, 2);
        assert_eq!(image.height, 2);
        assert_eq!(image.bit_depth, super::EIGHT_BIT_DEPTH);
        assert_eq!(image.pixels, vec![1, 2, 3, 0]);
    }

    #[test]
    fn decodes_4bit_indexed_row() {
        let png = tiny_indexed_png(super::FOUR_BIT_DEPTH, 2, 1, &[0xAB]);
        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![0x0A, 0x0B]);
    }

    #[test]
    fn decodes_2bit_indexed_row() {
        let png = tiny_indexed_png(super::TWO_BIT_DEPTH, 4, 1, &[0b01_10_11_00]);
        let image = decode(&png).unwrap();
        assert_eq!(image.bit_depth, super::TWO_BIT_DEPTH);
        assert_eq!(image.pixels, vec![1, 2, 3, 0]);
    }

    #[test]
    fn decodes_2bit_indexed_two_rows() {
        let packed_rows = [0b00_01_10_11, 0b11_10_01_00, 0xFF, 0x00];
        let png = tiny_indexed_png(super::TWO_BIT_DEPTH, 8, 2, &packed_rows);
        let image = decode(&png).unwrap();
        assert_eq!(
            image.pixels,
            vec![0, 1, 2, 3, 3, 2, 1, 0, 3, 3, 3, 3, 0, 0, 0, 0]
        );
    }

    #[test]
    fn rejects_zero_width_or_height_ihdr() {
        let zero_width = indexed_png_from_raw(super::EIGHT_BIT_DEPTH, 0, 1, &[super::FILTER_NONE]);
        let zero_height = indexed_png_from_raw(super::EIGHT_BIT_DEPTH, 1, 0, &[]);

        for png in [zero_width, zero_height] {
            assert_eq!(
                decode(&png),
                Err(PngError::Unsupported("width or height is zero"))
            );
        }
    }

    #[test]
    fn rejects_extreme_ihdr_dimensions_before_inflating_or_allocating() {
        // 16384x8192 at 8 bits per pixel implies about 128 MiB of pixel
        // data: over MAX_PIXEL_DATA_BYTES on every host, including a
        // 32-bit one, without overflowing that host's usize, so the cap
        // rejection below is what fires everywhere. `Header::validate`
        // must reject it before `decode` inflates `IDAT` or allocates
        // pixel storage sized from `width`/`height`.
        let png = indexed_png_from_raw(
            super::EIGHT_BIT_DEPTH,
            16384,
            8192,
            &[super::FILTER_NONE, 0],
        );

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::Unsupported(
                "IHDR dimensions imply more pixel data than this decoder accepts"
            )
        );
    }

    #[test]
    fn scanline_layout_rejects_arithmetic_that_would_overflow_usize() {
        // `u32` IHDR fields can never reach this branch on a 64-bit host
        // (the largest possible scanline size, `u32::MAX` square at 8 bits
        // per pixel, still fits under `usize::MAX`), so this exercises the
        // checked-arithmetic guard directly with inputs a 32-bit host's
        // `usize` cannot represent the product of, standing in for what a
        // real `u32` IHDR reaches there.
        let err = super::scanline_layout(usize::MAX, 2, super::EIGHT_BIT_DEPTH).unwrap_err();
        assert_eq!(
            err,
            PngError::Unsupported("IHDR dimensions overflow scanline size arithmetic")
        );
    }

    #[test]
    fn rejects_bit_depth_1() {
        let mut png = Vec::new();
        png.extend_from_slice(&super::SIGNATURE);
        png.extend_from_slice(&chunk(
            super::IHDR,
            &ihdr(1, super::INDEXED_COLOR_TYPE, 1, 1),
        ));
        png.extend_from_slice(&chunk(super::IEND, &[]));
        let err = decode(&png).unwrap_err();
        assert_eq!(err, PngError::Unsupported("bit depth is not 2, 4, or 8"));
    }

    #[test]
    fn rejects_bad_signature() {
        let err = decode(&[0u8; 16]).unwrap_err();
        assert_eq!(err, PngError::BadSignature);
    }

    #[test]
    fn rejects_missing_iend() {
        let mut png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]);
        let iend_size = chunk(super::IEND, &[]).len();
        png.truncate(png.len() - iend_size);

        let err = decode(&png).unwrap_err();
        assert_eq!(err, PngError::Truncated);
    }

    #[test]
    fn rejects_bytes_appended_after_iend() {
        let mut png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]);
        png.push(0xFF);

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::TrailingData,
            "a byte after IEND makes the file malformed, not a decodable image with trailing data to discard"
        );
    }

    #[test]
    fn rejects_a_syntactically_valid_chunk_appended_after_iend() {
        let mut png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]);
        png.extend_from_slice(&chunk(*b"abCD", &[]));

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::TrailingData,
            "an extra, otherwise well-formed chunk after IEND is still trailing data"
        );
    }

    type MalformedCase<'a> = (&'a str, [u8; 4], Vec<&'a Vec<u8>>);

    #[test]
    fn rejects_malformed_critical_chunk_structure() {
        let ihdr_chunk = chunk(
            super::IHDR,
            &ihdr(super::EIGHT_BIT_DEPTH, super::INDEXED_COLOR_TYPE, 1, 1),
        );
        let zlib = stored_zlib(&[super::FILTER_NONE, 0]);
        let idat_chunk = chunk(super::IDAT, &zlib);
        let plte_chunk = chunk(super::PLTE, &[0, 0, 0]);
        let iend_chunk = chunk(super::IEND, &[]);
        let (first_half, second_half) = zlib.split_at(3);
        let cases: Vec<MalformedCase<'_>> = vec![
            (
                "duplicate IHDR",
                super::IHDR,
                vec![&ihdr_chunk, &ihdr_chunk, &idat_chunk, &iend_chunk],
            ),
            (
                "IHDR after IDAT",
                super::IHDR,
                vec![&ihdr_chunk, &idat_chunk, &ihdr_chunk, &iend_chunk],
            ),
            (
                "PLTE after IDAT",
                super::PLTE,
                vec![&ihdr_chunk, &idat_chunk, &plte_chunk, &iend_chunk],
            ),
            (
                "duplicate PLTE",
                super::PLTE,
                vec![
                    &ihdr_chunk,
                    &plte_chunk,
                    &plte_chunk,
                    &idat_chunk,
                    &iend_chunk,
                ],
            ),
        ];
        for (name, kind, parts) in cases {
            let mut png = super::SIGNATURE.to_vec();
            for part in parts {
                png.extend_from_slice(part);
            }
            assert_eq!(
                decode(&png).unwrap_err(),
                PngError::MalformedChunkStructure(kind),
                "{name}"
            );
        }

        let split_idat = [
            chunk(super::IDAT, first_half),
            chunk(*b"tEXt", b"k\0v"),
            chunk(super::IDAT, second_half),
        ]
        .concat();
        let mut png = super::SIGNATURE.to_vec();
        for part in [&ihdr_chunk, &split_idat[..], &iend_chunk] {
            png.extend_from_slice(part);
        }
        assert_eq!(
            decode(&png).unwrap_err(),
            PngError::MalformedChunkStructure(super::IDAT),
            "IDAT split by an ancillary chunk"
        );

        let mut png = super::SIGNATURE.to_vec();
        png.extend_from_slice(&ihdr_chunk);
        png.extend_from_slice(&idat_chunk);
        png.extend_from_slice(&chunk(super::IEND, &[0]));
        assert_eq!(
            decode(&png).unwrap_err(),
            PngError::MalformedChunkStructure(super::IEND),
            "nonempty IEND"
        );
    }

    #[test]
    fn rejects_an_unknown_critical_chunk() {
        const UNKNOWN_CRITICAL: [u8; 4] = *b"AaAA";
        let mut png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]);
        let iend_size = chunk(super::IEND, &[]).len();
        let insert_at = png.len() - iend_size;
        png.splice(insert_at..insert_at, chunk(UNKNOWN_CRITICAL, &[]));

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::UnknownCriticalChunk(UNKNOWN_CRITICAL),
            "a chunk with an uppercase first byte is critical and must be understood, not ignored"
        );
    }

    #[test]
    fn decode_palette_rejects_an_unknown_critical_chunk() {
        const UNKNOWN_CRITICAL: [u8; 4] = *b"AaAA";
        let mut png = indexed_png_with_palette(&[(1, 2, 3)]);
        let iend_size = chunk(super::IEND, &[]).len();
        let insert_at = png.len() - iend_size;
        png.splice(insert_at..insert_at, chunk(UNKNOWN_CRITICAL, &[]));

        let err = decode_palette(&png).unwrap_err();
        assert_eq!(err, PngError::UnknownCriticalChunk(UNKNOWN_CRITICAL));
    }

    /// `png` with a CRC-valid empty chunk of `kind` inserted before `IEND`.
    fn with_chunk_before_iend(mut png: Vec<u8>, kind: [u8; 4]) -> Vec<u8> {
        let iend_size = chunk(super::IEND, &[]).len();
        let insert_at = png.len() - iend_size;
        png.splice(insert_at..insert_at, chunk(kind, &[]));
        png
    }

    /// Chunk names libpng's `check_chunk_name` refuses
    /// (`pngrutil.c:153-176`, called from `png_read_chunk_header`): one byte
    /// outside A-Z/a-z in each position, including the issue's `t1Xt`.
    const INVALID_CHUNK_TYPES: [[u8; 4]; 5] = [
        *b"t1Xt",
        *b"1abC",
        *b"abC\0",
        *b"ab C",
        [b'a', b'b', b'C', 0xc9],
    ];

    #[test]
    fn decode_rejects_a_chunk_type_with_a_non_letter_byte() {
        for kind in INVALID_CHUNK_TYPES {
            let png =
                with_chunk_before_iend(tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]), kind);
            assert_eq!(decode(&png).unwrap_err(), PngError::InvalidChunkType(kind));
        }
    }

    #[test]
    fn decode_truncating_palette_rejects_a_chunk_type_with_a_non_letter_byte() {
        for kind in INVALID_CHUNK_TYPES {
            let png =
                with_chunk_before_iend(tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]), kind);
            assert_eq!(
                decode_truncating_palette(&png).unwrap_err(),
                PngError::InvalidChunkType(kind)
            );
        }
    }

    #[test]
    fn decode_palette_rejects_a_chunk_type_with_a_non_letter_byte() {
        for kind in INVALID_CHUNK_TYPES {
            let png = with_chunk_before_iend(indexed_png_with_palette(&[(1, 2, 3)]), kind);
            assert_eq!(
                decode_palette(&png).unwrap_err(),
                PngError::InvalidChunkType(kind)
            );
        }
    }

    #[test]
    fn rejects_a_malformed_chunk_type_between_ihdr_and_plte() {
        const INVALID_TYPE: [u8; 4] = *b"t1Xt";
        let png = indexed_png_with_palette(&[(1, 2, 3)]);
        let plte_at = png
            .windows(4)
            .position(|window| window == super::PLTE)
            .unwrap()
            - super::CHUNK_LENGTH_SIZE;
        let mut spliced = png.clone();
        spliced.splice(plte_at..plte_at, chunk(INVALID_TYPE, &[]));

        let expected = PngError::InvalidChunkType(INVALID_TYPE);
        assert_eq!(decode_palette(&spliced).unwrap_err(), expected);
        assert_eq!(decode(&spliced).unwrap_err(), expected);
    }

    #[test]
    fn a_malformed_chunk_type_is_refused_before_its_crc_is_checked() {
        // libpng validates the name in png_read_chunk_header, before it reads
        // the chunk data and CRC, so a bad name wins over a bad CRC.
        const INVALID_TYPE: [u8; 4] = *b"t1Xt";
        let mut png = with_chunk_before_iend(
            tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]),
            INVALID_TYPE,
        );
        let iend_size = chunk(super::IEND, &[]).len();
        let crc_at = png.len() - iend_size - super::CHUNK_CRC_SIZE;
        png[crc_at] ^= 0xff;

        assert_eq!(
            decode(&png).unwrap_err(),
            PngError::InvalidChunkType(INVALID_TYPE)
        );
    }

    #[test]
    fn accepts_unknown_ancillary_chunks_whose_types_are_all_letters() {
        for kind in [*b"abCD", *b"tEXt", *b"zZzZ", *b"aaaa"] {
            let png =
                with_chunk_before_iend(tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]), kind);
            assert_eq!(decode(&png).unwrap().pixels, vec![0], "{kind:?}");
            assert_eq!(
                decode_truncating_palette(&png).unwrap().pixels,
                vec![0],
                "{kind:?}"
            );
        }
        let png = with_chunk_before_iend(indexed_png_with_palette(&[(1, 2, 3)]), *b"abCD");
        assert_eq!(decode_palette(&png).unwrap().len(), 1);
    }

    #[test]
    fn ignores_an_unknown_ancillary_chunk() {
        const UNKNOWN_ANCILLARY: [u8; 4] = *b"abCD";
        let mut png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 1, 1, &[0]);
        let iend_size = chunk(super::IEND, &[]).len();
        let insert_at = png.len() - iend_size;
        png.splice(insert_at..insert_at, chunk(UNKNOWN_ANCILLARY, &[]));

        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![0]);
    }

    #[test]
    fn rejects_pixel_data_shorter_than_ihdr_dimensions_imply() {
        let raw = [super::FILTER_NONE];
        let png = indexed_png_from_raw(super::EIGHT_BIT_DEPTH, 1, 1, &raw);

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::PixelDataTooShort {
                expected: 2,
                actual: 1,
            }
        );
    }

    #[test]
    fn rejects_one_surplus_inflated_scanline_byte() {
        let raw = [super::FILTER_NONE, 7, 9];
        let png = indexed_png_from_raw(super::EIGHT_BIT_DEPTH, 1, 1, &raw);

        let err = decode(&png).unwrap_err();
        assert_eq!(
            err,
            PngError::PixelDataTooLong {
                expected: 2,
                actual: 3,
            },
            "a 1x1 PNG whose IDAT inflates to one extra byte is malformed, not a one-pixel image"
        );
    }

    #[test]
    fn four_bit_grayscale_samples_decode_as_inverted_indices_without_a_palette() {
        // Two rows of one filter byte and two packed samples (0x1F, 0xA0).
        let raw = [0, 0x1F, 0xA0, 0, 0x03, 0x70];
        let image = decode(&super::tests::grayscale_png_from_raw(4, 4, 2, &raw)).unwrap();
        assert_eq!((image.width, image.height, image.bit_depth), (4, 2, 4));
        assert_eq!(image.pixels, [14, 0, 5, 15, 15, 12, 8, 15]);
        assert!(image.palette.is_empty());
    }

    #[test]
    fn rejects_grayscale_other_than_four_bit() {
        let png = super::tests::grayscale_png_from_raw(8, 1, 1, &[0, 0]);
        assert_eq!(
            decode(&png).unwrap_err(),
            PngError::Unsupported("grayscale image is not 4-bit")
        );
    }

    #[test]
    fn rejects_truecolor() {
        const TRUECOLOR_TYPE: u8 = 2;

        let mut png = Vec::new();
        png.extend_from_slice(&super::SIGNATURE);
        png.extend_from_slice(&chunk(
            super::IHDR,
            &ihdr(super::EIGHT_BIT_DEPTH, TRUECOLOR_TYPE, 1, 1),
        ));
        png.extend_from_slice(&chunk(super::IEND, &[]));
        let err = decode(&png).unwrap_err();
        assert_eq!(err, PngError::Unsupported("colour type is not 3 (indexed)"));
    }

    #[test]
    fn sub_filter_reconstructs_from_left_bytes() {
        let rows = [(super::FILTER_SUB, &[10, 5, 3, 250][..])];
        let png = filtered_indexed_png(super::EIGHT_BIT_DEPTH, 4, 1, &rows);
        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![10, 15, 18, 12]);
    }

    #[test]
    fn up_filter_reconstructs_from_previous_row() {
        let rows = [
            (super::FILTER_NONE, &[1, 2, 3, 4][..]),
            (super::FILTER_UP, &[10, 20, 30, 40][..]),
        ];
        let png = filtered_indexed_png(super::EIGHT_BIT_DEPTH, 4, 2, &rows);
        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![1, 2, 3, 4, 11, 22, 33, 44]);
    }

    #[test]
    fn average_filter_reconstructs_from_left_and_previous_row() {
        let rows = [
            (super::FILTER_NONE, &[4, 8, 10, 20][..]),
            (super::FILTER_AVERAGE, &[2, 3, 4, 5][..]),
        ];
        let png = filtered_indexed_png(super::EIGHT_BIT_DEPTH, 4, 2, &rows);
        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![4, 8, 10, 20, 4, 9, 13, 21]);
    }

    #[test]
    fn paeth_filter_reconstructs_from_nearest_neighbor() {
        let rows = [
            (super::FILTER_NONE, &[8, 3, 10, 200][..]),
            (super::FILTER_PAETH, &[5, 0, 250, 1][..]),
        ];
        let png = filtered_indexed_png(super::EIGHT_BIT_DEPTH, 4, 2, &rows);
        let image = decode(&png).unwrap();
        assert_eq!(image.pixels, vec![8, 3, 10, 200, 13, 8, 4, 201]);
    }

    #[test]
    fn paeth_predictor_selects_each_neighbor() {
        assert_eq!(paeth_predictor(5, 20, 18), 5, "left wins");
        assert_eq!(paeth_predictor(20, 5, 18), 5, "above wins");
        assert_eq!(paeth_predictor(13, 3, 8), 8, "upper-left wins");
    }

    fn indexed_png_with_palette(colors: &[(u8, u8, u8)]) -> Vec<u8> {
        let mut plte = Vec::new();
        for &(r, g, b) in colors {
            plte.extend_from_slice(&[r, g, b]);
        }
        indexed_png_from_raw_with_plte(super::FOUR_BIT_DEPTH, 1, 1, &[super::FILTER_NONE, 0], &plte)
    }

    #[test]
    fn decode_reads_an_embedded_plte_chunk() {
        const RGB_PALETTE: [u8; 9] = [u8::MAX, 0, 0, 0, u8::MAX, 0, 0, 0, u8::MAX];

        let raw = [super::FILTER_NONE, 1, 2];
        let png = indexed_png_from_raw_with_plte(super::EIGHT_BIT_DEPTH, 2, 1, &raw, &RGB_PALETTE);
        let image = decode(&png).unwrap();
        assert_eq!(
            image.palette,
            vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]],
            "PLTE triples decode in index order"
        );
    }

    #[test]
    fn decode_palette_reads_plte_entries_in_order() {
        let png = indexed_png_with_palette(&[(115, 205, 164), (255, 255, 255), (0, 0, 0)]);
        let colors = decode_palette(&png).unwrap();
        assert_eq!(
            colors,
            vec![
                Rgb888 {
                    r: 115,
                    g: 205,
                    b: 164
                },
                Rgb888 {
                    r: 255,
                    g: 255,
                    b: 255
                },
                Rgb888 { r: 0, g: 0, b: 0 },
            ]
        );
    }

    #[test]
    fn decode_without_a_plte_chunk_leaves_the_palette_empty() {
        let png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 2, 2, &[1, 2, 3, 0]);
        let image = decode(&png).unwrap();
        assert!(image.palette.is_empty());
    }

    #[test]
    fn parse_plte_rejects_a_trailing_partial_entry() {
        let plte = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        assert_eq!(
            super::parse_plte(&plte).unwrap_err(),
            PngError::MissingOrBadPalette
        );
        assert_eq!(
            super::parse_plte(&[]).unwrap_err(),
            PngError::MissingOrBadPalette
        );
        assert_eq!(
            super::parse_plte(&[1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap(),
            vec![[1, 2, 3], [4, 5, 6], [7, 8, 9]]
        );
    }

    #[test]
    fn parse_plte_accepts_exactly_256_entries_but_rejects_257() {
        let at_cap = vec![0u8; super::MAX_PALETTE_ENTRIES * super::RGB_CHANNEL_COUNT];
        assert_eq!(
            super::parse_plte(&at_cap).unwrap().len(),
            super::MAX_PALETTE_ENTRIES
        );

        let over_cap_entries = super::MAX_PALETTE_ENTRIES + 1;
        let over_cap = vec![0u8; over_cap_entries * super::RGB_CHANNEL_COUNT];
        assert_eq!(
            super::parse_plte(&over_cap).unwrap_err(),
            PngError::TooManyPaletteEntries(over_cap_entries)
        );
    }

    #[test]
    fn decode_palette_rejects_missing_plte() {
        let png = tiny_indexed_png(super::EIGHT_BIT_DEPTH, 2, 1, &[1, 2]);
        let err = decode_palette(&png).unwrap_err();
        assert_eq!(err, PngError::MissingOrBadPalette);
    }

    #[test]
    fn decode_palette_rejects_empty_plte() {
        let png = indexed_png_with_palette(&[]);
        let err = decode_palette(&png).unwrap_err();
        assert_eq!(err, PngError::MissingOrBadPalette);
    }

    #[test]
    fn decode_palette_rejects_corrupt_plte_crc() {
        let mut png = indexed_png_with_palette(&[(115, 205, 164)]);
        let plte_kind_offset = png
            .windows(super::PLTE.len())
            .position(|window| window == super::PLTE)
            .unwrap();
        let plte_data_offset = plte_kind_offset + super::PLTE.len();
        png[plte_data_offset] ^= u8::MAX;
        let err = decode_palette(&png).unwrap_err();
        assert_eq!(err, PngError::ChunkCrcMismatch(*b"PLTE"));
    }

    #[test]
    fn decode_palette_rejects_a_plte_length_not_a_multiple_of_three() {
        let png = indexed_png_from_raw_with_plte(
            super::FOUR_BIT_DEPTH,
            1,
            1,
            &[super::FILTER_NONE, 0],
            &[1, 2],
        );
        let err = decode_palette(&png).unwrap_err();
        assert_eq!(err, PngError::MissingOrBadPalette);
    }
    #[test]
    fn decode_palette_rejects_a_truecolor_png_with_a_suggested_plte() {
        const TRUECOLOR_TYPE: u8 = 2;

        let png = png_of_color_type(
            TRUECOLOR_TYPE,
            super::EIGHT_BIT_DEPTH,
            1,
            1,
            &[super::FILTER_NONE, 0, 0, 0],
            Some(&[1, 2, 3]),
        );
        assert_eq!(
            decode_palette(&png).unwrap_err(),
            PngError::Unsupported("colour type is not 3 (indexed)"),
            "pinned ReadPngPalette only reads PLTE from an indexed image"
        );
    }

    #[test]
    fn decode_palette_rejects_a_grayscale_png_with_a_suggested_plte() {
        let png = png_of_color_type(
            super::GRAYSCALE_COLOR_TYPE,
            super::FOUR_BIT_DEPTH,
            1,
            1,
            &[super::FILTER_NONE, 0],
            Some(&[1, 2, 3]),
        );
        assert_eq!(
            decode_palette(&png).unwrap_err(),
            PngError::Unsupported("colour type is not 3 (indexed)"),
            "a grayscale image decodes without a palette, so a PLTE is not its palette"
        );
    }

    #[test]
    fn decode_palette_rejects_an_empty_ihdr_body() {
        let mut png = Vec::new();
        png.extend_from_slice(&super::SIGNATURE);
        png.extend_from_slice(&chunk(super::IHDR, &[]));
        png.extend_from_slice(&chunk(super::PLTE, &[1, 2, 3]));
        png.extend_from_slice(&chunk(super::IEND, &[]));
        assert_eq!(decode_palette(&png).unwrap_err(), PngError::Truncated);
    }

    #[test]
    fn decode_palette_rejects_an_unsupported_ihdr_shape() {
        let png = indexed_png_from_raw_with_plte(
            super::EIGHT_BIT_DEPTH,
            0,
            1,
            &[super::FILTER_NONE],
            &[1, 2, 3],
        );
        assert_eq!(
            decode_palette(&png).unwrap_err(),
            PngError::Unsupported("width or height is zero")
        );
    }
    #[test]
    fn decode_palette_accepts_a_one_bit_indexed_png() {
        let png =
            indexed_png_from_raw_with_plte(1, 1, 1, &[super::FILTER_NONE, 0], &[1, 2, 3, 4, 5, 6]);
        assert_eq!(decode_palette(&png).unwrap().len(), 2);
    }

    #[test]
    fn decode_palette_rejects_an_indexed_bit_depth_the_png_spec_forbids() {
        let png = indexed_png_from_raw_with_plte(3, 1, 1, &[super::FILTER_NONE, 0], &[1, 2, 3]);
        assert_eq!(
            decode_palette(&png).unwrap_err(),
            PngError::Unsupported("indexed bit depth is not 1, 2, 4, or 8")
        );
    }

    #[test]
    fn decode_palette_checks_the_ihdr_interlace_method() {
        let with_interlace = |method: u8| {
            let mut header = ihdr(super::EIGHT_BIT_DEPTH, super::INDEXED_COLOR_TYPE, 1, 1);
            *header.last_mut().unwrap() = method;
            let mut png = Vec::new();
            png.extend_from_slice(&super::SIGNATURE);
            png.extend_from_slice(&chunk(super::IHDR, &header));
            png.extend_from_slice(&chunk(super::PLTE, &[1, 2, 3]));
            png.extend_from_slice(&chunk(super::IEND, &[]));
            png
        };
        assert_eq!(decode_palette(&with_interlace(0)).unwrap().len(), 1);
        assert_eq!(
            decode_palette(&with_interlace(1)).unwrap().len(),
            1,
            "Adam7 interlacing leaves the PLTE valid; decode_palette reads no pixels"
        );
        assert_eq!(
            decode_palette(&with_interlace(2)).unwrap_err(),
            PngError::Unsupported("interlace method is not 0 or 1")
        );
    }

    #[test]
    fn decode_palette_truncates_a_plte_longer_than_the_bit_depth_indexes() {
        let plte_of =
            |count: u8| -> Vec<u8> { (0..count).flat_map(|i| [i, i + 1, i + 2]).collect() };
        let palette_of = |bit_depth: u8, count: u8| {
            let raw = [super::FILTER_NONE, 0];
            decode_palette(&indexed_png_from_raw_with_plte(
                bit_depth,
                1,
                1,
                &raw,
                &plte_of(count),
            ))
            .unwrap()
        };
        let expected = |count: u8| -> Vec<Rgb888> {
            (0..count)
                .map(|i| Rgb888 {
                    r: i,
                    g: i + 1,
                    b: i + 2,
                })
                .collect()
        };

        assert_eq!(palette_of(4, 32), expected(16));
        assert_eq!(palette_of(2, 5), expected(4));
        assert_eq!(palette_of(1, 3), expected(2));
        assert_eq!(palette_of(4, 16), expected(16));
        assert_eq!(palette_of(4, 15), expected(15));
        assert_eq!(palette_of(2, 4), expected(4));
        assert_eq!(palette_of(8, 200), expected(200));
    }

    #[test]
    fn decode_rejects_plte_on_a_grayscale_image() {
        // PNG 1.2 §4.1.2: PLTE must not appear for colour types 0 and 4.
        let raw = [super::FILTER_NONE, 0];
        let png = png_of_color_type(
            super::GRAYSCALE_COLOR_TYPE,
            super::FOUR_BIT_DEPTH,
            1,
            1,
            &raw,
            Some(&[0, 0, 0]),
        );
        assert_eq!(
            decode(&png).unwrap_err(),
            PngError::PaletteForbiddenForColorType(super::GRAYSCALE_COLOR_TYPE)
        );
        assert!(
            decode(&grayscale_png_from_raw(super::FOUR_BIT_DEPTH, 1, 1, &raw)).is_ok(),
            "a grayscale image without PLTE still decodes"
        );
    }

    fn plte_of(count: usize) -> Vec<u8> {
        (0..count).flat_map(plte_entry).collect()
    }

    fn plte_entry(i: usize) -> [u8; 3] {
        let i = u8::try_from(i % 256).unwrap();
        [i, i.wrapping_add(1), i.wrapping_add(2)]
    }

    fn one_pixel_png(bit_depth: u8, plte_entries: usize) -> Vec<u8> {
        let raw = [super::FILTER_NONE, 0];
        indexed_png_from_raw_with_plte(bit_depth, 1, 1, &raw, &plte_of(plte_entries))
    }

    #[test]
    fn decode_refuses_a_plte_with_more_entries_than_the_bit_depth_indexes() {
        // PNG 1.2 §4.1.2: at most 2^bit_depth entries.
        for (bit_depth, count) in [(2, 5), (4, 17), (4, 32)] {
            assert_eq!(
                decode(&one_pixel_png(bit_depth, count)).unwrap_err(),
                PngError::PaletteExceedsBitDepth { count, bit_depth },
                "{count} entries at {bit_depth}-bit"
            );
        }
        assert_eq!(
            PngError::PaletteExceedsBitDepth {
                count: 5,
                bit_depth: 2
            }
            .to_string(),
            "PNG PLTE chunk declares 5 entries: a 2-bit indexed image can index at most 4"
        );
    }

    #[test]
    fn decode_accepts_a_plte_up_to_the_bit_depth_cap() {
        // The cap is 2^bit_depth, and a shorter palette is legal.
        for (bit_depth, count) in [(2, 4), (2, 3), (4, 16), (4, 15), (8, 200), (8, 256)] {
            assert_eq!(
                decode(&one_pixel_png(bit_depth, count)).unwrap().palette,
                plte_entries(count),
                "{count} entries at {bit_depth}-bit"
            );
        }
    }

    fn plte_entries(count: usize) -> Vec<[u8; 3]> {
        (0..count).map(plte_entry).collect()
    }

    #[test]
    fn decode_truncating_palette_keeps_the_first_addressable_plte_entries() {
        // Upstream's `birch_speech/shadow.png` is 4-bit with 32 entries and
        // libpng truncates it rather than rejecting it.
        for (bit_depth, count, kept) in [
            (4, 32, 16),
            (4, 17, 16),
            (2, 5, 4),
            (4, 16, 16),
            (4, 15, 15),
        ] {
            let image = decode_truncating_palette(&one_pixel_png(bit_depth, count)).unwrap();
            assert_eq!(
                image.palette,
                plte_entries(kept),
                "{count} entries at {bit_depth}-bit"
            );
            assert_eq!(image.pixels, [0]);
        }
    }

    #[test]
    fn decode_truncating_palette_still_enforces_every_other_check() {
        let grayscale = png_of_color_type(
            super::GRAYSCALE_COLOR_TYPE,
            super::FOUR_BIT_DEPTH,
            1,
            1,
            &[super::FILTER_NONE, 0],
            Some(&plte_of(32)),
        );
        assert_eq!(
            decode_truncating_palette(&grayscale).unwrap_err(),
            PngError::PaletteForbiddenForColorType(super::GRAYSCALE_COLOR_TYPE)
        );
        assert_eq!(
            decode_truncating_palette(&indexed_png_from_raw_with_plte(
                4,
                1,
                1,
                &[super::FILTER_NONE, 0],
                &plte_of(257)
            ))
            .unwrap_err(),
            PngError::TooManyPaletteEntries(257)
        );
    }

    #[test]
    fn decode_palette_rejects_a_nonzero_compression_or_filter_method() {
        // IHDR bytes 10 and 11 (compression, filter) of the 13-byte body.
        let with_method = |index: usize| {
            let mut header = ihdr(super::EIGHT_BIT_DEPTH, super::INDEXED_COLOR_TYPE, 1, 1);
            header[index] = 1;
            let mut png = Vec::new();
            png.extend_from_slice(&super::SIGNATURE);
            png.extend_from_slice(&chunk(super::IHDR, &header));
            png.extend_from_slice(&chunk(super::PLTE, &[1, 2, 3]));
            png.extend_from_slice(&chunk(super::IEND, &[]));
            png
        };
        assert_eq!(
            decode_palette(&with_method(10)).unwrap_err(),
            PngError::Unsupported("compression method is not 0")
        );
        assert_eq!(
            decode_palette(&with_method(11)).unwrap_err(),
            PngError::Unsupported("filter method is not 0")
        );
    }

    #[test]
    fn decode_palette_rejects_ihdr_dimensions_above_png_maximum() {
        let plte = [0u8; 16 * 3];
        for (width, height) in [(0x8000_0000u32, 1u32), (1, 0x8000_0000), (u32::MAX, 1)] {
            let png = indexed_png_from_raw_with_plte(
                super::FOUR_BIT_DEPTH,
                width,
                height,
                &[super::FILTER_NONE, 0],
                &plte,
            );
            assert_eq!(
                decode_palette(&png).unwrap_err(),
                PngError::Unsupported("width or height exceeds 2^31 - 1"),
                "IHDR {width}x{height} exceeds PNG's 2^31-1 limit"
            );
        }
    }
}
