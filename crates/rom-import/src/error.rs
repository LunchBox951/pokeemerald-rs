//! The importer's error type.
//!
//! A concrete per-crate enum `(oop-boundaries)`, no `anyhow` in a library
//! crate. Every message is a single user-facing line: the importer runs from
//! a CLI a player invokes on their own ROM, so "what went wrong and what do I
//! do now" has to survive being printed on one terminal row.
//!
//! Messages never echo ROM content. The only ROM-derived bytes any variant
//! renders are the 12-byte ASCII header title and the 4-byte game code, both
//! cartridge identity rather than game data.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::one_line::{OneLinePath, OneLineText};
use crate::profile::EMERALD_US_REV0;
use crate::sha1::Digest;

/// Why a ROM's GBA cartridge header was rejected.
///
/// No variant carries bytes. A fault means the file is not a GBA cartridge
/// image at all, and naming the offending value adds nothing a user can act
/// on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderFault {
    /// The file is shorter than the 192-byte cartridge header.
    Truncated,
    /// The fixed `0x96` byte at `0xB2` is something else.
    FixedByte,
    /// The complement check over `0xA0..=0xBC` disagrees with the byte at
    /// `0xBD`.
    Checksum,
    /// The 12-byte title is not printable ASCII.
    NonAsciiTitle,
    /// The 4-byte game code is not printable ASCII.
    NonAsciiGameCode,
}

impl fmt::Display for HeaderFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Truncated => "the file is shorter than a cartridge header",
            Self::FixedByte => "the fixed header byte at 0xB2 is wrong",
            Self::Checksum => "the header checksum does not match",
            Self::NonAsciiTitle => "the header title is not ASCII",
            Self::NonAsciiGameCode => "the header game code is not ASCII",
        };
        f.write_str(text)
    }
}

/// Why a song track's byte-code could not be followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongFault {
    /// An operand byte sat at command position with no running status to
    /// repeat.
    NoRunningStatus,
    /// A named command this importer and the normalized song schema do
    /// not model (the jump table's unpatched `ply_fine` aliases decode
    /// as `Fine` instead, see `song.rs`).
    UnknownCommand(u8),
    /// An `XCMD` sub-command other than the pseudo-echo pair.
    UnknownExtendedCommand(u8),
    /// A `MEMACC` operation past the engine's table.
    UnknownMemAccOp(u8),
    /// `REPT`, which no compiled song carries and the pack cannot hold.
    Repeat,
    /// A control-flow pointer addresses bytes outside the ROM image.
    JumpOutsideRom,
    /// The track exceeds the decoder's execution-context or output-event limit.
    DecodeLimit,
}

impl fmt::Display for SongFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRunningStatus => f.write_str("an operand with no command to repeat"),
            Self::UnknownCommand(byte) => write!(f, "unknown command {byte:#04x}"),
            Self::UnknownExtendedCommand(sub) => {
                write!(f, "unknown extended command {sub:#04x}")
            }
            Self::UnknownMemAccOp(op) => write!(f, "unknown MEMACC operation {op}"),
            Self::Repeat => f.write_str("REPT is not supported"),
            Self::JumpOutsideRom => f.write_str("a jump outside the ROM image"),
            Self::DecodeLimit => f.write_str("track exceeds the decoder state or event limit"),
        }
    }
}

/// Why an LZ77 stream could not be decompressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lz77Fault {
    /// The first byte is not the BIOS type `0x10`.
    WrongType,
    /// A flag, back-reference, or literal byte was needed past the end of
    /// the input.
    UnexpectedEnd,
    /// A back-reference pointed further back than the output produced so
    /// far. Carries the displacement and the bytes produced.
    BackReferenceTooFar {
        /// The back-reference displacement, in bytes.
        displacement: usize,
        /// How many bytes had been produced when it was hit.
        produced: usize,
    },
    /// The stream decoded to a different length than the caller expected.
    SizeMismatch {
        /// The length the caller asked for.
        expected: usize,
        /// The length the stream produced.
        actual: usize,
    },
}

impl fmt::Display for Lz77Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongType => f.write_str("not an LZ77 type 0x10 stream"),
            Self::UnexpectedEnd => f.write_str("the stream ends mid-token"),
            Self::BackReferenceTooFar {
                displacement,
                produced,
            } => write!(
                f,
                "a back-reference reaches {displacement} bytes back with only {produced} produced"
            ),
            Self::SizeMismatch { expected, actual } => {
                write!(f, "decoded {actual} bytes, expected {expected}")
            }
        }
    }
}

