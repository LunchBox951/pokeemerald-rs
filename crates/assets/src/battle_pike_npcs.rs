//! The Battle Pike NPC-room catalogue: 25 records, each an overworld
//! graphics id and three speech-table indices.
//!
//! Source: `struct PikeRoomNPC` (`src/battle_pike.c:27-32`) and `sNPCTable`
//! (`:267-419`). `GetNPCRoomGraphicsId` draws a row with a random number
//! modulo the table length and returns its graphics id (`:1094-1097`);
//! `BufferNPCMessage` then picks one of the row's three speech indices from
//! the current challenge battle number (`:762-772`). The graphics ids are the
//! `OBJ_EVENT_GFX_*` values of `include/constants/event_objects.h`.
//!
//! The three speech values are indices into upstream's 42-entry speech table
//! (`sNPCSpeeches`), not words or text ids. Row order is kept, because the
//! random draw indexes it directly.
//!
//! Data and bounded access only: the speech table itself, the Easy Chat
//! payloads, any dialogue text, the random draw, room generation and Pike
//! gameplay are not ported here.

use std::error::Error;
use std::fmt;

/// The number of NPC records (`ARRAY_COUNT(sNPCTable)`).
pub const PIKE_NPC_COUNT: usize = 25;

/// The number of speech indices per record.
pub const PIKE_NPC_SPEECHES: usize = 3;

/// The size of upstream's speech table; every speech index is below it.
pub const PIKE_NPC_SPEECH_TABLE_LEN: usize = 42;

/// The last challenge battle number served by a record's first speech.
pub const PIKE_NPC_FIRST_SPEECH_LAST_BATTLE: u16 = 4;

/// The last challenge battle number served by a record's second speech.
pub const PIKE_NPC_SECOND_SPEECH_LAST_BATTLE: u16 = 10;

/// A failed lookup in the Battle Pike NPC catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PikeNpcError {
    /// The record index is not below [`PIKE_NPC_COUNT`].
    InvalidIndex(usize),
}

impl fmt::Display for PikeNpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIndex(index) => write!(
                f,
                "Battle Pike NPC record `{index}` is out of range (there are {PIKE_NPC_COUNT})"
            ),
        }
    }
}

impl Error for PikeNpcError {}

/// One Battle Pike NPC record (`struct PikeRoomNPC`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PikeNpc {
    /// The `OBJ_EVENT_GFX_*` object-graphics id of the NPC.
    pub graphics_id: u16,
    /// The speech-table indices (`speechId1` to `speechId3`): for challenge
    /// battle numbers up to 4, up to 10, and later.
    pub speech_ids: [u8; PIKE_NPC_SPEECHES],
}

impl PikeNpc {
    /// Returns the speech-table index this record gives while the challenge
    /// is at `battle_number` (`curChallengeBattleNum`).
    #[must_use]
    pub const fn speech_index(&self, battle_number: u16) -> u8 {
        if battle_number <= PIKE_NPC_FIRST_SPEECH_LAST_BATTLE {
            self.speech_ids[0]
        } else if battle_number <= PIKE_NPC_SECOND_SPEECH_LAST_BATTLE {
            self.speech_ids[1]
        } else {
            self.speech_ids[2]
        }
    }
}

const fn npc(graphics_id: u16, first: u8, second: u8, third: u8) -> PikeNpc {
    PikeNpc {
        graphics_id,
        speech_ids: [first, second, third],
    }
}

