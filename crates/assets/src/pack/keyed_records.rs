//! The length-prefixed keyed-record framing shared by the keyed token-table
//! schemas, and the little-endian byte reader several other schemas reuse.
//!
//! Framing is little-endian: a 4-byte magic, `schema_version: u16`,
//! `record_count: u16`, then per record `key_len: u16`, the key bytes,
//! `byte_len: u32`, and the body bytes. Nothing else follows the last record.
//!
//! This module checks framing only. Whether a key names an inventory entry,
//! whether a body is a well-formed token stream, and the canonical record order
//! stay with each schema, which maps [`CodecError`] into its own public error.

/// A framing failure; each schema converts it into its own error type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CodecError {
    /// The payload ends inside a header, record header, or record body.
    Truncated,
    /// The payload does not begin with the schema's magic.
    BadMagic,
    /// The schema version differs from the schema's own.
    UnsupportedVersion(u16),
    /// The record count differs from the schema's fixed inventory size.
    HeaderMismatch { found: u16 },
    /// Bytes follow the last record.
    TrailingBytes,
}

/// Implement `From<CodecError>` for a schema error that carries the same
/// `Truncated`, `BadMagic`, `UnsupportedVersion(u16)`, `HeaderMismatch { found }`
/// and `TrailingBytes` variants.
macro_rules! impl_from_codec_error {
    ($error:ty) => {
        impl From<$crate::pack::keyed_records::CodecError> for $error {
            fn from(error: $crate::pack::keyed_records::CodecError) -> Self {
                use $crate::pack::keyed_records::CodecError;
                match error {
                    CodecError::Truncated => Self::Truncated,
                    CodecError::BadMagic => Self::BadMagic,
                    CodecError::UnsupportedVersion(version) => Self::UnsupportedVersion(version),
                    CodecError::HeaderMismatch { found } => Self::HeaderMismatch { found },
                    CodecError::TrailingBytes => Self::TrailingBytes,
                }
            }
        }
    };
}
pub(super) use impl_from_codec_error;

/// One borrowed `(key, body)` record.
pub(super) type Record<'a> = (&'a [u8], &'a [u8]);

/// A bounds-checked little-endian cursor over a payload.
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// The next `len` bytes, or [`CodecError::Truncated`] when fewer remain.
    pub(super) fn take(&mut self, len: usize) -> Result<&'a [u8], CodecError> {
        let end = self.pos.checked_add(len).ok_or(CodecError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(CodecError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    pub(super) fn u16(&mut self) -> Result<u16, CodecError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub(super) fn u32(&mut self) -> Result<u32, CodecError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Whether every byte has been consumed.
    pub(super) const fn is_finished(&self) -> bool {
        self.pos == self.bytes.len()
    }
}

/// Split `bytes` into its `count` records, in stored order.
///
/// Checks, in this order: magic, version, record count, every record's framing,
/// then trailing bytes. Keys and bodies are returned unvalidated.
pub(super) fn decode_records(
    bytes: &[u8],
    magic: [u8; 4],
    version: u16,
    count: usize,
) -> Result<Vec<Record<'_>>, CodecError> {
    let mut reader = Reader::new(bytes);
    if reader.take(magic.len())? != magic {
        return Err(CodecError::BadMagic);
    }
    let found_version = reader.u16()?;
    if found_version != version {
        return Err(CodecError::UnsupportedVersion(found_version));
    }
    let found_count = reader.u16()?;
    if usize::from(found_count) != count {
        return Err(CodecError::HeaderMismatch { found: found_count });
    }
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let key_len = usize::from(reader.u16()?);
        let key = reader.take(key_len)?;
        let len = usize::try_from(reader.u32()?).map_err(|_| CodecError::Truncated)?;
        records.push((key, reader.take(len)?));
    }
    if !reader.is_finished() {
        return Err(CodecError::TrailingBytes);
    }
    Ok(records)
}