/// What the destination held when cleanup looked, after a write failed
/// part-way through.
///
/// Off Windows this reports one moment's reading rather than the state of
/// the name now, since nothing is removed there. On Windows cleanup deletes
/// the confirmed file instead (`confirmed_partial_file`), so `Gone` can
/// mean an actual removal there.
///
/// It rides *beside* [`ImportError::WriteFailed`]'s `source` rather than
/// wrapped around it, so the I/O failure itself reaches the caller whole.
#[derive(Debug)]
pub enum PartialFile {
    /// Nothing this call created is at the path: either the write failed
    /// before the file existed, the name belongs to something else now, or
    /// -- on Windows -- cleanup deleted it. Either way there is nothing of
    /// the importer's to clear.
    Gone,
    /// A partial file this call created was at the path and nothing
    /// removed it, so a retry on the same name is refused (`AlreadyExists`)
    /// until it is cleared -- but this reading is stale by the time a
    /// caller acts on it, so a retry belongs at a fresh name rather than at
    /// a deletion aimed by pathname. The off-Windows outcome; see
    /// [`RemovalFailed`](Self::RemovalFailed) for Windows's equivalent.
    ///
    /// On Windows it also covers a volume without POSIX delete semantics,
    /// where cleanup could only mark the file delete-on-close: another
    /// process's open handle keeps the name, refusing a same-name retry,
    /// until that handle closes.
    MayRemain,
    /// The path could not be read, so whether a partial file is there is
    /// unknown. Carries why; the write failure itself is still `source`.
    Unreadable(io::Error),
    /// Windows only: a confirmed partial file could not be deleted through
    /// the verified handle. Carries why, rather than discarding it the way
    /// falling back to [`MayRemain`](Self::MayRemain) would; a retry
    /// belongs at a fresh name exactly as [`MayRemain`](Self::MayRemain)'s
    /// does.
    RemovalFailed(io::Error),
}