/// `sNPCTable`, in upstream order.
static NPCS: [PikeNpc; PIKE_NPC_COUNT] = [
    npc(18, 3, 5, 6),    // OBJ_EVENT_GFX_POKEFAN_F
    npc(5, 13, 32, 37),  // OBJ_EVENT_GFX_NINJA_BOY
    npc(17, 8, 11, 12),  // OBJ_EVENT_GFX_FAT_MAN
    npc(36, 34, 30, 33), // OBJ_EVENT_GFX_BUG_CATCHER
    npc(21, 0, 0, 0),    // OBJ_EVENT_GFX_EXPERT_M
    npc(30, 1, 1, 1),    // OBJ_EVENT_GFX_OLD_WOMAN
    npc(44, 22, 23, 27), // OBJ_EVENT_GFX_BLACK_BELT
    npc(55, 8, 22, 31),  // OBJ_EVENT_GFX_HIKER
    npc(14, 13, 39, 21), // OBJ_EVENT_GFX_GIRL_3
    npc(20, 2, 4, 17),   // OBJ_EVENT_GFX_WOMAN_2
    npc(56, 30, 20, 36), // OBJ_EVENT_GFX_CYCLING_TRIATHLETE_M
    npc(66, 28, 34, 25), // OBJ_EVENT_GFX_MAN_5
    npc(38, 23, 38, 26), // OBJ_EVENT_GFX_SCHOOL_KID_M
    npc(50, 23, 30, 11), // OBJ_EVENT_GFX_FISHERMAN
    npc(47, 15, 19, 14), // OBJ_EVENT_GFX_LASS
    npc(39, 2, 29, 26),  // OBJ_EVENT_GFX_MANIAC
    npc(51, 37, 12, 32), // OBJ_EVENT_GFX_RUNNING_TRIATHLETE_M
    npc(33, 24, 23, 38), // OBJ_EVENT_GFX_MAN_3
    npc(24, 5, 22, 4),   // OBJ_EVENT_GFX_WOMAN_3
    npc(11, 41, 37, 35), // OBJ_EVENT_GFX_LITTLE_BOY
    npc(53, 39, 14, 13), // OBJ_EVENT_GFX_TUBER_F
    npc(48, 10, 7, 9),   // OBJ_EVENT_GFX_GENTLEMAN
    npc(12, 40, 20, 16), // OBJ_EVENT_GFX_LITTLE_GIRL
    npc(52, 18, 13, 21), // OBJ_EVENT_GFX_RUNNING_TRIATHLETE_F
    npc(19, 22, 31, 27), // OBJ_EVENT_GFX_MAN_1
];

/// Returns the NPC record at upstream index `index`.
///
/// # Errors
///
/// Returns [`PikeNpcError::InvalidIndex`] when `index` is [`PIKE_NPC_COUNT`]
/// or more.
pub fn pike_npc(index: usize) -> Result<&'static PikeNpc, PikeNpcError> {
    NPCS.get(index).ok_or(PikeNpcError::InvalidIndex(index))
}