/// The canonical encoding of `records` under `magic` and `version`.
pub(super) fn encode_records<'k, 'b>(
    magic: [u8; 4],
    version: u16,
    records: impl ExactSizeIterator<Item = (&'k [u8], &'b [u8])>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&magic);
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(
        &u16::try_from(records.len())
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    for (key, body) in records {
        out.extend_from_slice(&u16::try_from(key.len()).unwrap_or(u16::MAX).to_le_bytes());
        out.extend_from_slice(key);
        out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
        out.extend_from_slice(body);
    }
    out
}

/// The position of the first record whose key differs from the canonical key
/// at the same position, if any.
pub(super) fn first_out_of_order<'k>(
    records: &[Record<'_>],
    canonical_keys: impl IntoIterator<Item = &'k [u8]>,
) -> Option<usize> {
    records
        .iter()
        .zip(canonical_keys)
        .position(|((key, _), canonical)| *key != canonical)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGIC: [u8; 4] = *b"TEST";

    fn wire(count: u16, records: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        for (key, body) in records {
            out.extend_from_slice(&u16::try_from(key.len()).unwrap().to_le_bytes());
            out.extend_from_slice(key);
            out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
            out.extend_from_slice(body);
        }
        out
    }

    #[test]
    fn reader_reads_little_endian_and_tracks_the_end() {
        let mut reader = Reader::new(&[0x34, 0x12, 0x78, 0x56, 0x34, 0x12, 0xAA]);
        assert_eq!(reader.u16(), Ok(0x1234));
        assert_eq!(reader.u32(), Ok(0x1234_5678));
        assert!(!reader.is_finished());
        assert_eq!(reader.take(1), Ok(&[0xAA][..]));
        assert!(reader.is_finished());
        assert_eq!(reader.take(1), Err(CodecError::Truncated));
        assert_eq!(reader.take(usize::MAX), Err(CodecError::Truncated));
    }

    #[test]
    fn decode_round_trips_the_encoder() {
        let records: [(&[u8], &[u8]); 2] = [(b"a", &[1, 0xFF]), (b"bc", &[0xFF])];
        let bytes = encode_records(MAGIC, 1, records.into_iter());
        assert_eq!(bytes, wire(2, &records));
        assert_eq!(
            decode_records(&bytes, MAGIC, 1, 2).as_deref(),
            Ok(&records[..])
        );
    }

    #[test]
    fn every_proper_prefix_is_refused() {
        let bytes = wire(1, &[(b"key", &[1, 2, 3])]);
        for end in 0..bytes.len() {
            let err = decode_records(&bytes[..end], MAGIC, 1, 1).unwrap_err();
            // A prefix cut inside the magic is truncated, never a bad magic.
            assert_eq!(err, CodecError::Truncated, "prefix of {end} bytes");
        }
    }

    #[test]
    fn header_checks_run_in_order() {
        assert_eq!(
            decode_records(b"NOPE", MAGIC, 1, 0),
            Err(CodecError::BadMagic)
        );
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&2u16.to_le_bytes());
        assert_eq!(
            decode_records(&bytes, MAGIC, 1, 0),
            Err(CodecError::UnsupportedVersion(2))
        );
        // A wrong count is reported before any record is read.
        assert_eq!(
            decode_records(&wire(3, &[]), MAGIC, 1, 2),
            Err(CodecError::HeaderMismatch { found: 3 })
        );
        let mut trailing = wire(0, &[]);
        trailing.push(0);
        assert_eq!(
            decode_records(&trailing, MAGIC, 1, 0),
            Err(CodecError::TrailingBytes)
        );
    }

    #[test]
    fn first_out_of_order_names_the_first_mismatch() {
        let records: [Record<'_>; 3] = [(b"a", &[]), (b"c", &[]), (b"b", &[])];
        let canonical: [&[u8]; 3] = [b"a", b"b", b"c"];
        assert_eq!(first_out_of_order(&records, canonical), Some(1));
        assert_eq!(first_out_of_order(&records[..1], canonical), None);
    }
}