/// Anything that can stop a ROM import.
#[derive(Debug)]
pub enum ImportError {
    /// The ROM file could not be opened or read.
    ReadFailed {
        /// The path the importer tried to read.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },
    /// The file is not exactly [`ROM_SIZE`](crate::ROM_SIZE) bytes.
    WrongSize {
        /// The size seen, in bytes.
        actual: u64,
    },
    /// The file is the right size but carries no valid cartridge header.
    BadHeader(HeaderFault),
    /// The ROM is a GBA cartridge, but not one this importer knows.
    UnsupportedRevision {
        /// The whole-file SHA-1.
        sha1: Digest,
        /// The header's 4-byte game code.
        game_code: [u8; 4],
        /// The header's version byte.
        version: u8,
    },
    /// A profile matched by hash, but the ROM's header disagreed with it.
    ///
    /// A SHA-1 collision is not a serious possibility here; in practice this
    /// means the profile table itself is wrong.
    ProfileHeaderMismatch {
        /// The profile's name.
        profile: &'static str,
    },
    /// A pointer read out of the ROM does not address the cartridge window.
    PointerOutOfRange {
        /// The ROM offset the pointer was read from.
        at: usize,
        /// The raw 32-bit value.
        raw: u32,
    },
    /// A read ran past the end of the ROM.
    Truncated {
        /// The ROM offset the read started at.
        at: usize,
        /// How many bytes were wanted.
        len: usize,
    },
    /// A table index was past the table's end.
    IndexOutOfRange {
        /// The table's name, for the message.
        table: &'static str,
        /// The index asked for.
        index: usize,
        /// How many entries the table has.
        count: usize,
    },
    /// A struct in the ROM disagreed with the profile that claims to
    /// describe it.
    ///
    /// Corroboration, never selection: the profile's addresses are
    /// authoritative, and this says the ROM does not back them up. In
    /// practice it means the profile table is wrong, so the importer
    /// refuses rather than packing whatever the addresses happened to hit.
    StructMismatch {
        /// The root's name, e.g. `"general"`.
        root: &'static str,
        /// The struct field that disagreed, e.g. `"Tileset.tiles"`.
        field: &'static str,
    },
    /// An LZ77 stream in the ROM could not be decompressed.
    Lz77 {
        /// The ROM offset the stream starts at.
        at: usize,
        /// What went wrong.
        fault: Lz77Fault,
    },
    /// A decoded length was past what the format allows.
    Length {
        /// What was being measured, for the message.
        what: &'static str,
        /// The value decoded.
        value: usize,
        /// The largest value the format allows.
        max: usize,
    },
    /// A root's bytes did not fit the pack entry the format shapes them
    /// into: tiles that do not fill the declared raster, say.
    ///
    /// Only reachable if the profile table disagrees with the ROM, since
    /// every root was checked against real bytes when it was generated.
    EntryShape {
        /// The pack id the root produces.
        id: &'static str,
        /// What the format objected to.
        source: pack_format::EntryShapeError,
    },
    /// A glyph-sheet root claims a shape the `.latfont` decoder cannot
    /// honour: the layout is fixed at 256x512 pixels, 2bpp, 32 KiB.
    ///
    /// Only reachable from a wrong profile; the generator records the pack
    /// entry's own shape.
    FontShape {
        /// The pack id the root produces.
        id: &'static str,
        /// The claimed width in pixels.
        width: u32,
        /// The claimed height in pixels.
        height: u32,
        /// The claimed bits per pixel.
        bit_depth: u8,
        /// The claimed stored length in bytes.
        len: u32,
    },
    /// An instrument sample's `WaveData` is DPCM-compressed (`type != 0`).
    ///
    /// The profile says this root is plain PCM, so a compressed header means
    /// the ROM disagrees with it. Species cries are the compressed samples;
    /// their roots are read through [`ImportError::CryWaveType`] instead.
    CompressedSample {
        /// The pack id the root produces.
        id: &'static str,
    },
    /// A cry table record's `ToneData` byte is not the one `cry` or
    /// `cry_reverse` writes (`pokeemerald/asm/macros/music_voice.inc:142-152`).
    ///
    /// The `type` byte is what separates a cry from any other voice and the
    /// normal table from the reverse one, so a wrong value there is a record
    /// that is not a cry of this table's mode.
    CryToneData {
        /// The table's symbol, `gCryTable` or `gCryTable_Reverse`.
        table: &'static str,
        /// The record's position in the table.
        slot: usize,
        /// The `ToneData` field that disagreed.
        field: &'static str,
        /// The byte the macro writes.
        expected: u8,
        /// The byte the ROM holds.
        actual: u8,
    },
    /// A reverse cry record names a different sample than the normal record
    /// at the same position, or a record names the sample recorded for
    /// another position.
    CryPointerMismatch {
        /// The table's symbol.
        table: &'static str,
        /// The record's position in the table.
        slot: usize,
        /// The sample the position requires.
        expected: crate::reader::GbaPtr,
        /// The sample the record names.
        actual: crate::reader::GbaPtr,
    },
    /// Two positions of the normal cry table name one sample.
    ///
    /// Each cry owns its sample, so a repeat is a table the pack cannot
    /// express as one sample id per position.
    RepeatedCrySample {
        /// The first position naming the sample.
        first: usize,
        /// The later position naming it again.
        slot: usize,
        /// The shared pointer.
        ptr: crate::reader::GbaPtr,
    },
    /// A cry sample's `WaveData.type` is not the DPCM-compressed `1`.
    CryWaveType {
        /// The pack id the root produces.
        id: &'static str,
        /// The type word the ROM holds.
        kind: u16,
    },
    /// A voicegroup slot's `ToneData.type` is one the importer does not
    /// model: not a `DirectSound`, CGB, key-split, or rhythm voice.
    VoiceType {
        /// The voicegroup's pack id.
        root: &'static str,
        /// The slot index.
        slot: usize,
        /// The type byte.
        kind: u8,
    },
    /// A voicegroup slot or cry table record points at a sample,
    /// voicegroup, or key-split table the profile does not record.
    ///
    /// The pack links by id, so a pointer with no id is unrepresentable.
    /// The generator records every reachable root, so this is a wrong
    /// profile, not a gap to fill at run time.
    UnresolvedPointer {
        /// The voicegroup's pack id, or the cry table's symbol.
        root: &'static str,
        /// The slot index.
        slot: usize,
        /// What the pointer was expected to address.
        what: &'static str,
        /// The pointer itself.
        ptr: crate::reader::GbaPtr,
    },
    /// A song track's byte-code could not be followed.
    Song {
        /// The song's pack id.
        id: &'static str,
        /// The track index.
        track: usize,
        /// The ROM offset of the command that failed.
        at: usize,
        /// What went wrong.
        fault: SongFault,
    },
    /// The audio schema refused what the ROM holds.
    ///
    /// [`assets`]'s constructors bound a sample's loop point, a key-split
    /// table's length, a voicegroup's slot count, and a pan override. A
    /// ROM value outside those bounds is a profile the schema cannot carry.
    Audio {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::AudioError,
    },
    /// The battle-message schema refused what the ROM holds: a stream with
    /// no well-formed terminator, or a table the inventory cannot be filled
    /// from.
    BattleMessage {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::BattleMessageError,
    },
    /// The summary-move schema refused what the ROM holds: a stream with no
    /// well-formed terminator, or a record the tables cannot be filled from.
    SummaryMove {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::SummaryMoveError,
    },
    /// The summary-identity schema refused what the ROM holds: a stream with no
    /// well-formed terminator, or a record the tables cannot be filled from.
    SummaryIdentity {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::SummaryIdentityError,
    },
    /// The field-message schema refused what the ROM holds: a stream with no
    /// well-formed terminator, or roots the inventory cannot be filled from.
    FieldMessage {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::FieldMessageError,
    },
    /// The start-menu message schema refused what the ROM holds: a stream with
    /// no well-formed terminator, a missing `{PLAYER}` placeholder, or roots
    /// the inventory cannot be filled from.
    StartMenuMessage {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::StartMenuMessageError,
    },
    /// The intro-speech schema refused what the ROM holds: a stream with no
    /// well-formed terminator, a missing `{PLAYER}` placeholder, or roots the
    /// inventory cannot be filled from.
    IntroSpeech {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::IntroSpeechError,
    },
    /// The trainer defeat-speech schema refused what the ROM holds: a stream
    /// with no well-formed terminator, or roots the inventory cannot be filled
    /// from.
    TrainerDefeatSpeech {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::TrainerDefeatSpeechError,
    },
    /// The sight-trainer intro-speech schema refused what the ROM holds: a
    /// stream with no well-formed terminator, or roots the inventory cannot be
    /// filled from.
    SightTrainerIntroSpeech {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::SightTrainerIntroSpeechError,
    },
    /// Mom's fresh-save message schema refused what the ROM holds: a stream
    /// with no well-formed terminator or no player placeholder.
    MomFreshSaveMessage {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::MomFreshSaveMessageError,
    },
    /// The trainer class-name schema refused what the ROM holds: a fixed-width
    /// row with no well-formed terminator, or a nonzero byte after a name.
    TrainerClassName {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::pack::TrainerClassNameError,
    },
    /// The battle-animation schema refused what the ROM holds: a program
    /// whose shape or operands the catalog cannot carry, or roots it cannot
    /// be assembled from.
    BattleAnimation {
        /// The pack id being built.
        id: &'static str,
        /// What the schema objected to.
        source: assets::BattleAnimationError,
    },
    /// A battle-animation command byte is not one of `sScriptCmdTable`'s slots.
    AnimationOpcode {
        /// The ROM offset of the command.
        at: usize,
        /// The byte found.
        opcode: u8,
    },
    /// A battle-animation command names a template, task, or program the
    /// profile does not record.
    AnimationPointer {
        /// The ROM offset of the operand.
        at: usize,
        /// What the operand should name: a template, a task, or a program.
        what: &'static str,
        /// The address found.
        ptr: crate::reader::GbaPtr,
    },
    /// The asset pack could not be assembled.
    PackWrite(pack_format::PackWriteError),
    /// The pack's destination is the source ROM itself.
    ///
    /// [`Rom::load`](crate::Rom::load) reads the whole image into memory
    /// before a byte is written, so the write would *succeed* and leave the
    /// player holding a pack where their cartridge image used to be. The
    /// importer refuses instead, before writing anything
    ///.
    SameFile {
        /// The ROM that would have been overwritten.
        path: PathBuf,
    },
    /// The asset pack could not be written to disk.
    WriteFailed {
        /// The path the importer tried to write.
        path: PathBuf,
        /// What cleanup saw at `path` once the write had failed.
        partial: PartialFile,
        /// The underlying I/O failure, untouched. A caller tells a quota
        /// failure from a device one by its
        /// [`raw_os_error`](io::Error::raw_os_error), which only survives
        /// if nothing rebuilds or wraps this -- so what cleanup observed
        /// rides in `partial` instead.
        source: io::Error,
    },
    /// Every domain reader ran and produced nothing.
    ///
    /// The importer fails *closed* rather than writing an empty pack: a
    /// zero-entry pack would look like a successful import to every
    /// downstream check `(gated-by-default)` `(test-ratchet)`. Unreachable
    /// with a shipped profile, whose root table is never empty; it is
    /// what a profile with no roots recorded produces.
    EmptyPack,
}

impl fmt::Display for ImportError {
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per variant of an exhaustive error enum; splitting the match \
                  would only scatter the catalogue (`xtask`'s `ExtractError` precedent)"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadFailed { path, source } => write!(
                f,
                "could not read ROM `{}`: {}",
                OneLinePath(path),
                OneLineText(source)
            ),
            Self::WrongSize { actual } => write!(
                f,
                "ROM is {actual} bytes; a Pokemon Emerald ROM is exactly {} bytes",
                crate::ROM_SIZE
            ),
            Self::BadHeader(fault) => write!(f, "not a GBA ROM: {fault}"),
            Self::UnsupportedRevision {
                sha1,
                game_code,
                version,
            } => {
                f.write_str("unsupported ROM (game code ")?;
                write_ascii(f, game_code)?;
                write!(
                    f,
                    ", version {version}, SHA-1 {sha1}); the only supported ROM is {} with SHA-1 {}",
                    EMERALD_US_REV0.name, EMERALD_US_REV0.sha1
                )
            }
            Self::ProfileHeaderMismatch { profile } => write!(
                f,
                "ROM matches profile `{}` by SHA-1 but its header game code or version disagrees",
                OneLineText(profile)
            ),
            Self::PointerOutOfRange { at, raw } => write!(
                f,
                "pointer {raw:#010x} at ROM offset {at:#08x} is outside the cartridge window"
            ),
            Self::Truncated { at, len } => write!(
                f,
                "a {len}-byte read at ROM offset {at:#08x} runs past the end of the ROM"
            ),
            Self::IndexOutOfRange {
                table,
                index,
                count,
            } => write!(
                f,
                "index {index} is past the end of table `{table}` ({count} entries)"
            ),
            Self::StructMismatch { root, field } => write!(
                f,
                "the ROM's `{field}` for `{root}` disagrees with this revision profile"
            ),
            Self::Lz77 { at, fault } => {
                write!(f, "LZ77 stream at ROM offset {at:#08x}: {fault}")
            }
            Self::Length { what, value, max } => {
                write!(f, "{what} is {value}, over the maximum of {max}")
            }
            Self::EntryShape { id, source } => {
                write!(f, "asset `{id}` does not fit its pack entry: {source}")
            }
            Self::FontShape {
                id,
                width,
                height,
                bit_depth,
                len,
            } => write!(
                f,
                "`{id}` claims a {width}x{height}/{bit_depth}bpp glyph sheet of {len} bytes; the ROM stores 256x512/2bpp in 32768"
            ),
            Self::CompressedSample { id } => {
                write!(f, "`{id}` is DPCM-compressed in the ROM, but this revision profile records it as plain PCM")
            }
            Self::CryToneData {
                table,
                slot,
                field,
                expected,
                actual,
            } => write!(
                f,
                "`{table}` record {slot} has `{field}` {actual:#04x}, not the {expected:#04x} a cry record holds"
            ),
            Self::CryPointerMismatch {
                table,
                slot,
                expected,
                actual,
            } => write!(
                f,
                "`{table}` record {slot} points at {:#010x}, not the {:#010x} its position requires",
                actual.raw(),
                expected.raw()
            ),
            Self::RepeatedCrySample { first, slot, ptr } => write!(
                f,
                "`gCryTable` records {first} and {slot} both point at the sample {:#010x}",
                ptr.raw()
            ),
            Self::CryWaveType { id, kind } => write!(
                f,
                "`{id}` has `WaveData` type {kind}, not the DPCM-compressed 1 every cry uses"
            ),
            Self::VoiceType { root, slot, kind } => write!(
                f,
                "`{root}` slot {slot} has voice type {kind:#04x}, which the importer does not model"
            ),
            Self::UnresolvedPointer {
                root,
                slot,
                what,
                ptr,
            } => write!(
                f,
                "`{root}` slot {slot} points at {what} {:#010x}, which this revision profile does not record",
                ptr.raw()
            ),
            Self::Song {
                id,
                track,
                at,
                fault,
            } => write!(f, "`{id}` track {track} at ROM offset {at:#08x}: {fault}"),
            Self::Audio { id, source } => write!(f, "`{id}`: {source}"),
            Self::BattleMessage { id, source } => write!(f, "`{id}`: {source}"),
            Self::FieldMessage { id, source } => write!(f, "`{id}`: {source}"),
            Self::StartMenuMessage { id, source } => write!(f, "`{id}`: {source}"),
            Self::IntroSpeech { id, source } => write!(f, "`{id}`: {source}"),
            Self::TrainerDefeatSpeech { id, source } => write!(f, "`{id}`: {source}"),
            Self::SightTrainerIntroSpeech { id, source } => write!(f, "`{id}`: {source}"),
            Self::MomFreshSaveMessage { id, source } => write!(f, "`{id}`: {source}"),
            Self::TrainerClassName { id, source } => write!(f, "`{id}`: {source}"),
            Self::SummaryMove { id, source } => write!(f, "`{id}`: {source}"),
            Self::SummaryIdentity { id, source } => write!(f, "`{id}`: {source}"),
            Self::BattleAnimation { id, source } => write!(f, "`{id}`: {}", OneLineText(source)),
            Self::AnimationOpcode { at, opcode } => write!(
                f,
                "battle animation command at ROM offset {at:#08x} has opcode {opcode:#04x}, which is not a command"
            ),
            Self::AnimationPointer { at, what, ptr } => write!(
                f,
                "battle animation operand at ROM offset {at:#08x} points at {what} {:#010x}, which this revision profile does not record",
                ptr.raw()
            ),
            Self::PackWrite(source) => {
                write!(f, "could not assemble the asset pack: {}", OneLineText(source))
            }
            Self::SameFile { path } => write!(
                f,
                "refusing to write the asset pack over the source ROM `{}`",
                OneLinePath(path)
            ),
            Self::WriteFailed {
                path,
                partial,
                source,
            } => {
                write!(
                    f,
                    "could not write `{}`: {}",
                    OneLinePath(path),
                    OneLineText(source)
                )?;
                match partial {
                    PartialFile::Gone => Ok(()),
                    PartialFile::MayRemain => f.write_str(
                        " (a partial file may remain there; retry with a fresh \
                         destination name)",
                    ),
                    PartialFile::Unreadable(why) => write!(
                        f,
                        " (and the destination could not be read to tell whether a partial \
                         file remains: {})",
                        OneLineText(why)
                    ),
                    PartialFile::RemovalFailed(why) => write!(
                        f,
                        " (a partial file remains there and could not be removed: {}; \
                         retry with a fresh destination name)",
                        OneLineText(why)
                    ),
                }
            }
            Self::EmptyPack => f.write_str(
                "the ROM's profile records no assets, so no pack was written",
            ),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadFailed { source, .. } | Self::WriteFailed { source, .. } => Some(source),
            Self::PackWrite(source) => Some(source),
            Self::EntryShape { source, .. } => Some(source),
            Self::Audio { source, .. } => Some(source),
            Self::BattleMessage { source, .. } => Some(source),
            Self::FieldMessage { source, .. } => Some(source),
            Self::StartMenuMessage { source, .. } => Some(source),
            Self::IntroSpeech { source, .. } => Some(source),
            Self::TrainerDefeatSpeech { source, .. } => Some(source),
            Self::SightTrainerIntroSpeech { source, .. } => Some(source),
            Self::MomFreshSaveMessage { source, .. } => Some(source),
            Self::TrainerClassName { source, .. } => Some(source),
            Self::SummaryMove { source, .. } => Some(source),
            Self::SummaryIdentity { source, .. } => Some(source),
            Self::BattleAnimation { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<pack_format::PackWriteError> for ImportError {
    fn from(source: pack_format::PackWriteError) -> Self {
        Self::PackWrite(source)
    }
}

/// Render a header ASCII field, substituting `?` for anything unprintable.
///
/// Header fields are validated as printable ASCII before a
/// [`ImportError::UnsupportedRevision`] is built, so the substitution is
/// belt-and-braces: it keeps a malformed byte from reaching the terminal as
/// a control character.
fn write_ascii(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    for &byte in bytes {
        let c = if byte.is_ascii_graphic() || byte == b' ' {
            char::from(byte)
        } else {
            '?'
        };
        f.write_str(c.encode_utf8(&mut [0u8; 4]))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{HeaderFault, ImportError, Lz77Fault, PartialFile, SongFault};

    #[test]
    fn unsupported_revision_names_the_one_supported_rom() {
        let err = ImportError::UnsupportedRevision {
            sha1: crate::Digest::from_hex("0123456789abcdef0123456789abcdef01234567"),
            game_code: *b"BPRE",
            version: 1,
        };
        let text = err.to_string();
        assert_eq!(
            text,
            "unsupported ROM (game code BPRE, version 1, SHA-1 \
             0123456789abcdef0123456789abcdef01234567); the only supported ROM is \
             Pokemon Emerald (US) rev 0 with SHA-1 \
             f3ae088181bf583e55daf962a92bb46f4f1d07b7"
        );
        assert!(!text.contains('\n'), "messages stay on one line");
    }

    #[test]
    fn unprintable_game_code_is_masked() {
        let err = ImportError::UnsupportedRevision {
            sha1: crate::Digest::from_bytes([0; 20]),
            game_code: [0x00, 0x1b, b'E', b'E'],
            version: 0,
        };
        assert!(err.to_string().contains("game code ??EE"));
    }

    #[test]
    fn path_bearing_messages_are_escaped_and_stay_one_line() {
        // A player's own path is untrusted the same way the ROM's header
        // bytes are (`write_ascii`, above): a name holding a newline or an
        // ESC byte must not reach the terminal verbatim, or the "one line"
        // promise at the top of this module breaks on the player's own
        // filename rather than on anything the ROM contributed.
        let hostile = std::path::PathBuf::from("roms/one\ntwo\u{1b}[2Kthree.gba");
        let cases = [
            ImportError::ReadFailed {
                path: hostile.clone(),
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            },
            ImportError::SameFile {
                path: hostile.clone(),
            },
            ImportError::WriteFailed {
                path: hostile.clone(),
                partial: PartialFile::Gone,
                source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            },
            // Both cleanup findings append to the same line, so each one
            // owes the promise the plain rendering does.
            ImportError::WriteFailed {
                path: hostile.clone(),
                partial: PartialFile::MayRemain,
                source: std::io::Error::from(std::io::ErrorKind::StorageFull),
            },
            ImportError::WriteFailed {
                path: hostile,
                partial: PartialFile::Unreadable(std::io::Error::from(
                    std::io::ErrorKind::PermissionDenied,
                )),
                source: std::io::Error::from(std::io::ErrorKind::StorageFull),
            },
        ];
        for case in cases {
            let text = case.to_string();
            assert!(!text.contains('\n'), "{text:?}");
            assert!(!text.contains('\u{1b}'), "{text:?}");
            // The escaped path must still be legible, not merely stripped
            // silently.
            assert!(
                text.contains(r"roms/one\ntwo\u{1b}[2Kthree.gba"),
                "escaped path missing from {text:?}"
            );
        }
    }

    #[test]
    fn an_ordinary_path_prints_the_literal_a_player_can_copy_back() {
        let err = ImportError::SameFile {
            path: std::path::PathBuf::from(r#"C:\Users\me\my "roms"\emerald.gba"#),
        };
        assert!(
            err.to_string()
                .contains(r#"`C:\Users\me\my "roms"\emerald.gba`"#),
            "{err}"
        );
    }

    #[test]
    fn every_line_breaker_and_terminal_control_is_escaped() {
        let path = std::path::PathBuf::from("a\rb\tc\u{7f}d\u{9b}e\u{2028}f\u{2029}g");
        let text = ImportError::SameFile { path }.to_string();
        assert!(
            text.contains(r"a\rb\tc\u{7f}d\u{9b}e\u{2028}f\u{2029}g"),
            "{text}"
        );
    }

    #[test]
    fn bidi_controls_cannot_reorder_the_text_after_the_path() {
        let path = std::path::PathBuf::from(
            "a\u{202e}b\u{202a}c\u{202b}d\u{202c}e\u{202d}f\u{2066}g\u{2067}h\u{2068}i\u{2069}j\u{200e}k\u{200f}l\u{61c}m",
        );
        let text = ImportError::SameFile { path }.to_string();
        assert!(
            text.contains(
                r"a\u{202e}b\u{202a}c\u{202b}d\u{202c}e\u{202d}f\u{2066}g\u{2067}h\u{2068}i\u{2069}j\u{200e}k\u{200f}l\u{61c}m"
            ),
            "{text}"
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat list of a case per ImportError variant; splitting it scatters the single-line claim"
    )]
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one literal list of every variant, so a new variant cannot skip the single-line check"
    )]
    fn messages_are_single_line() {
        let cases = [
            ImportError::WrongSize { actual: 12 },
            ImportError::BadHeader(HeaderFault::Checksum),
            ImportError::ProfileHeaderMismatch { profile: "x" },
            ImportError::PointerOutOfRange {
                at: 0x10,
                raw: 0x0000_0000,
            },
            ImportError::Truncated {
                at: 0x00ff_fff0,
                len: 64,
            },
            ImportError::IndexOutOfRange {
                table: "species",
                index: 9,
                count: 4,
            },
            ImportError::StructMismatch {
                root: "general",
                field: "Tileset.tiles",
            },
            ImportError::Lz77 {
                at: 0x20,
                fault: Lz77Fault::WrongType,
            },
            ImportError::Length {
                what: "sprite size",
                value: 9,
                max: 8,
            },
            ImportError::EntryShape {
                id: "title/image/press_start",
                source: pack_format::EntryShapeError::UnsupportedBitDepth(3),
            },
            ImportError::PackWrite(pack_format::PackWriteError::DuplicateId("a".into())),
            ImportError::FontShape {
                id: "font/normal/glyphs",
                width: 128,
                height: 512,
                bit_depth: 2,
                len: 32768,
            },
            ImportError::CompressedSample {
                id: "audio/sample/direct-sound/x",
            },
            ImportError::VoiceType {
                root: "audio/voicegroup/title",
                slot: 3,
                kind: 0x20,
            },
            ImportError::UnresolvedPointer {
                root: "audio/voicegroup/title",
                slot: 3,
                what: "a sample",
                ptr: crate::reader::GbaPtr::AT_BASE,
            },
            ImportError::Audio {
                id: "audio/voicegroup/title",
                source: assets::AudioError::Truncated,
            },
            ImportError::BattleMessage {
                id: "battle-message/table",
                source: assets::pack::BattleMessageError::Truncated,
            },
            ImportError::FieldMessage {
                id: "field-message/table",
                source: assets::pack::FieldMessageError::Truncated,
            },
            ImportError::StartMenuMessage {
                id: "start-menu-message/table",
                source: assets::pack::StartMenuMessageError::Truncated,
            },
            ImportError::IntroSpeech {
                id: "intro-speech/table",
                source: assets::pack::IntroSpeechError::Truncated,
            },
            ImportError::TrainerDefeatSpeech {
                id: "trainer-defeat-speech/table",
                source: assets::pack::TrainerDefeatSpeechError::Truncated,
            },
            ImportError::SightTrainerIntroSpeech {
                id: "sight-trainer-intro-speech/table",
                source: assets::pack::SightTrainerIntroSpeechError::Truncated,
            },
            ImportError::MomFreshSaveMessage {
                id: "mom-fresh-save-message/table",
                source: assets::pack::MomFreshSaveMessageError::Truncated,
            },
            ImportError::TrainerClassName {
                id: "trainer-class-name/table",
                source: assets::pack::TrainerClassNameError::Truncated,
            },
            ImportError::SummaryMove {
                id: "summary-move/table",
                source: assets::pack::SummaryMoveError::Truncated,
            },
            ImportError::SummaryIdentity {
                id: "summary-identity/table",
                source: assets::pack::SummaryIdentityError::Truncated,
            },
            ImportError::BattleAnimation {
                id: "battle-anim/catalog",
                source: assets::BattleAnimationError::EmptyProgram,
            },
            ImportError::AnimationOpcode {
                at: 0x20,
                opcode: 0x30,
            },
            ImportError::AnimationPointer {
                at: 0x24,
                what: "a template",
                ptr: crate::reader::GbaPtr::AT_BASE,
            },
            ImportError::Song {
                id: "audio/song/mus_title",
                track: 2,
                at: 0x10,
                fault: SongFault::JumpOutsideRom,
            },
            ImportError::EmptyPack,
            ImportError::SameFile {
                path: std::path::PathBuf::from("/roms/emerald.gba"),
            },
        ];
        for case in cases {
            let text = case.to_string();
            assert!(!text.is_empty());
            assert!(!text.contains('\n'), "{text}");
        }
    }

    #[test]
    fn cry_messages_are_single_line() {
        let cases = [
            ImportError::CryToneData {
                table: "gCryTable",
                slot: 3,
                field: "type",
                expected: 0x20,
                actual: 0x00,
            },
            ImportError::CryPointerMismatch {
                table: "gCryTable_Reverse",
                slot: 3,
                expected: crate::reader::GbaPtr::AT_BASE,
                actual: crate::reader::GbaPtr::AT_BASE,
            },
            ImportError::RepeatedCrySample {
                first: 1,
                slot: 3,
                ptr: crate::reader::GbaPtr::AT_BASE,
            },
            ImportError::CryWaveType {
                id: "audio/sample/direct-sound/cry/x",
                kind: 0,
            },
        ];
        for case in cases {
            let text = case.to_string();
            assert!(!text.is_empty());
            assert!(!text.contains('\n'), "{text}");
        }
    }

    #[test]
    fn wrong_size_names_the_expected_size() {
        assert_eq!(
            ImportError::WrongSize { actual: 1 }.to_string(),
            "ROM is 1 bytes; a Pokemon Emerald ROM is exactly 16777216 bytes"
        );
    }

    #[test]
    fn faults_render() {
        assert_eq!(
            HeaderFault::FixedByte.to_string(),
            "the fixed header byte at 0xB2 is wrong"
        );
        assert_eq!(
            Lz77Fault::BackReferenceTooFar {
                displacement: 4,
                produced: 2
            }
            .to_string(),
            "a back-reference reaches 4 bytes back with only 2 produced"
        );
        assert_eq!(
            Lz77Fault::SizeMismatch {
                expected: 4,
                actual: 5
            }
            .to_string(),
            "decoded 5 bytes, expected 4"
        );
    }

    #[test]
    fn pack_write_errors_convert() {
        let err: ImportError = pack_format::PackWriteError::InvalidId(String::new()).into();
        assert!(matches!(err, ImportError::PackWrite(_)));
    }
}
