//! The ten battle environments and the two things each one selects: the move
//! Nature Power calls and the type Camouflage turns the user into.
//!
//! Source: `sNaturePowerMoves` and `sEnvironmentToType`
//! (`src/battle_script_commands.c:759-771` and `:826-838`), indexed by the
//! `BATTLE_ENVIRONMENT_*` values in `include/constants/battle.h:313-322`. The
//! consumers read both tables at `gBattleEnvironment`: `Cmd_callenvironmentattack`
//! (`src/battle_script_commands.c:9108-9115`) and `Cmd_settypetoenvironment`
//! (`src/battle_script_commands.c:9831-9843`).
//!
//! Environments are numbered from `0` in upstream order and [`BattleEnvironment::new`]
//! refuses a value outside them; nothing clamps to, or defaults to,
//! [`BattleEnvironment::Plain`].
//!
//! This is data only. Deciding the current battle environment, running Nature
//! Power or Camouflage, battle backgrounds and AI scoring are not ported here.

use std::error::Error;
use std::fmt;

use crate::battle_moves::MoveId;
use crate::type_chart::Type;

/// The number of battle environments (`BATTLE_ENVIRONMENT_GRASS` to
/// `BATTLE_ENVIRONMENT_PLAIN`).
pub const BATTLE_ENVIRONMENT_COUNT: usize = 10;

/// A failed lookup of a battle environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleEnvironmentError {
    /// The value is not below [`BATTLE_ENVIRONMENT_COUNT`].
    UnknownEnvironment(u8),
}

impl fmt::Display for BattleEnvironmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEnvironment(value) => write!(
                f,
                "unknown battle environment `{value}` (there are {BATTLE_ENVIRONMENT_COUNT})"
            ),
        }
    }
}

impl Error for BattleEnvironmentError {}

/// A battle environment. The discriminants are the upstream
/// `BATTLE_ENVIRONMENT_*` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum BattleEnvironment {
    Grass,
    LongGrass,
    Sand,
    Underwater,
    Water,
    Pond,
    Mountain,
    Cave,
    Building,
    Plain,
}

impl BattleEnvironment {
    /// Every environment, in upstream order.
    pub const ALL: [Self; BATTLE_ENVIRONMENT_COUNT] = [
        Self::Grass,
        Self::LongGrass,
        Self::Sand,
        Self::Underwater,
        Self::Water,
        Self::Pond,
        Self::Mountain,
        Self::Cave,
        Self::Building,
        Self::Plain,
    ];

    /// Validates a raw `BATTLE_ENVIRONMENT_*` value.
    ///
    /// # Errors
    ///
    /// Returns [`BattleEnvironmentError::UnknownEnvironment`] when `value` is
    /// not below [`BATTLE_ENVIRONMENT_COUNT`].
    pub const fn new(value: u8) -> Result<Self, BattleEnvironmentError> {
        if (value as usize) < BATTLE_ENVIRONMENT_COUNT {
            Ok(Self::ALL[value as usize])
        } else {
            Err(BattleEnvironmentError::UnknownEnvironment(value))
        }
    }

    /// Returns the raw upstream value.
    #[must_use]
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// Returns the move Nature Power calls here (`sNaturePowerMoves`).
    #[must_use]
    pub const fn nature_power_move(self) -> MoveId {
        NATURE_POWER_MOVES[self as usize]
    }

    /// Returns the type Camouflage gives the user here (`sEnvironmentToType`).
    #[must_use]
    pub const fn camouflage_type(self) -> Type {
        ENVIRONMENT_TYPES[self as usize]
    }
}

/// `sNaturePowerMoves`, indexed by environment.
const NATURE_POWER_MOVES: [MoveId; BATTLE_ENVIRONMENT_COUNT] = [
    MoveId::STUN_SPORE,
    MoveId::RAZOR_LEAF,
    MoveId::EARTHQUAKE,
    MoveId::HYDRO_PUMP,
    MoveId::SURF,
    MoveId::BUBBLE_BEAM,
    MoveId::ROCK_SLIDE,
    MoveId::SHADOW_BALL,
    MoveId::SWIFT,
    MoveId::SWIFT,
];

