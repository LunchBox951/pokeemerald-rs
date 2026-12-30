//! Script-visible boolean flags and 16-bit variables.
//!
//! Ordinary values persist in saves; special values last only for the running
//! session. Flag id zero always reads false and ignores writes. Variable ids
//! below [`VARS_START`] are immediate values: reads return the id and writes do
//! nothing.
//!
//! Invalid ids return [`EventDataError::OutOfRange`]. The original game used
//! unchecked fixed-array offsets for these ids; this safe implementation fails
//! closed instead of reproducing an out-of-bounds access.

use assets::MapType;

/// First temporary flag id.
pub const TEMP_FLAGS_START: u16 = 0x0;
/// Last temporary flag id.
pub const TEMP_FLAGS_END: u16 = 0x1F;
/// Number of temporary flag ids.
pub const NUM_TEMP_FLAGS: u16 = TEMP_FLAGS_END - TEMP_FLAGS_START + 1;

const FLAGS_PER_BYTE: usize = u8::BITS as usize;
const DAILY_FLAGS_START: u16 = 0x920;
const DAILY_FLAGS_END: u16 = 0x95F;

/// Number of ids in ordinary flag storage.
pub const FLAGS_COUNT: u16 = DAILY_FLAGS_END + 1;

const _: () = assert!(DAILY_FLAGS_END - DAILY_FLAGS_START + 1 == 64);

/// Byte length of packed ordinary flag storage.
pub const NUM_FLAG_BYTES: usize = (FLAGS_COUNT as usize).div_ceil(FLAGS_PER_BYTE);

/// First session-only flag id.
pub const SPECIAL_FLAGS_START: u16 = 0x4000;
/// Last session-only flag id.
pub const SPECIAL_FLAGS_END: u16 = SPECIAL_FLAGS_START + 0x7F;
/// Number of session-only flag ids.
pub const NUM_SPECIAL_FLAGS: u16 = SPECIAL_FLAGS_END - SPECIAL_FLAGS_START + 1;

const SPECIAL_FLAGS_BYTES: usize = (NUM_SPECIAL_FLAGS as usize).div_ceil(FLAGS_PER_BYTE);

const SYSTEM_FLAGS: u16 = 0x860;
const FLAG_NURSE_UNION_ROOM_REMINDER: u16 = SYSTEM_FLAGS + 0x20;
const FLAG_SYS_USE_FLASH: u16 = SYSTEM_FLAGS + 0x28;
const FLAG_SYS_USE_STRENGTH: u16 = SYSTEM_FLAGS + 0x29;
const FLAG_SYS_CYCLING_ROAD: u16 = SYSTEM_FLAGS + 0x2B;
const FLAG_SYS_SAFARI_MODE: u16 = SYSTEM_FLAGS + 0x2C;
const FLAG_SYS_CRUISE_MODE: u16 = SYSTEM_FLAGS + 0x2D;
/// Set by the White Flute (`ItemUseOutOfBattle_BlackWhiteFlute`, `src/item_use.c:877-890`) while
/// its wild encounter rate increase is active.
pub const FLAG_SYS_ENC_UP_ITEM: u16 = SYSTEM_FLAGS + 0x4D;
/// Set by the Black Flute (`src/item_use.c:877-890`) while its wild encounter rate decrease is
/// active.
pub const FLAG_SYS_ENC_DOWN_ITEM: u16 = SYSTEM_FLAGS + 0x4E;
/// Set once the Regice perimeter puzzle is solved (`FLAG_SYS_BRAILLE_REGICE_COMPLETED`,
/// `include/constants/flags.h:1443`).
pub const FLAG_SYS_BRAILLE_REGICE_COMPLETED: u16 = SYSTEM_FLAGS + 0x51;
const FLAG_SYS_CTRL_OBJ_DELETE: u16 = SYSTEM_FLAGS + 0x61;

/// Set when the player reads the Island Cave braille message and starts the Regice puzzle
/// (`FLAG_TEMP_REGICE_PUZZLE_STARTED` is `FLAG_TEMP_2`, `include/constants/flags.h:1656`).
pub const FLAG_TEMP_REGICE_PUZZLE_STARTED: u16 = TEMP_FLAGS_START + 2;
/// Set when the player steps off the Regice puzzle path (`FLAG_TEMP_REGICE_PUZZLE_FAILED` is
/// `FLAG_TEMP_3`, `include/constants/flags.h:1657`).
pub const FLAG_TEMP_REGICE_PUZZLE_FAILED: u16 = TEMP_FLAGS_START + 3;

/// First ordinary variable id.
pub const VARS_START: u16 = 0x4000;
/// Last ordinary variable id.
pub const VARS_END: u16 = 0x40FF;
/// Number of ordinary variable ids.
pub const VARS_COUNT: usize = (VARS_END - VARS_START + 1) as usize;

/// First temporary variable id.
pub const TEMP_VARS_START: u16 = VARS_START;
/// Last temporary variable id.
pub const TEMP_VARS_END: u16 = TEMP_VARS_START + 0xF;
/// Number of temporary variable ids.
pub const NUM_TEMP_VARS: u16 = TEMP_VARS_END - TEMP_VARS_START + 1;

/// First session-only variable id.
pub const SPECIAL_VARS_START: u16 = 0x8000;
/// Last session-only variable id.
pub const SPECIAL_VARS_END: u16 = 0x8015;
/// Number of session-only variable ids.
pub const NUM_SPECIAL_VARS: u16 = SPECIAL_VARS_END - SPECIAL_VARS_START + 1;

/// Remaining Repel steps (`VAR_REPEL_STEP_COUNT`, `include/constants/vars.h:51`). The
/// ordinary variable is saved with the rest of `SaveBlock1`; nonzero means a Repel is active.
pub const VAR_REPEL_STEP_COUNT: u16 = 0x4021;
/// Regice puzzle path bits 0-15 (`VAR_REGICE_STEPS_1`, `include/constants/vars.h:79`).
pub const VAR_REGICE_STEPS_1: u16 = 0x403B;
/// Regice puzzle path bits 16-31 (`VAR_REGICE_STEPS_2`, `include/constants/vars.h:80`).
pub const VAR_REGICE_STEPS_2: u16 = 0x403C;
/// Regice puzzle path bits 32-35 (`VAR_REGICE_STEPS_3`, `include/constants/vars.h:81`).
pub const VAR_REGICE_STEPS_3: u16 = 0x403D;
/// Steps taken on the S.S. Tidal cruise (`VAR_CRUISE_STEP_COUNT`, `include/constants/vars.h:94`).
pub const VAR_CRUISE_STEP_COUNT: u16 = 0x404A;
/// Cruise step count at which the cruise is over (`SS_TIDAL_MAX_STEPS`,
/// `include/constants/field_specials.h:27`).
pub const SS_TIDAL_MAX_STEPS: u16 = 205;
/// Set after defeating Wally outside Mauville Gym; arms the first `PokéNav` call
/// (`FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL`, `include/constants/flags.h:158`).
pub const FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL: u16 = 0x88;
/// Steps counted toward Wally's first `PokéNav` call (`VAR_WALLY_CALL_STEP_COUNTER`,
/// `include/constants/vars.h:262`).
pub const VAR_WALLY_CALL_STEP_COUNTER: u16 = 0x40F2;
/// Step count at which Wally's call is due (the literal in `ShouldDoWallyCall`,
/// `src/field_specials.c:363`).
pub const WALLY_CALL_STEP_THRESHOLD: u16 = 250;
/// Set after defeating Winona; arms Scott's Fortree Gym call
/// (`FLAG_SCOTT_CALL_FORTREE_GYM`, `include/constants/flags.h:160`).
pub const FLAG_SCOTT_CALL_FORTREE_GYM: u16 = 0x8A;
/// Steps counted toward Scott's Fortree Gym call (`VAR_SCOTT_FORTREE_CALL_STEP_COUNTER`,
/// `include/constants/vars.h:263`).
pub const VAR_SCOTT_FORTREE_CALL_STEP_COUNTER: u16 = 0x40F3;
/// Step count at which Scott's Fortree Gym call is due (the literal in
/// `ShouldDoScottFortreeCall`, `src/field_specials.c:388`).
pub const SCOTT_FORTREE_CALL_STEP_THRESHOLD: u16 = 10;
/// Arms Scott's Battle Frontier call (`FLAG_SCOTT_CALL_BATTLE_FRONTIER`,
/// `include/constants/flags.h:134`).
pub const FLAG_SCOTT_CALL_BATTLE_FRONTIER: u16 = 0x72;
/// Steps counted toward Scott's Battle Frontier call (`VAR_SCOTT_BF_CALL_STEP_COUNTER`,
/// `include/constants/vars.h:265`).
pub const VAR_SCOTT_BF_CALL_STEP_COUNTER: u16 = 0x40F5;
/// Step count at which Scott's Battle Frontier call is due (the literal in
/// `ShouldDoScottBattleFrontierCall`, `src/field_specials.c:413`).
pub const SCOTT_BF_CALL_STEP_THRESHOLD: u16 = 10;
/// Set after defeating Brawly; arms Roxanne's first call
/// (`FLAG_ENABLE_ROXANNE_FIRST_CALL`, `include/constants/flags.h:150`).
pub const FLAG_ENABLE_ROXANNE_FIRST_CALL: u16 = 0x80;
/// Steps counted toward Roxanne's first call (`VAR_ROXANNE_CALL_STEP_COUNTER`,
/// `include/constants/vars.h:264`).
pub const VAR_ROXANNE_CALL_STEP_COUNTER: u16 = 0x40F4;
/// Step count at which Roxanne's call is due (the literal in `ShouldDoRoxanneCall`,
/// `src/field_specials.c:438`).
pub const ROXANNE_CALL_STEP_THRESHOLD: u16 = 250;
/// Set when Team Magma is defeated at the Space Center; arms the rival's Rayquaza
/// call (`FLAG_DEFEATED_MAGMA_SPACE_CENTER`, `include/constants/flags.h:137`).
pub const FLAG_DEFEATED_MAGMA_SPACE_CENTER: u16 = 0x75;
/// Steps counted toward the rival's Rayquaza call (`VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER`,
/// `include/constants/vars.h:266`).
pub const VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER: u16 = 0x40F6;
/// Step count at which the rival's Rayquaza call is due (the literal in
/// `ShouldDoRivalRayquazaCall`, `src/field_specials.c:463`).
pub const RIVAL_RAYQUAZA_CALL_STEP_THRESHOLD: u16 = 250;
/// Local day recorded when the Pacifidlog house gave its weekly TM
/// (`VAR_PACIFIDLOG_TM_RECEIVED_DAY`, `include/constants/vars.h:214`).
const VAR_PACIFIDLOG_TM_RECEIVED_DAY: u16 = 0x40C2;
/// Days that must pass before the Pacifidlog house gives another TM
/// (the literal `7` in `GetDaysUntilPacifidlogTMAvailable`, `src/field_specials.c:1558-1563`).
const PACIFIDLOG_TM_COOLDOWN_DAYS: u16 = 7;
/// Wait reported when the local day count is negative (`src/field_specials.c:1560-1561`).
const PACIFIDLOG_TM_NEGATIVE_DAY_WAIT: u16 = 8;

