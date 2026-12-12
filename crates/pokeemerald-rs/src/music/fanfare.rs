//! The fanfare table: which song each fanfare plays and for how many game
//! frames the fanfare task holds the background music suspended
//! (`sFanfares`, `sound.c:36`-`:56`).

/// A fanfare, in `FANFARE_*` table order (`include/constants/sound.h:4`
/// -`:21`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanfareId {
    /// `FANFARE_LEVEL_UP`.
    LevelUp,
    /// `FANFARE_OBTAIN_ITEM`.
    ObtainItem,
    /// `FANFARE_EVOLVED`.
    Evolved,
    /// `FANFARE_OBTAIN_TMHM`.
    ObtainTmHm,
    /// `FANFARE_HEAL`.
    Heal,
    /// `FANFARE_OBTAIN_BADGE`.
    ObtainBadge,
    /// `FANFARE_MOVE_DELETED`.
    MoveDeleted,
    /// `FANFARE_OBTAIN_BERRY`.
    ObtainBerry,
    /// `FANFARE_AWAKEN_LEGEND`.
    AwakenLegend,
    /// `FANFARE_SLOTS_JACKPOT`.
    SlotsJackpot,
    /// `FANFARE_SLOTS_WIN`.
    SlotsWin,
    /// `FANFARE_TOO_BAD`.
    TooBad,
    /// `FANFARE_RG_POKE_FLUTE`.
    RgPokeFlute,
    /// `FANFARE_RG_OBTAIN_KEY_ITEM`.
    RgObtainKeyItem,
    /// `FANFARE_RG_DEX_RATING`.
    RgDexRating,
    /// `FANFARE_OBTAIN_B_POINTS`.
    ObtainBPoints,
    /// `FANFARE_OBTAIN_SYMBOL`.
    ObtainSymbol,
    /// `FANFARE_REGISTER_MATCH_CALL`.
    RegisterMatchCall,
}

/// One `sFanfares` row: the song number, its packed name, and the task's
/// duration in frames.
struct Row {
    song_num: u16,
    name: &'static str,
    frames: u16,
}

const fn row(song_num: u16, name: &'static str, frames: u16) -> Row {
    Row {
        song_num,
        name,
        frames,
    }
}

/// `sFanfares` in `FANFARE_*` order (`sound.c:37`-`:55`); song numbers are
/// `MUS_*` values (`include/constants/songs.h`).
const TABLE: [Row; 18] = [
    row(367, "mus_level_up", 80),
    row(370, "mus_obtain_item", 160),
    row(371, "mus_evolved", 220),
    row(372, "mus_obtain_tmhm", 220),
    row(368, "mus_heal", 160),
    row(369, "mus_obtain_badge", 340),
    row(378, "mus_move_deleted", 180),
    row(387, "mus_obtain_berry", 120),
    row(388, "mus_awaken_legend", 710),
    row(389, "mus_slots_jackpot", 250),
    row(390, "mus_slots_win", 150),
    row(391, "mus_too_bad", 160),
    row(550, "mus_rg_poke_flute", 450),
    row(530, "mus_rg_obtain_key_item", 170),
    row(529, "mus_rg_dex_rating", 196),
    row(459, "mus_obtain_b_points", 313),
    row(466, "mus_obtain_symbol", 318),
    row(460, "mus_register_match_call", 135),
];

impl FanfareId {
    /// Every fanfare, in table order.
    pub const ALL: [Self; 18] = [
        Self::LevelUp,
        Self::ObtainItem,
        Self::Evolved,
        Self::ObtainTmHm,
        Self::Heal,
        Self::ObtainBadge,
        Self::MoveDeleted,
        Self::ObtainBerry,
        Self::AwakenLegend,
        Self::SlotsJackpot,
        Self::SlotsWin,
        Self::TooBad,
        Self::RgPokeFlute,
        Self::RgObtainKeyItem,
        Self::RgDexRating,
        Self::ObtainBPoints,
        Self::ObtainSymbol,
        Self::RegisterMatchCall,
    ];

    /// The fanfare whose table row holds `song_num`, or the first row when
    /// none does (`PlayFanfare`, `sound.c:213`-`:229`). A song number is a
    /// `MUS_*` value, not a `FANFARE_*` index: `0` is `MUS_DUMMY`, which no
    /// row holds, so it falls back like any unlisted song.
    #[must_use]
    pub fn from_song_num(song_num: u16) -> Self {
        Self::ALL
            .into_iter()
            .find(|fanfare| fanfare.row().song_num == song_num)
            .unwrap_or(Self::ALL[0])
    }

    /// The `MUS_*` song number the fanfare plays.
    #[must_use]
    pub fn song_num(self) -> u16 {
        self.row().song_num
    }

    /// The packed song name, as `audio/song/<name>` in the pack.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.row().name
    }

    /// Frames the fanfare task counts down before it resumes the background
    /// music.
    #[must_use]
    pub fn frames(self) -> u16 {
        self.row().frames
    }

    fn row(self) -> &'static Row {
        &TABLE[self as usize]
    }
}