/// Returns every NPC record in upstream order.
#[must_use]
pub fn pike_npcs() -> &'static [PikeNpc; PIKE_NPC_COUNT] {
    &NPCS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(graphics id, speech indices)` per row, laid out by hand from
    /// `sNPCTable` and `include/constants/event_objects.h`.
    const PINNED: [(u16, [u8; 3]); 25] = [
        (18, [3, 5, 6]),
        (5, [13, 32, 37]),
        (17, [8, 11, 12]),
        (36, [34, 30, 33]),
        (21, [0, 0, 0]),
        (30, [1, 1, 1]),
        (44, [22, 23, 27]),
        (55, [8, 22, 31]),
        (14, [13, 39, 21]),
        (20, [2, 4, 17]),
        (56, [30, 20, 36]),
        (66, [28, 34, 25]),
        (38, [23, 38, 26]),
        (50, [23, 30, 11]),
        (47, [15, 19, 14]),
        (39, [2, 29, 26]),
        (51, [37, 12, 32]),
        (33, [24, 23, 38]),
        (24, [5, 22, 4]),
        (11, [41, 37, 35]),
        (53, [39, 14, 13]),
        (48, [10, 7, 9]),
        (12, [40, 20, 16]),
        (52, [18, 13, 21]),
        (19, [22, 31, 27]),
    ];

    #[test]
    fn every_record_matches_upstream_in_order() {
        assert_eq!(PINNED.len(), PIKE_NPC_COUNT);
        for (index, (graphics_id, speech_ids)) in PINNED.iter().enumerate() {
            let record = pike_npc(index).unwrap();
            assert_eq!(record.graphics_id, *graphics_id, "row {index} graphics");
            assert_eq!(record.speech_ids, *speech_ids, "row {index} speeches");
        }
    }

    #[test]
    fn issue_spot_rows_hold() {
        assert_eq!(pike_npc(0).unwrap(), &npc(18, 3, 5, 6));
        assert_eq!(pike_npc(1).unwrap(), &npc(5, 13, 32, 37));
        assert_eq!(pike_npc(4).unwrap(), &npc(21, 0, 0, 0));
        assert_eq!(pike_npc(24).unwrap(), &npc(19, 22, 31, 27));
    }

    #[test]
    fn indices_at_or_past_the_count_are_refused() {
        for index in [PIKE_NPC_COUNT, PIKE_NPC_COUNT + 1, usize::MAX] {
            assert_eq!(pike_npc(index), Err(PikeNpcError::InvalidIndex(index)));
        }
        assert!(pike_npc(PIKE_NPC_COUNT - 1).is_ok());
    }

    #[test]
    fn every_speech_index_fits_the_speech_table() {
        for record in pike_npcs() {
            for speech in record.speech_ids {
                assert!(usize::from(speech) < PIKE_NPC_SPEECH_TABLE_LEN, "{speech}");
            }
        }
        assert_eq!(PIKE_NPC_SPEECH_TABLE_LEN, 42);
    }

    #[test]
    fn speech_column_follows_the_battle_number() {
        let record = pike_npc(1).unwrap();
        for battle in 0..=4 {
            assert_eq!(record.speech_index(battle), 13, "battle {battle}");
        }
        for battle in 5..=10 {
            assert_eq!(record.speech_index(battle), 32, "battle {battle}");
        }
        for battle in [11, 21, u16::MAX] {
            assert_eq!(record.speech_index(battle), 37, "battle {battle}");
        }
    }

    #[test]
    fn error_names_the_rejected_index() {
        assert_eq!(
            PikeNpcError::InvalidIndex(25).to_string(),
            "Battle Pike NPC record `25` is out of range (there are 25)"
        );
    }

    /// Reads a file of the checked-out upstream tree, failing loudly when it
    /// is missing (`./init.sh` fetches it).
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_table() {
        let defines: std::collections::HashMap<String, u16> =
            upstream_file("include/constants/event_objects.h")
                .lines()
                .filter_map(|line| {
                    let mut words = line.split_whitespace();
                    (words.next()? == "#define").then_some(())?;
                    let name = words.next()?.to_owned();
                    let value = words.next()?.parse().ok()?;
                    Some((name, value))
                })
                .collect();
        let source = upstream_file("src/battle_pike.c");

        let mut graphics = Vec::new();
        let mut speeches: Vec<u8> = Vec::new();
        let mut in_table = false;
        let mut speech_rows = 0;
        let mut in_speeches = false;
        for line in source.lines().map(str::trim) {
            if line.starts_with("static const struct PikeRoomNPC sNPCTable[]") {
                in_table = true;
            } else if in_table && line == "};" {
                in_table = false;
            } else if line.starts_with("static const u16 sNPCSpeeches[]") {
                in_speeches = true;
            } else if in_speeches && line == "};" {
                in_speeches = false;
            } else if in_speeches && line.starts_with('{') && line != "{" {
                speech_rows += 1;
            } else if in_table {
                if let Some(name) = line.strip_prefix(".graphicsId = ") {
                    graphics.push(defines[name.trim_end_matches(',')]);
                } else if let Some((key, value)) = line.split_once(" = ") {
                    if key.starts_with(".speechId") {
                        speeches.push(value.trim_end_matches(',').parse().unwrap());
                    }
                }
            }
        }

        assert_eq!(graphics.len(), PIKE_NPC_COUNT);
        assert_eq!(speeches.len(), PIKE_NPC_COUNT * PIKE_NPC_SPEECHES);
        assert_eq!(speech_rows, PIKE_NPC_SPEECH_TABLE_LEN);
        for (index, record) in pike_npcs().iter().enumerate() {
            assert_eq!(record.graphics_id, graphics[index], "row {index}");
            assert_eq!(
                record.speech_ids,
                speeches[index * 3..index * 3 + 3],
                "row {index}"
            );
        }
    }
}