/// What one counted step did to the Repel counter ([`EventData::count_down_repel`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepelStep {
    /// The counter was already zero and stays zero.
    Inactive,
    /// The counter dropped and is still nonzero.
    Counting,
    /// The counter dropped from one to zero: the Repel just ran out.
    WoreOff,
}

const VAR_ABNORMAL_WEATHER_LOCATION: u16 = 0x4037;
const VAR_SHOULD_END_ABNORMAL_WEATHER: u16 = 0x4039;
const ABNORMAL_WEATHER_NONE: u16 = 0;

/// Errors from flag and variable access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventDataError {
    /// The id is outside the ordinary and session-only ranges.
    OutOfRange(u16),
}

impl std::fmt::Display for EventDataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfRange(id) => write!(f, "id {id:#06x} is out of range"),
        }
    }
}

impl std::error::Error for EventDataError {}

enum FlagLocation {
    Null,
    Ordinary { byte: usize, bit: usize },
    Special { byte: usize, bit: usize },
}

fn classify_flag(id: u16) -> Result<FlagLocation, EventDataError> {
    if id == 0 {
        Ok(FlagLocation::Null)
    } else if id < FLAGS_COUNT {
        let idx = usize::from(id);
        Ok(FlagLocation::Ordinary {
            byte: idx / FLAGS_PER_BYTE,
            bit: idx % FLAGS_PER_BYTE,
        })
    } else if (SPECIAL_FLAGS_START..=SPECIAL_FLAGS_END).contains(&id) {
        let idx = usize::from(id - SPECIAL_FLAGS_START);
        Ok(FlagLocation::Special {
            byte: idx / FLAGS_PER_BYTE,
            bit: idx % FLAGS_PER_BYTE,
        })
    } else {
        Err(EventDataError::OutOfRange(id))
    }
}

/// Owned ordinary and session-only event flags and variables.
#[derive(Debug, Clone)]
pub struct EventData {
    flags: [u8; NUM_FLAG_BYTES],
    special_flags: [u8; SPECIAL_FLAGS_BYTES],
    vars: [u16; VARS_COUNT],
    special_vars: [u16; NUM_SPECIAL_VARS as usize],
}

impl Default for EventData {
    fn default() -> Self {
        Self::new()
    }
}

impl EventData {
    /// Counts [`VAR_REPEL_STEP_COUNT`] down by one counted step (`UpdateRepelCounter`,
    /// `src/wild_encounter.c:850-872`): a nonzero counter drops by one and a zero counter is left
    /// alone. Draws nothing from the RNG. The caller owns the map exemptions and the expiry
    /// message.
    pub fn count_down_repel(&mut self) -> RepelStep {
        // An ordinary variable id, so neither access can fail.
        let steps = self.var_get(VAR_REPEL_STEP_COUNT).unwrap_or(0);
        let Some(remaining) = steps.checked_sub(1) else {
            return RepelStep::Inactive;
        };
        let _ = self.var_set(VAR_REPEL_STEP_COUNT, remaining);
        if remaining == 0 {
            RepelStep::WoreOff
        } else {
            RepelStep::Counting
        }
    }