/// `sEnvironmentToType`, indexed by environment.
const ENVIRONMENT_TYPES: [Type; BATTLE_ENVIRONMENT_COUNT] = [
    Type::Grass,
    Type::Grass,
    Type::Ground,
    Type::Water,
    Type::Water,
    Type::Water,
    Type::Rock,
    Type::Rock,
    Type::Normal,
    Type::Normal,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// (upstream name, `MOVE_*` value, `TYPE_*` value) per environment, read
    /// independently of the tables from `src/battle_script_commands.c:759-771`
    /// and `:826-838`, `include/constants/moves.h` and
    /// `include/constants/pokemon.h`.
    const EXPECTED: [(&str, u16, u8); BATTLE_ENVIRONMENT_COUNT] = [
        ("GRASS", 78, 12),
        ("LONG_GRASS", 75, 12),
        ("SAND", 89, 4),
        ("UNDERWATER", 56, 11),
        ("WATER", 57, 11),
        ("POND", 61, 11),
        ("MOUNTAIN", 157, 5),
        ("CAVE", 247, 5),
        ("BUILDING", 129, 0),
        ("PLAIN", 129, 0),
    ];

    #[test]
    fn every_environment_pair_is_pinned() {
        for (index, (name, move_id, type_id)) in EXPECTED.into_iter().enumerate() {
            let environment = BattleEnvironment::new(u8::try_from(index).unwrap()).unwrap();
            assert_eq!(
                environment.nature_power_move(),
                MoveId(move_id),
                "{name} Nature Power move"
            );
            assert_eq!(
                environment.camouflage_type().id(),
                type_id,
                "{name} Camouflage type"
            );
        }
    }

    #[test]
    fn named_pairs_are_pinned() {
        use BattleEnvironment::{
            Building, Cave, Grass, LongGrass, Mountain, Plain, Pond, Sand, Underwater, Water,
        };
        let expected = [
            (Grass, MoveId::STUN_SPORE, Type::Grass),
            (LongGrass, MoveId::RAZOR_LEAF, Type::Grass),
            (Sand, MoveId::EARTHQUAKE, Type::Ground),
            (Underwater, MoveId::HYDRO_PUMP, Type::Water),
            (Water, MoveId::SURF, Type::Water),
            (Pond, MoveId::BUBBLE_BEAM, Type::Water),
            (Mountain, MoveId::ROCK_SLIDE, Type::Rock),
            (Cave, MoveId::SHADOW_BALL, Type::Rock),
            (Building, MoveId::SWIFT, Type::Normal),
            (Plain, MoveId::SWIFT, Type::Normal),
        ];
        assert_eq!(expected.len(), BATTLE_ENVIRONMENT_COUNT);
        for (environment, move_id, camouflage) in expected {
            assert_eq!(environment.nature_power_move(), move_id, "{environment:?}");
            assert_eq!(environment.camouflage_type(), camouflage, "{environment:?}");
        }
    }

    #[test]
    fn environment_values_round_trip() {
        for (value, environment) in (0..).zip(BattleEnvironment::ALL) {
            assert_eq!(environment.index(), value);
            assert_eq!(BattleEnvironment::new(value), Ok(environment));
        }
    }

    #[test]
    fn an_unknown_environment_is_refused() {
        for value in [10, 11, 128, u8::MAX] {
            assert_eq!(
                BattleEnvironment::new(value),
                Err(BattleEnvironmentError::UnknownEnvironment(value))
            );
        }
    }

    #[test]
    fn errors_name_the_offending_value() {
        assert!(BattleEnvironmentError::UnknownEnvironment(255)
            .to_string()
            .contains("255"));
    }

    /// Reads a file of the pinned upstream checkout.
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

    /// The text between `start` and the next `end` after it.
    fn between<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source
            .find(start)
            .unwrap_or_else(|| panic!("`{start}` not found"))
            + start.len();
        let length = source[from..]
            .find(end)
            .unwrap_or_else(|| panic!("`{end}` not found after `{start}`"));
        &source[from..from + length]
    }

    /// The numeric value of `#define {name} <n>` in `header`.
    fn define_value(header: &str, name: &str) -> u16 {
        header
            .lines()
            .filter_map(|line| line.strip_prefix("#define "))
            .find_map(|rest| {
                let mut words = rest.split_whitespace();
                (words.next()? == name).then(|| words.next()?.parse().ok())?
            })
            .unwrap_or_else(|| panic!("no numeric `#define {name}`"))
    }

    /// Parses `[BATTLE_ENVIRONMENT_X] = VALUE` lines into (X, VALUE) pairs.
    fn parse_table(source: &str, start: &str) -> Vec<(String, String)> {
        between(source, start, "};")
            .lines()
            .filter_map(|line| {
                let line = line.trim().trim_end_matches(',');
                let (index, value) = line.split_once(']')?;
                let name = index.trim().strip_prefix("[BATTLE_ENVIRONMENT_")?;
                let value = value.trim().strip_prefix('=')?.trim();
                Some((name.to_owned(), value.to_owned()))
            })
            .collect()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn upstream_source_matches_the_tables() {
        let source = upstream_file("src/battle_script_commands.c");
        let battle = upstream_file("include/constants/battle.h");
        let moves = upstream_file("include/constants/moves.h");
        let pokemon = upstream_file("include/constants/pokemon.h");

        for (name, _, _) in EXPECTED {
            assert_eq!(
                define_value(&battle, &format!("BATTLE_ENVIRONMENT_{name}")),
                u16::from(
                    BattleEnvironment::ALL
                        [EXPECTED.iter().position(|entry| entry.0 == name).unwrap()]
                    .index()
                ),
                "{name} value"
            );
        }

        let powers = parse_table(&source, "static const u16 sNaturePowerMoves[] =\n{");
        let types = parse_table(&source, "static const u8 sEnvironmentToType[] =\n{");
        assert_eq!(powers.len(), BATTLE_ENVIRONMENT_COUNT);
        assert_eq!(types.len(), BATTLE_ENVIRONMENT_COUNT);
        for ((power, kind), environment) in powers.iter().zip(&types).zip(BattleEnvironment::ALL) {
            let expected = EXPECTED[usize::from(environment.index())].0;
            assert_eq!(power.0, expected);
            assert_eq!(kind.0, expected);
            assert_eq!(
                define_value(&moves, &power.1),
                environment.nature_power_move().0,
                "{expected} Nature Power move"
            );
            assert_eq!(
                define_value(&pokemon, &kind.1),
                u16::from(environment.camouflage_type().id()),
                "{expected} Camouflage type"
            );
        }
    }
}