    /// Creates event data with every flag clear and every variable zero.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            flags: [0; NUM_FLAG_BYTES],
            special_flags: [0; SPECIAL_FLAGS_BYTES],
            vars: [0; VARS_COUNT],
            special_vars: [0; NUM_SPECIAL_VARS as usize],
        }
    }

    /// Returns ordinary flags in their save-file byte layout.
    #[must_use]
    pub const fn flag_bytes(&self) -> &[u8; NUM_FLAG_BYTES] {
        &self.flags
    }

    /// Returns ordinary variables in their save-file word layout.
    #[must_use]
    pub const fn vars_raw(&self) -> &[u16; VARS_COUNT] {
        &self.vars
    }

    /// Restores saved ordinary values with session-only values cleared.
    #[must_use]
    pub const fn from_saved_state(flags: [u8; NUM_FLAG_BYTES], vars: [u16; VARS_COUNT]) -> Self {
        Self {
            flags,
            special_flags: [0; SPECIAL_FLAGS_BYTES],
            vars,
            special_vars: [0; NUM_SPECIAL_VARS as usize],
        }
    }

    /// Reads a flag. Id zero always returns `false`.
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] for an unsupported id.
    pub fn flag_get(&self, id: u16) -> Result<bool, EventDataError> {
        Ok(match classify_flag(id)? {
            FlagLocation::Null => false,
            FlagLocation::Ordinary { byte, bit } => (self.flags[byte] >> bit) & 1 != 0,
            FlagLocation::Special { byte, bit } => (self.special_flags[byte] >> bit) & 1 != 0,
        })
    }

    /// Sets a flag. Id zero is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] for an unsupported id.
    pub fn flag_set(&mut self, id: u16) -> Result<(), EventDataError> {
        match classify_flag(id)? {
            FlagLocation::Null => {}
            FlagLocation::Ordinary { byte, bit } => self.flags[byte] |= 1 << bit,
            FlagLocation::Special { byte, bit } => self.special_flags[byte] |= 1 << bit,
        }
        Ok(())
    }

    /// Clears a flag. Id zero is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] for an unsupported id.
    pub fn flag_clear(&mut self, id: u16) -> Result<(), EventDataError> {
        match classify_flag(id)? {
            FlagLocation::Null => {}
            FlagLocation::Ordinary { byte, bit } => self.flags[byte] &= !(1 << bit),
            FlagLocation::Special { byte, bit } => self.special_flags[byte] &= !(1 << bit),
        }
        Ok(())
    }

    fn clear_known_ordinary_flag(&mut self, id: u16) {
        debug_assert!(
            id != 0 && id < FLAGS_COUNT,
            "id {id} must be an ordinary flag id"
        );
        let idx = usize::from(id);
        self.flags[idx / FLAGS_PER_BYTE] &= !(1 << (idx % FLAGS_PER_BYTE));
    }

    /// Reads a variable, or returns an immediate id below [`VARS_START`].
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] for an unsupported id.
    pub fn var_get(&self, id: u16) -> Result<u16, EventDataError> {
        if id < VARS_START {
            Ok(id)
        } else if id <= VARS_END {
            Ok(self.vars[usize::from(id - VARS_START)])
        } else if (SPECIAL_VARS_START..=SPECIAL_VARS_END).contains(&id) {
            Ok(self.special_vars[usize::from(id - SPECIAL_VARS_START)])
        } else {
            Err(EventDataError::OutOfRange(id))
        }
    }

    /// Writes a variable. Immediate ids below [`VARS_START`] are ignored.
    ///
    /// # Errors
    ///
    /// Returns [`EventDataError::OutOfRange`] for an unsupported id.
    pub fn var_set(&mut self, id: u16, value: u16) -> Result<(), EventDataError> {
        if id < VARS_START {
            Ok(())
        } else if id <= VARS_END {
            self.vars[usize::from(id - VARS_START)] = value;
            Ok(())
        } else if (SPECIAL_VARS_START..=SPECIAL_VARS_END).contains(&id) {
            self.special_vars[usize::from(id - SPECIAL_VARS_START)] = value;
            Ok(())
        } else {
            Err(EventDataError::OutOfRange(id))
        }
    }

    /// Adds `delta` to the cruise step count while the cruise flag is set and
    /// returns whether the count has reached [`SS_TIDAL_MAX_STEPS`]
    /// (`CountSSTidalStep`, `src/field_specials.c:288-294`).
    ///
    /// The count wraps as a `u16`. With the flag clear nothing changes and the
    /// result is `false`.
    pub fn count_ss_tidal_step(&mut self, delta: u16) -> bool {
        let flag = usize::from(FLAG_SYS_CRUISE_MODE);
        if (self.flags[flag / FLAGS_PER_BYTE] >> (flag % FLAGS_PER_BYTE)) & 1 == 0 {
            return false;
        }
        let count = &mut self.vars[usize::from(VAR_CRUISE_STEP_COUNT - VARS_START)];
        *count = count.wrapping_add(delta);
        *count >= SS_TIDAL_MAX_STEPS
    }

    /// Counts one step toward Wally's first `PokéNav` call and reports whether
    /// the call is due (`ShouldDoWallyCall`, `src/field_specials.c:353-376`).
    ///
    /// Nothing counts unless [`FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL`] is set and
    /// `map_type` is a town, city, route or ocean route. Then
    /// [`VAR_WALLY_CALL_STEP_COUNTER`] is incremented first, wrapping as a
    /// `u16`, and the result is whether it has reached
    /// [`WALLY_CALL_STEP_THRESHOLD`]. Otherwise the result is `false`. The
    /// caller owns dispatching the call script and clearing the flag.
    pub fn should_do_wally_call(&mut self, map_type: MapType) -> bool {
        self.step_call_due(
            FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL,
            VAR_WALLY_CALL_STEP_COUNTER,
            WALLY_CALL_STEP_THRESHOLD,
            map_type,
        )
    }

    /// Counts one step toward Scott's Fortree Gym call and reports whether the
    /// call is due (`ShouldDoScottFortreeCall`, `src/field_specials.c:378-401`).
    ///
    /// Same shape as [`Self::should_do_wally_call`], over
    /// [`FLAG_SCOTT_CALL_FORTREE_GYM`], [`VAR_SCOTT_FORTREE_CALL_STEP_COUNTER`]
    /// and [`SCOTT_FORTREE_CALL_STEP_THRESHOLD`].
    pub fn should_do_scott_fortree_call(&mut self, map_type: MapType) -> bool {
        self.step_call_due(
            FLAG_SCOTT_CALL_FORTREE_GYM,
            VAR_SCOTT_FORTREE_CALL_STEP_COUNTER,
            SCOTT_FORTREE_CALL_STEP_THRESHOLD,
            map_type,
        )
    }

    /// Counts one step toward Scott's Battle Frontier call and reports whether
    /// the call is due (`ShouldDoScottBattleFrontierCall`,
    /// `src/field_specials.c:403-426`).
    ///
    /// Same shape as [`Self::should_do_wally_call`], over
    /// [`FLAG_SCOTT_CALL_BATTLE_FRONTIER`], [`VAR_SCOTT_BF_CALL_STEP_COUNTER`]
    /// and [`SCOTT_BF_CALL_STEP_THRESHOLD`].
    pub fn should_do_scott_battle_frontier_call(&mut self, map_type: MapType) -> bool {
        self.step_call_due(
            FLAG_SCOTT_CALL_BATTLE_FRONTIER,
            VAR_SCOTT_BF_CALL_STEP_COUNTER,
            SCOTT_BF_CALL_STEP_THRESHOLD,
            map_type,
        )
    }

    /// Counts one step toward Roxanne's first call and reports whether the call
    /// is due (`ShouldDoRoxanneCall`, `src/field_specials.c:428-451`).
    ///
    /// Same shape as [`Self::should_do_wally_call`], over
    /// [`FLAG_ENABLE_ROXANNE_FIRST_CALL`], [`VAR_ROXANNE_CALL_STEP_COUNTER`]
    /// and [`ROXANNE_CALL_STEP_THRESHOLD`].
    pub fn should_do_roxanne_call(&mut self, map_type: MapType) -> bool {
        self.step_call_due(
            FLAG_ENABLE_ROXANNE_FIRST_CALL,
            VAR_ROXANNE_CALL_STEP_COUNTER,
            ROXANNE_CALL_STEP_THRESHOLD,
            map_type,
        )
    }

    /// Counts one step toward the rival's Rayquaza call and reports whether the
    /// call is due (`ShouldDoRivalRayquazaCall`, `src/field_specials.c:453-476`).
    ///
    /// Same shape as [`Self::should_do_wally_call`], over
    /// [`FLAG_DEFEATED_MAGMA_SPACE_CENTER`],
    /// [`VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER`] and
    /// [`RIVAL_RAYQUAZA_CALL_STEP_THRESHOLD`].
    pub fn should_do_rival_rayquaza_call(&mut self, map_type: MapType) -> bool {
        self.step_call_due(
            FLAG_DEFEATED_MAGMA_SPACE_CENTER,
            VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER,
            RIVAL_RAYQUAZA_CALL_STEP_THRESHOLD,
            map_type,
        )
    }

    /// Shared body of `ShouldDoWallyCall` and the four predicates after it
    /// (`src/field_specials.c:353-476`).
    fn step_call_due(&mut self, flag: u16, var: u16, threshold: u16, map_type: MapType) -> bool {
        let flag = usize::from(flag);
        if (self.flags[flag / FLAGS_PER_BYTE] >> (flag % FLAGS_PER_BYTE)) & 1 == 0 {
            return false;
        }
        if !matches!(
            map_type,
            MapType::Town | MapType::City | MapType::Route | MapType::OceanRoute
        ) {
            return false;
        }
        let count = &mut self.vars[usize::from(var - VARS_START)];
        *count = count.wrapping_add(1);
        *count >= threshold
    }

    /// Days until the Pacifidlog house gives another TM, given the local day
    /// count `local_days` (`GetDaysUntilPacifidlogTMAvailable`,
    /// `src/field_specials.c:1555-1564`).
    ///
    /// Zero once seven days have passed, eight for a negative `local_days`,
    /// otherwise the remaining days; the two special cases never overlap. The
    /// difference is signed, as in C's promoted `int` arithmetic, so a recorded
    /// day ahead of `local_days` is not clamped: the result exceeds seven, and
    /// past `u16::MAX` it wraps as the `u16` return does upstream.
    #[must_use]
    pub fn days_until_pacifidlog_tm_available(&self, local_days: i16) -> u16 {
        let received_day = self.vars[usize::from(VAR_PACIFIDLOG_TM_RECEIVED_DAY - VARS_START)];
        let cooldown_over = i32::from(local_days) - i32::from(received_day)
            >= i32::from(PACIFIDLOG_TM_COOLDOWN_DAYS);
        match (cooldown_over, local_days < 0) {
            (true, _) => 0,
            (false, true) => PACIFIDLOG_TM_NEGATIVE_DAY_WAIT,
            (false, false) => PACIFIDLOG_TM_COOLDOWN_DAYS
                .wrapping_add(received_day)
                .wrapping_sub(local_days.cast_unsigned()),
        }
    }

    /// Records `local_days` as the day the Pacifidlog TM was received and
    /// returns the stored value (`SetPacifidlogTMReceivedDay`,
    /// `src/field_specials.c:1566-1570`).
    ///
    /// A negative `local_days` is stored as its two's-complement `u16`, as the
    /// `s16` to `u16` assignment does upstream, and is not normalised.
    pub fn set_pacifidlog_tm_received_day(&mut self, local_days: i16) -> u16 {
        let stored = local_days.cast_unsigned();
        self.vars[usize::from(VAR_PACIFIDLOG_TM_RECEIVED_DAY - VARS_START)] = stored;
        stored
    }

    /// Clears per-map temporary values and related system flags.
    ///
    /// All other values remain unchanged.
    pub fn clear_temp_field_event_data(&mut self) {
        let first_temp_flag_byte = usize::from(TEMP_FLAGS_START) / FLAGS_PER_BYTE;
        let last_temp_flag_byte = usize::from(TEMP_FLAGS_END) / FLAGS_PER_BYTE;
        self.flags[first_temp_flag_byte..=last_temp_flag_byte].fill(0);

        let first_temp_var = usize::from(TEMP_VARS_START - VARS_START);
        let last_temp_var = usize::from(TEMP_VARS_END - VARS_START);
        self.vars[first_temp_var..=last_temp_var].fill(0);

        self.clear_known_ordinary_flag(FLAG_SYS_ENC_UP_ITEM);
        self.clear_known_ordinary_flag(FLAG_SYS_ENC_DOWN_ITEM);
        self.clear_known_ordinary_flag(FLAG_SYS_USE_STRENGTH);
        self.clear_known_ordinary_flag(FLAG_SYS_CTRL_OBJ_DELETE);
        self.clear_known_ordinary_flag(FLAG_NURSE_UNION_ROOM_REMINDER);
    }

    /// Clears the persistent field-mode flags and, if pending, ends the
    /// abnormal weather a white-out must not let survive into the next save
    /// (`Overworld_ResetStateAfterWhiteOut`, `src/overworld.c:399-413`).
    ///
    /// All other values remain unchanged.
    pub fn clear_white_out_state(&mut self) {
        for flag in [
            FLAG_SYS_CYCLING_ROAD,
            FLAG_SYS_CRUISE_MODE,
            FLAG_SYS_SAFARI_MODE,
            FLAG_SYS_USE_STRENGTH,
            FLAG_SYS_USE_FLASH,
        ] {
            self.clear_known_ordinary_flag(flag);
        }

        // A Kyogre/Groudon defeat that already maxed the step counter ends
        // the abnormal weather rather than leaving it pending forever.
        let should_end = usize::from(VAR_SHOULD_END_ABNORMAL_WEATHER - VARS_START);
        if self.vars[should_end] == 1 {
            self.vars[should_end] = 0;
            self.vars[usize::from(VAR_ABNORMAL_WEATHER_LOCATION - VARS_START)] =
                ABNORMAL_WEATHER_NONE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_space_constants_match_upstream_headers() {
        assert_eq!(FLAGS_COUNT, 0x0960);
        assert_eq!(NUM_FLAG_BYTES, 300);
        assert_eq!(DAILY_FLAGS_END - DAILY_FLAGS_START + 1, 64);
        assert_eq!(SPECIAL_FLAGS_START, 0x4000);
        assert_eq!(SPECIAL_FLAGS_END, 0x407F);
        assert_eq!(NUM_SPECIAL_FLAGS, 128);
        assert_eq!(NUM_TEMP_FLAGS, 32);

        assert_eq!(VARS_START, 0x4000);
        assert_eq!(VARS_END, 0x40FF);
        assert_eq!(VARS_COUNT, 256);
        assert_eq!(TEMP_VARS_START, 0x4000);
        assert_eq!(TEMP_VARS_END, 0x400F);
        assert_eq!(NUM_TEMP_VARS, 16);
        assert_eq!(SPECIAL_VARS_START, 0x8000);
        assert_eq!(SPECIAL_VARS_END, 0x8015);
        assert_eq!(NUM_SPECIAL_VARS, 22);
    }

    #[test]
    fn repel_step_count_is_an_ordinary_variable_that_survives_temporary_clearing() {
        assert_eq!(VAR_REPEL_STEP_COUNT, 0x4021);
        assert!((VARS_START..=VARS_END).contains(&VAR_REPEL_STEP_COUNT));
        const { assert!(VAR_REPEL_STEP_COUNT > TEMP_VARS_END) };
        let mut data = EventData::default();
        data.var_set(VAR_REPEL_STEP_COUNT, 37).unwrap();
        data.clear_temp_field_event_data();
        assert_eq!(data.var_get(VAR_REPEL_STEP_COUNT), Ok(37));
    }

    #[test]
    fn the_repel_counter_counts_down_to_zero_and_reports_only_the_last_step() {
        let mut data = EventData::new();
        data.var_set(VAR_REPEL_STEP_COUNT, 3).unwrap();
        for (expected, left) in [
            (RepelStep::Counting, 2),
            (RepelStep::Counting, 1),
            (RepelStep::WoreOff, 0),
        ] {
            assert_eq!(data.count_down_repel(), expected);
            assert_eq!(data.var_get(VAR_REPEL_STEP_COUNT), Ok(left));
        }
    }

    #[test]
    fn a_zero_repel_counter_stays_zero_and_changes_nothing_else() {
        let mut data = EventData::new();
        data.var_set(VAR_REPEL_STEP_COUNT + 1, 9).unwrap();
        assert_eq!(data.count_down_repel(), RepelStep::Inactive);
        assert_eq!(data.var_get(VAR_REPEL_STEP_COUNT), Ok(0));
        assert_eq!(data.var_get(VAR_REPEL_STEP_COUNT + 1), Ok(9));
    }

    #[test]
    fn a_repel_counter_of_one_expires_on_the_first_step() {
        let mut data = EventData::new();
        data.var_set(VAR_REPEL_STEP_COUNT, 1).unwrap();
        assert_eq!(data.count_down_repel(), RepelStep::WoreOff);
        assert_eq!(data.count_down_repel(), RepelStep::Inactive);
    }

    #[test]
    fn fresh_store_has_every_flag_clear_and_every_var_zero() {
        let data = EventData::new();
        assert_eq!(data.flag_get(1), Ok(false));
        assert_eq!(data.flag_get(FLAGS_COUNT - 1), Ok(false));
        assert_eq!(data.flag_get(SPECIAL_FLAGS_START), Ok(false));
        assert_eq!(data.flag_get(SPECIAL_FLAGS_END), Ok(false));
        assert_eq!(data.var_get(VARS_START), Ok(0));
        assert_eq!(data.var_get(VARS_END), Ok(0));
    }

    #[test]
    fn default_matches_new() {
        let data = EventData::default();
        assert_eq!(data.flag_get(1), Ok(false));
        assert_eq!(data.var_get(VARS_START), Ok(0));
    }

    #[test]
    fn flag_round_trips_through_set_and_clear() {
        let mut data = EventData::new();
        let id = 100;
        assert_eq!(data.flag_get(id), Ok(false));
        data.flag_set(id).unwrap();
        assert_eq!(data.flag_get(id), Ok(true));
        data.flag_clear(id).unwrap();
        assert_eq!(data.flag_get(id), Ok(false));
    }

    #[test]
    fn flag_bit_packing_does_not_disturb_neighboring_bits() {
        let first_flag_in_second_byte = 8;
        let last_flag_in_first_byte = first_flag_in_second_byte - 1;
        let preceding_flag = last_flag_in_first_byte - 1;
        let mut data = EventData::new();
        data.flag_set(last_flag_in_first_byte).unwrap();
        assert_eq!(data.flag_get(last_flag_in_first_byte), Ok(true));
        assert_eq!(data.flag_get(first_flag_in_second_byte), Ok(false));
        assert_eq!(data.flag_get(preceding_flag), Ok(false));

        data.flag_set(first_flag_in_second_byte).unwrap();
        assert_eq!(
            data.flag_get(last_flag_in_first_byte),
            Ok(true),
            "setting the next byte must not clear the previous byte"
        );
        assert_eq!(data.flag_get(first_flag_in_second_byte), Ok(true));

        data.flag_clear(last_flag_in_first_byte).unwrap();
        assert_eq!(data.flag_get(last_flag_in_first_byte), Ok(false));
        assert_eq!(
            data.flag_get(first_flag_in_second_byte),
            Ok(true),
            "clearing the previous byte must not clear the next byte"
        );
    }

    #[test]
    fn flag_first_and_last_ordinary_ids_round_trip() {
        let mut data = EventData::new();
        data.flag_set(1).unwrap();
        data.flag_set(FLAGS_COUNT - 1).unwrap();
        assert_eq!(data.flag_get(1), Ok(true));
        assert_eq!(data.flag_get(FLAGS_COUNT - 1), Ok(true));
    }

    #[test]
    fn flag_id_zero_is_tolerated_as_a_permanent_no_op() {
        let mut data = EventData::new();
        assert_eq!(data.flag_get(0), Ok(false));
        assert_eq!(data.flag_set(0), Ok(()));
        assert_eq!(data.flag_get(0), Ok(false));
        assert_eq!(data.flag_clear(0), Ok(()));
    }

    #[test]
    fn flag_special_range_first_and_last_ids_round_trip() {
        let mut data = EventData::new();
        data.flag_set(SPECIAL_FLAGS_START).unwrap();
        data.flag_set(SPECIAL_FLAGS_END).unwrap();
        assert_eq!(data.flag_get(SPECIAL_FLAGS_START), Ok(true));
        assert_eq!(data.flag_get(SPECIAL_FLAGS_END), Ok(true));
        assert_eq!(data.flag_get(1), Ok(false));
    }

    #[test]
    fn flag_gap_between_ordinary_and_special_is_out_of_range() {
        let data = EventData::new();
        assert_eq!(
            data.flag_get(FLAGS_COUNT),
            Err(EventDataError::OutOfRange(FLAGS_COUNT))
        );
        assert_eq!(
            data.flag_get(SPECIAL_FLAGS_START - 1),
            Err(EventDataError::OutOfRange(SPECIAL_FLAGS_START - 1))
        );
    }

    #[test]
    fn flag_past_special_range_is_out_of_range() {
        let mut data = EventData::new();
        assert_eq!(
            data.flag_get(SPECIAL_FLAGS_END + 1),
            Err(EventDataError::OutOfRange(SPECIAL_FLAGS_END + 1))
        );
        assert_eq!(
            data.flag_set(u16::MAX),
            Err(EventDataError::OutOfRange(u16::MAX))
        );
    }

    #[test]
    fn var_round_trips_through_set() {
        let mut data = EventData::new();
        data.var_set(VARS_START, 42).unwrap();
        assert_eq!(data.var_get(VARS_START), Ok(42));
        data.var_set(VARS_END, 0xBEEF).unwrap();
        assert_eq!(data.var_get(VARS_END), Ok(0xBEEF));
        assert_eq!(data.var_get(VARS_START), Ok(42));
    }

    #[test]
    fn var_id_below_vars_start_is_an_immediate_passthrough() {
        let mut data = EventData::new();
        assert_eq!(data.var_get(0), Ok(0));
        assert_eq!(data.var_get(0x1234), Ok(0x1234));
        assert_eq!(data.var_set(0x1234, 0xFFFF), Ok(()));
        assert_eq!(data.var_get(0x1234), Ok(0x1234));
    }

    #[test]
    fn var_special_range_round_trips_through_set() {
        let mut data = EventData::new();
        assert_eq!(data.var_get(SPECIAL_VARS_START), Ok(0));
        assert_eq!(data.var_get(SPECIAL_VARS_END), Ok(0));
        data.var_set(SPECIAL_VARS_START, 42).unwrap();
        data.var_set(SPECIAL_VARS_END, 0xBEEF).unwrap();
        assert_eq!(data.var_get(SPECIAL_VARS_START), Ok(42));
        assert_eq!(data.var_get(SPECIAL_VARS_END), Ok(0xBEEF));
        assert_eq!(data.var_get(VARS_START), Ok(0));
    }

    #[test]
    fn var_gap_between_ordinary_and_special_is_out_of_range() {
        let data = EventData::new();
        assert_eq!(
            data.var_get(VARS_END + 1),
            Err(EventDataError::OutOfRange(VARS_END + 1))
        );
        assert_eq!(
            data.var_get(SPECIAL_VARS_START - 1),
            Err(EventDataError::OutOfRange(SPECIAL_VARS_START - 1))
        );
    }

    #[test]
    fn var_past_special_range_is_out_of_range() {
        let data = EventData::new();
        assert_eq!(
            data.var_get(SPECIAL_VARS_END + 1),
            Err(EventDataError::OutOfRange(SPECIAL_VARS_END + 1))
        );
        assert_eq!(
            data.var_get(u16::MAX),
            Err(EventDataError::OutOfRange(u16::MAX))
        );
    }

    #[test]
    fn clear_temp_field_event_data_clears_only_temp_state_and_named_system_flags() {
        let mut data = EventData::new();

        let first_stored_temp_flag = TEMP_FLAGS_START + 1;
        data.flag_set(first_stored_temp_flag).unwrap();
        data.flag_set(TEMP_FLAGS_END).unwrap();
        data.var_set(TEMP_VARS_START, 7).unwrap();
        data.var_set(TEMP_VARS_END, 9).unwrap();

        data.flag_set(FLAG_SYS_ENC_UP_ITEM).unwrap();
        data.flag_set(FLAG_SYS_ENC_DOWN_ITEM).unwrap();
        data.flag_set(FLAG_SYS_USE_STRENGTH).unwrap();
        data.flag_set(FLAG_SYS_CTRL_OBJ_DELETE).unwrap();
        data.flag_set(FLAG_NURSE_UNION_ROOM_REMINDER).unwrap();

        let outside_flag = TEMP_FLAGS_END + 1;
        let outside_var = TEMP_VARS_END + 1;
        data.flag_set(outside_flag).unwrap();
        data.var_set(outside_var, 123).unwrap();

        data.clear_temp_field_event_data();

        assert_eq!(data.flag_get(first_stored_temp_flag), Ok(false));
        assert_eq!(data.flag_get(TEMP_FLAGS_END), Ok(false));
        assert_eq!(data.var_get(TEMP_VARS_START), Ok(0));
        assert_eq!(data.var_get(TEMP_VARS_END), Ok(0));
        assert_eq!(data.flag_get(FLAG_SYS_ENC_UP_ITEM), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_ENC_DOWN_ITEM), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_USE_STRENGTH), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_CTRL_OBJ_DELETE), Ok(false));
        assert_eq!(data.flag_get(FLAG_NURSE_UNION_ROOM_REMINDER), Ok(false));

        assert_eq!(
            data.flag_get(outside_flag),
            Ok(true),
            "flags outside the temp range must survive the clear"
        );
        assert_eq!(
            data.var_get(outside_var),
            Ok(123),
            "vars outside the temp range must survive the clear"
        );
    }

    #[test]
    fn clear_white_out_state_clears_field_mode_flags_and_ends_pending_abnormal_weather() {
        let mut data = EventData::new();

        data.flag_set(FLAG_SYS_CYCLING_ROAD).unwrap();
        data.flag_set(FLAG_SYS_CRUISE_MODE).unwrap();
        data.flag_set(FLAG_SYS_SAFARI_MODE).unwrap();
        data.flag_set(FLAG_SYS_USE_STRENGTH).unwrap();
        data.flag_set(FLAG_SYS_USE_FLASH).unwrap();
        data.var_set(VAR_SHOULD_END_ABNORMAL_WEATHER, 1).unwrap();
        data.var_set(VAR_ABNORMAL_WEATHER_LOCATION, 3).unwrap();

        let unrelated_flag = FLAG_SYS_ENC_UP_ITEM;
        data.flag_set(unrelated_flag).unwrap();

        data.clear_white_out_state();

        assert_eq!(data.flag_get(FLAG_SYS_CYCLING_ROAD), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_CRUISE_MODE), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_SAFARI_MODE), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_USE_STRENGTH), Ok(false));
        assert_eq!(data.flag_get(FLAG_SYS_USE_FLASH), Ok(false));
        assert_eq!(data.var_get(VAR_SHOULD_END_ABNORMAL_WEATHER), Ok(0));
        assert_eq!(data.var_get(VAR_ABNORMAL_WEATHER_LOCATION), Ok(0));
        assert_eq!(
            data.flag_get(unrelated_flag),
            Ok(true),
            "flags outside the named set must survive the clear"
        );
    }

    #[test]
    fn clear_white_out_state_leaves_abnormal_weather_alone_when_not_pending() {
        let mut data = EventData::new();
        data.var_set(VAR_ABNORMAL_WEATHER_LOCATION, 3).unwrap();

        data.clear_white_out_state();

        assert_eq!(
            data.var_get(VAR_SHOULD_END_ABNORMAL_WEATHER),
            Ok(0),
            "setup: was never pending"
        );
        assert_eq!(
            data.var_get(VAR_ABNORMAL_WEATHER_LOCATION),
            Ok(3),
            "a location with no pending end-request must survive the clear"
        );
    }

    #[test]
    fn saved_state_round_trips_ordinary_flags_and_vars_only() {
        let mut data = EventData::new();
        data.flag_set(100).unwrap();
        data.var_set(VARS_START, 0xBEEF).unwrap();
        data.flag_set(SPECIAL_FLAGS_START).unwrap();
        data.var_set(SPECIAL_VARS_START, 999).unwrap();

        let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());

        assert_eq!(restored.flag_get(100), Ok(true));
        assert_eq!(restored.var_get(VARS_START), Ok(0xBEEF));
        assert_eq!(restored.flag_get(SPECIAL_FLAGS_START), Ok(false));
        assert_eq!(restored.var_get(SPECIAL_VARS_START), Ok(0));
    }

    fn cruise_data(flag: bool, count: u16) -> EventData {
        let mut data = EventData::new();
        if flag {
            data.flag_set(FLAG_SYS_CRUISE_MODE).unwrap();
        }
        data.var_set(VAR_CRUISE_STEP_COUNT, count).unwrap();
        data
    }

    #[test]
    fn cruise_constants_match_upstream_headers() {
        assert_eq!(FLAG_SYS_CRUISE_MODE, 0x88D);
        assert_eq!(VAR_CRUISE_STEP_COUNT, 0x404A);
        assert_eq!(SS_TIDAL_MAX_STEPS, 205);
    }

    #[test]
    fn cruise_step_with_flag_clear_leaves_the_counter_and_reports_not_over() {
        let mut data = cruise_data(false, 204);
        assert!(!data.count_ss_tidal_step(1));
        assert!(!data.count_ss_tidal_step(u16::MAX));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(204));

        let mut past = cruise_data(false, 300);
        assert!(!past.count_ss_tidal_step(5));
        assert_eq!(past.var_get(VAR_CRUISE_STEP_COUNT), Ok(300));
    }

    #[test]
    fn cruise_step_zero_delta_keeps_the_count_and_still_reports_the_threshold() {
        let mut data = cruise_data(true, 7);
        assert!(!data.count_ss_tidal_step(0));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(7));

        let mut at_max = cruise_data(true, 205);
        assert!(at_max.count_ss_tidal_step(0));
        assert_eq!(at_max.var_get(VAR_CRUISE_STEP_COUNT), Ok(205));
    }

    #[test]
    fn cruise_step_reaches_the_threshold_at_exactly_205() {
        let mut data = cruise_data(true, 203);
        assert!(!data.count_ss_tidal_step(1));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(204));
        assert!(data.count_ss_tidal_step(1));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(205));
    }

    #[test]
    fn cruise_step_from_204_by_one_is_over() {
        let mut data = cruise_data(true, 204);
        assert!(data.count_ss_tidal_step(1));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(205));
    }

    #[test]
    fn cruise_step_with_count_already_past_205_stays_over_and_keeps_counting() {
        let mut data = cruise_data(true, 300);
        assert!(data.count_ss_tidal_step(1));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(301));
    }

    #[test]
    fn cruise_step_large_delta_crosses_the_threshold_in_one_call() {
        let mut data = cruise_data(true, 0);
        assert!(data.count_ss_tidal_step(1000));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(1000));
    }

    #[test]
    fn cruise_step_wraps_as_u16_and_reads_not_over_after_the_wrap() {
        let mut data = cruise_data(true, 0xFFFF);
        assert!(!data.count_ss_tidal_step(1));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(0));

        let mut data = cruise_data(true, 65_500);
        assert!(!data.count_ss_tidal_step(100));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(64));

        let mut data = cruise_data(true, 0xFFFF);
        assert!(data.count_ss_tidal_step(300));
        assert_eq!(data.var_get(VAR_CRUISE_STEP_COUNT), Ok(299));
    }

    #[test]
    fn cruise_step_survives_a_save_round_trip_and_touches_nothing_else() {
        let mut data = cruise_data(true, 100);
        let other_var = VAR_CRUISE_STEP_COUNT + 1;
        data.var_set(other_var, 0x1234).unwrap();
        data.var_set(VAR_REPEL_STEP_COUNT, 37).unwrap();
        data.flag_set(FLAG_SYS_SAFARI_MODE).unwrap();
        data.flag_set(100).unwrap();
        let before = data.clone();

        assert!(!data.count_ss_tidal_step(104));
        assert!(data.count_ss_tidal_step(1));

        let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());
        assert_eq!(restored.var_get(VAR_CRUISE_STEP_COUNT), Ok(205));
        assert_eq!(restored.flag_bytes(), before.flag_bytes());
        for index in 0..VARS_COUNT {
            if index != usize::from(VAR_CRUISE_STEP_COUNT - VARS_START) {
                assert_eq!(restored.vars_raw()[index], before.vars_raw()[index]);
            }
        }
        assert_eq!(restored.var_get(other_var), Ok(0x1234));
    }

    fn wally_data(flag: bool, count: u16) -> EventData {
        let mut data = EventData::new();
        if flag {
            data.flag_set(FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL).unwrap();
        }
        data.var_set(VAR_WALLY_CALL_STEP_COUNTER, count).unwrap();
        data
    }

    const ALL_MAP_TYPES: [(MapType, bool); 10] = [
        (MapType::None, false),
        (MapType::Town, true),
        (MapType::City, true),
        (MapType::Route, true),
        (MapType::Underground, false),
        (MapType::Underwater, false),
        (MapType::OceanRoute, true),
        (MapType::Unknown, false),
        (MapType::Indoor, false),
        (MapType::SecretBase, false),
    ];

    #[test]
    fn wally_call_constants_match_upstream_headers() {
        assert_eq!(FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL, 0x88);
        assert_eq!(VAR_WALLY_CALL_STEP_COUNTER, 0x40F2);
        assert_eq!(WALLY_CALL_STEP_THRESHOLD, 250);
    }

    #[test]
    fn wally_call_counts_only_on_town_city_route_and_ocean_route() {
        for (map_type, counts) in ALL_MAP_TYPES {
            let mut data = wally_data(true, 10);
            assert!(!data.should_do_wally_call(map_type), "{map_type:?}");
            let expected = if counts { 11 } else { 10 };
            assert_eq!(
                data.var_get(VAR_WALLY_CALL_STEP_COUNTER),
                Ok(expected),
                "{map_type:?}"
            );
        }
    }

    #[test]
    fn wally_call_on_a_counting_map_at_249_is_due_for_every_counting_type() {
        for (map_type, counts) in ALL_MAP_TYPES {
            let mut data = wally_data(true, 249);
            assert_eq!(data.should_do_wally_call(map_type), counts, "{map_type:?}");
            let expected = if counts { 250 } else { 249 };
            assert_eq!(
                data.var_get(VAR_WALLY_CALL_STEP_COUNTER),
                Ok(expected),
                "{map_type:?}"
            );
        }
    }

    #[test]
    fn wally_call_with_flag_clear_leaves_the_counter_and_reports_not_due() {
        for (map_type, _) in ALL_MAP_TYPES {
            let mut data = wally_data(false, 249);
            assert!(!data.should_do_wally_call(map_type), "{map_type:?}");
            assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(249));
        }
        let mut past = wally_data(false, 300);
        assert!(!past.should_do_wally_call(MapType::Route));
        assert_eq!(past.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(300));
    }

    #[test]
    fn wally_call_goes_from_248_to_249_not_due_then_249_to_250_due() {
        let mut data = wally_data(true, 248);
        assert!(!data.should_do_wally_call(MapType::Route));
        assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(249));
        assert!(data.should_do_wally_call(MapType::Route));
        assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(250));
    }

    #[test]
    fn wally_call_with_count_already_past_250_stays_due_and_keeps_counting() {
        let mut data = wally_data(true, 300);
        assert!(data.should_do_wally_call(MapType::Town));
        assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(301));
        assert!(data.should_do_wally_call(MapType::OceanRoute));
        assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(302));
    }

    #[test]
    fn wally_call_wraps_as_u16_and_reads_not_due_after_the_wrap() {
        let mut data = wally_data(true, 0xFFFF);
        assert!(!data.should_do_wally_call(MapType::City));
        assert_eq!(data.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(0));

        let mut before_wrap = wally_data(true, 0xFFFE);
        assert!(before_wrap.should_do_wally_call(MapType::City));
        assert_eq!(before_wrap.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(0xFFFF));
    }

    #[test]
    fn wally_call_survives_a_save_round_trip_and_touches_nothing_else() {
        let mut data = wally_data(true, 248);
        let other_var = VAR_WALLY_CALL_STEP_COUNTER - 1;
        data.var_set(other_var, 0x1234).unwrap();
        data.var_set(VAR_REPEL_STEP_COUNT, 37).unwrap();
        data.flag_set(FLAG_SYS_SAFARI_MODE).unwrap();
        data.flag_set(100).unwrap();
        let before = data.clone();

        assert!(!data.should_do_wally_call(MapType::Route));
        assert!(data.should_do_wally_call(MapType::Route));

        let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());
        assert_eq!(restored.var_get(VAR_WALLY_CALL_STEP_COUNTER), Ok(250));
        assert_eq!(restored.flag_bytes(), before.flag_bytes());
        for index in 0..VARS_COUNT {
            if index != usize::from(VAR_WALLY_CALL_STEP_COUNTER - VARS_START) {
                assert_eq!(restored.vars_raw()[index], before.vars_raw()[index]);
            }
        }
        assert_eq!(restored.var_get(other_var), Ok(0x1234));
        assert_eq!(
            restored.flag_get(FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL),
            Ok(true)
        );
    }

    /// (name, flag, counter var, threshold) of each scripted-call step predicate.
    const CALL_CASES: [(&str, u16, u16, u16); 5] = [
        (
            "wally",
            FLAG_ENABLE_FIRST_WALLY_POKENAV_CALL,
            VAR_WALLY_CALL_STEP_COUNTER,
            250,
        ),
        (
            "scott_fortree",
            FLAG_SCOTT_CALL_FORTREE_GYM,
            VAR_SCOTT_FORTREE_CALL_STEP_COUNTER,
            10,
        ),
        (
            "scott_bf",
            FLAG_SCOTT_CALL_BATTLE_FRONTIER,
            VAR_SCOTT_BF_CALL_STEP_COUNTER,
            10,
        ),
        (
            "roxanne",
            FLAG_ENABLE_ROXANNE_FIRST_CALL,
            VAR_ROXANNE_CALL_STEP_COUNTER,
            250,
        ),
        (
            "rival_rayquaza",
            FLAG_DEFEATED_MAGMA_SPACE_CENTER,
            VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER,
            250,
        ),
    ];

    fn call_step(data: &mut EventData, name: &str, map_type: MapType) -> bool {
        match name {
            "wally" => data.should_do_wally_call(map_type),
            "scott_fortree" => data.should_do_scott_fortree_call(map_type),
            "scott_bf" => data.should_do_scott_battle_frontier_call(map_type),
            "roxanne" => data.should_do_roxanne_call(map_type),
            "rival_rayquaza" => data.should_do_rival_rayquaza_call(map_type),
            _ => unreachable!(),
        }
    }

    fn assert_same_saved_state(left: &EventData, right: &EventData, label: &str) {
        assert_eq!(left.flag_bytes(), right.flag_bytes(), "{label}");
        assert_eq!(left.vars_raw(), right.vars_raw(), "{label}");
    }

    fn call_data(flag: Option<u16>, var: u16, count: u16) -> EventData {
        let mut data = EventData::new();
        if let Some(flag) = flag {
            data.flag_set(flag).unwrap();
        }
        data.var_set(var, count).unwrap();
        data
    }

    #[test]
    fn scripted_call_constants_match_upstream_headers() {
        assert_eq!(FLAG_SCOTT_CALL_FORTREE_GYM, 0x8A);
        assert_eq!(VAR_SCOTT_FORTREE_CALL_STEP_COUNTER, 0x40F3);
        assert_eq!(SCOTT_FORTREE_CALL_STEP_THRESHOLD, 10);
        assert_eq!(FLAG_SCOTT_CALL_BATTLE_FRONTIER, 0x72);
        assert_eq!(VAR_SCOTT_BF_CALL_STEP_COUNTER, 0x40F5);
        assert_eq!(SCOTT_BF_CALL_STEP_THRESHOLD, 10);
        assert_eq!(FLAG_ENABLE_ROXANNE_FIRST_CALL, 0x80);
        assert_eq!(VAR_ROXANNE_CALL_STEP_COUNTER, 0x40F4);
        assert_eq!(ROXANNE_CALL_STEP_THRESHOLD, 250);
        assert_eq!(FLAG_DEFEATED_MAGMA_SPACE_CENTER, 0x75);
        assert_eq!(VAR_RIVAL_RAYQUAZA_CALL_STEP_COUNTER, 0x40F6);
        assert_eq!(RIVAL_RAYQUAZA_CALL_STEP_THRESHOLD, 250);
    }

    #[test]
    fn scripted_call_predicates_count_only_on_town_city_route_and_ocean_route() {
        for (name, flag, var, _) in CALL_CASES {
            for (map_type, counts) in ALL_MAP_TYPES {
                let mut data = call_data(Some(flag), var, 3);
                data.var_set(var - 1, 0x1234).unwrap();
                data.var_set(VAR_REPEL_STEP_COUNT, 37).unwrap();
                data.flag_set(FLAG_SYS_SAFARI_MODE).unwrap();
                let before = data.clone();
                assert!(!call_step(&mut data, name, map_type), "{name} {map_type:?}");
                let expected = if counts { 4 } else { 3 };
                assert_eq!(data.var_get(var), Ok(expected), "{name} {map_type:?}");
                // Ineligible or not, only this counter may change; no flag does.
                assert_eq!(
                    data.flag_bytes(),
                    before.flag_bytes(),
                    "{name} {map_type:?}"
                );
                for index in 0..VARS_COUNT {
                    if index != usize::from(var - VARS_START) {
                        assert_eq!(
                            data.vars_raw()[index],
                            before.vars_raw()[index],
                            "{name} {map_type:?} var index {index}"
                        );
                    }
                }
                if !counts {
                    assert_same_saved_state(&data, &before, &format!("{name} {map_type:?}"));
                }
            }
        }
    }

    #[test]
    fn scripted_call_predicates_are_due_exactly_at_their_threshold() {
        for (name, flag, var, threshold) in CALL_CASES {
            for (map_type, counts) in ALL_MAP_TYPES {
                let mut data = call_data(Some(flag), var, threshold - 1);
                assert_eq!(
                    call_step(&mut data, name, map_type),
                    counts,
                    "{name} {map_type:?}"
                );
                let expected = if counts { threshold } else { threshold - 1 };
                assert_eq!(data.var_get(var), Ok(expected), "{name} {map_type:?}");
            }
            let mut below = call_data(Some(flag), var, threshold - 2);
            assert!(!call_step(&mut below, name, MapType::Route), "{name}");
            assert_eq!(below.var_get(var), Ok(threshold - 1));
            assert!(call_step(&mut below, name, MapType::Route), "{name}");
            assert_eq!(below.var_get(var), Ok(threshold));
        }
    }

    #[test]
    fn scripted_call_predicates_stay_due_and_keep_counting_past_the_threshold() {
        for (name, flag, var, threshold) in CALL_CASES {
            let mut data = call_data(Some(flag), var, threshold + 50);
            assert!(call_step(&mut data, name, MapType::Town), "{name}");
            assert_eq!(data.var_get(var), Ok(threshold + 51));
            assert!(call_step(&mut data, name, MapType::OceanRoute), "{name}");
            assert_eq!(data.var_get(var), Ok(threshold + 52));
            assert_eq!(data.flag_get(flag), Ok(true), "{name} keeps its flag");
        }
    }

    #[test]
    fn scripted_call_predicates_with_flag_clear_leave_state_untouched() {
        for (name, _, var, threshold) in CALL_CASES {
            for (map_type, _) in ALL_MAP_TYPES {
                for count in [threshold - 1, threshold + 50] {
                    let mut data = call_data(None, var, count);
                    let before = data.clone();
                    assert!(!call_step(&mut data, name, map_type), "{name} {map_type:?}");
                    assert_same_saved_state(&data, &before, &format!("{name} {map_type:?}"));
                }
            }
        }
    }

    #[test]
    fn scripted_call_predicates_ignore_each_others_flags_and_counters() {
        for (name, flag, var, _) in CALL_CASES {
            let mut data = EventData::new();
            for (other, other_flag, other_var, _) in CALL_CASES {
                if other != name {
                    data.flag_set(other_flag).unwrap();
                    data.var_set(other_var, 5).unwrap();
                }
            }
            let before = data.clone();
            assert!(!call_step(&mut data, name, MapType::Route), "{name}");
            assert_same_saved_state(&data, &before, &format!("{name} without {flag:#x}"));

            data.flag_set(flag).unwrap();
            call_step(&mut data, name, MapType::Route);
            assert_eq!(data.var_get(var), Ok(1), "{name}");
            for (other, _, other_var, _) in CALL_CASES {
                if other != name {
                    assert_eq!(data.var_get(other_var), Ok(5), "{name} vs {other}");
                }
            }
        }
    }

    #[test]
    fn scripted_call_predicates_wrap_as_u16_and_read_not_due_after_the_wrap() {
        for (name, flag, var, _) in CALL_CASES {
            let mut data = call_data(Some(flag), var, 0xFFFF);
            assert!(!call_step(&mut data, name, MapType::City), "{name}");
            assert_eq!(data.var_get(var), Ok(0));

            let mut before_wrap = call_data(Some(flag), var, 0xFFFE);
            assert!(call_step(&mut before_wrap, name, MapType::City), "{name}");
            assert_eq!(before_wrap.var_get(var), Ok(0xFFFF));
        }
    }

    #[test]
    fn scripted_call_counters_survive_a_save_round_trip_and_touch_nothing_else() {
        for (name, flag, var, threshold) in CALL_CASES {
            let mut data = call_data(Some(flag), var, threshold - 2);
            data.var_set(var - 1, 0x1234).unwrap();
            data.var_set(VAR_REPEL_STEP_COUNT, 37).unwrap();
            data.flag_set(FLAG_SYS_SAFARI_MODE).unwrap();
            data.flag_set(100).unwrap();
            let before = data.clone();

            assert!(!call_step(&mut data, name, MapType::Route), "{name}");
            assert!(call_step(&mut data, name, MapType::Route), "{name}");

            let restored = EventData::from_saved_state(*data.flag_bytes(), *data.vars_raw());
            assert_eq!(restored.var_get(var), Ok(threshold), "{name}");
            assert_eq!(restored.flag_bytes(), before.flag_bytes(), "{name}");
            for index in 0..VARS_COUNT {
                if index != usize::from(var - VARS_START) {
                    assert_eq!(
                        restored.vars_raw()[index],
                        before.vars_raw()[index],
                        "{name}"
                    );
                }
            }
            assert_eq!(restored.flag_get(flag), Ok(true), "{name}");
        }
    }

    const PACIFIDLOG_TM_VAR: u16 = 0x40C2;

    fn pacifidlog_data_received_on(day: u16) -> EventData {
        let mut data = EventData::new();
        data.var_set(PACIFIDLOG_TM_VAR, day).unwrap();
        data
    }

    #[test]
    fn pacifidlog_tm_wait_counts_down_and_reaches_zero_at_seven_days() {
        let data = pacifidlog_data_received_on(10);
        let waits: [(i16, u16); 7] = [
            (10, 7),
            (11, 6),
            (12, 5),
            (14, 3),
            (15, 2),
            (16, 1),
            (17, 0),
        ];
        for (local_days, expected) in waits {
            assert_eq!(
                data.days_until_pacifidlog_tm_available(local_days),
                expected,
                "local day {local_days}"
            );
        }
        assert_eq!(data.days_until_pacifidlog_tm_available(18), 0);
        assert_eq!(data.days_until_pacifidlog_tm_available(i16::MAX), 0);
    }

    #[test]
    fn pacifidlog_tm_wait_on_fresh_data_is_a_full_week_on_day_zero() {
        let data = EventData::new();
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 7);
        assert_eq!(data.days_until_pacifidlog_tm_available(6), 1);
        assert_eq!(data.days_until_pacifidlog_tm_available(7), 0);
    }

    #[test]
    fn pacifidlog_tm_wait_for_a_recorded_day_ahead_is_not_clamped() {
        let data = pacifidlog_data_received_on(10);
        assert_eq!(data.days_until_pacifidlog_tm_available(9), 8);
        assert_eq!(data.days_until_pacifidlog_tm_available(3), 14);
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 17);
    }

    #[test]
    fn pacifidlog_tm_wait_wraps_at_the_u16_return_edge() {
        let data = pacifidlog_data_received_on(u16::MAX);
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 6);
        assert_eq!(data.days_until_pacifidlog_tm_available(5), 1);
        assert_eq!(data.days_until_pacifidlog_tm_available(6), 0);
        assert_eq!(data.days_until_pacifidlog_tm_available(7), 65535);

        let data = pacifidlog_data_received_on(0x7FFF);
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 0x8006);
        assert_eq!(data.days_until_pacifidlog_tm_available(i16::MAX), 7);
    }

    #[test]
    fn pacifidlog_tm_wait_for_a_negative_local_day_is_eight() {
        for received in [0, 1, 0x7FFF, 0x8000, u16::MAX] {
            let data = pacifidlog_data_received_on(received);
            assert_eq!(data.days_until_pacifidlog_tm_available(-1), 8, "{received}");
            assert_eq!(
                data.days_until_pacifidlog_tm_available(i16::MIN),
                8,
                "{received}"
            );
        }
        let data = pacifidlog_data_received_on(0);
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 7);
    }

    #[test]
    fn pacifidlog_tm_wait_matches_the_closed_form_for_every_local_day() {
        let data = pacifidlog_data_received_on(100);
        for local_days in i16::MIN..=i16::MAX {
            let expected = match local_days {
                ..0 => 8,
                0..=106 => u16::try_from(107 - i32::from(local_days)).unwrap(),
                107.. => 0,
            };
            assert_eq!(
                data.days_until_pacifidlog_tm_available(local_days),
                expected,
                "local day {local_days}"
            );
        }
    }

    #[test]
    fn pacifidlog_tm_received_day_is_stored_and_returned_as_u16() {
        let cases: [(i16, u16); 6] = [
            (0, 0),
            (1, 1),
            (i16::MAX, 0x7FFF),
            (-1, 0xFFFF),
            (-2, 0xFFFE),
            (i16::MIN, 0x8000),
        ];
        for (local_days, expected) in cases {
            let mut data = EventData::new();
            assert_eq!(data.set_pacifidlog_tm_received_day(local_days), expected);
            assert_eq!(
                data.var_get(PACIFIDLOG_TM_VAR),
                Ok(expected),
                "{local_days}"
            );
        }
    }

    #[test]
    fn pacifidlog_tm_received_day_overwrites_the_previous_day_and_starts_a_new_wait() {
        let mut data = pacifidlog_data_received_on(10);
        assert_eq!(data.days_until_pacifidlog_tm_available(20), 0);
        data.set_pacifidlog_tm_received_day(20);
        assert_eq!(data.days_until_pacifidlog_tm_available(20), 7);
        assert_eq!(data.days_until_pacifidlog_tm_available(26), 1);
        assert_eq!(data.days_until_pacifidlog_tm_available(27), 0);
    }

    #[test]
    fn pacifidlog_tm_received_day_after_a_negative_day_reads_as_ahead_of_day_zero() {
        let mut data = EventData::new();
        data.set_pacifidlog_tm_received_day(-1);
        assert_eq!(data.days_until_pacifidlog_tm_available(-1), 8);
        assert_eq!(data.days_until_pacifidlog_tm_available(0), 6);
    }

    #[test]
    fn pacifidlog_tm_helpers_touch_only_their_own_variable() {
        let mut data = EventData::new();
        data.flag_set(100).unwrap();
        data.var_set(VARS_START, 0xBEEF).unwrap();
        data.var_set(PACIFIDLOG_TM_VAR - 1, 0x4321).unwrap();
        data.var_set(PACIFIDLOG_TM_VAR + 1, 0x1234).unwrap();
        data.var_set(SPECIAL_VARS_START, 999).unwrap();
        let mut expected = data.clone();
        expected.var_set(PACIFIDLOG_TM_VAR, 42).unwrap();

        data.set_pacifidlog_tm_received_day(42);
        let _ = data.days_until_pacifidlog_tm_available(45);

        assert_eq!(data.flag_bytes(), expected.flag_bytes());
        assert_eq!(data.vars_raw(), expected.vars_raw());
        assert_eq!(data.var_get(SPECIAL_VARS_START), Ok(999));
    }

    #[test]
    fn pacifidlog_tm_received_day_survives_a_save_block_round_trip() {
        use crate::save::block::SaveBlock1;

        let mut block = SaveBlock1::default();
        block.event_data.set_pacifidlog_tm_received_day(-3);
        let bytes = block.to_bytes(0x1234_5678);
        let restored = SaveBlock1::from_bytes(&bytes, 0x1234_5678).unwrap();

        assert_eq!(restored.event_data.var_get(PACIFIDLOG_TM_VAR), Ok(0xFFFD));
        assert_eq!(
            restored.event_data.days_until_pacifidlog_tm_available(-3),
            8
        );
        assert_eq!(restored.event_data.days_until_pacifidlog_tm_available(0), 4);
    }

    #[test]
    fn error_display_is_human_readable() {
        let out_of_range = EventDataError::OutOfRange(0x1000);
        assert_eq!(out_of_range.to_string(), "id 0x1000 is out of range");
    }
}
