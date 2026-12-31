//! Routes a packed song to the music player it plays on.
//!
//! `m4aSongNumStart` indexes `gMPlayTable` with the song table entry's `ms`
//! field (`m4a.c:107`-`:115`). The table holds four players: the background
//! music and three effect players (`sound/music_player_table.inc`). The raw
//! index stays uninterpreted in [`assets`]; this module is where it becomes a
//! slot, with each slot's track capacity and priority-guard flag.

use assets::{AssetPack, MusicPlayerId, PackError};
use audio::mixer::TrackOwner;

use super::{convert_packed_song, MusicError};

/// One music player of the session, in `gMPlayTable` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SessionSlot {
    /// `gMPlayInfo_BGM`: background music.
    Bgm,
    /// `gMPlayInfo_SE1`: ordinary sound effects.
    Se1,
    /// `gMPlayInfo_SE2`: ordinary sound effects and fanfares, with room for
    /// more tracks (`sound/song_table.inc` assigns every fanfare player 2).
    Se2,
    /// `gMPlayInfo_SE3`: the special effect player.
    Se3,
}

impl SessionSlot {
    /// Every slot, in table order.
    pub const ALL: [Self; 4] = [Self::Bgm, Self::Se1, Self::Se2, Self::Se3];

    /// The slot a packed `Song.ms` player index names, or `None` for an index
    /// the table does not have.
    #[must_use]
    pub fn from_player_id(id: MusicPlayerId) -> Option<Self> {
        Self::ALL.get(usize::from(id.0)).copied()
    }

    /// The mixer namespace and execution rank of this player: `MPlayMain`
    /// runs players in table order (`m4a_1.s:1140`-`:1146`).
    pub(super) fn owner(self) -> TrackOwner {
        TrackOwner::new(self as u32)
    }

    /// Tracks the player holds (`NUM_TRACKS_*`,
    /// `sound/music_player_table.inc:2`-`:5`); a song's extra tracks never
    /// start.
    pub(super) fn track_capacity(self) -> usize {
        match self {
            Self::Bgm => 10,
            Self::Se1 => 3,
            Self::Se2 => 9,
            Self::Se3 => 1,
        }
    }

    /// Whether `MPlayStart` guards the playing song by priority: the table's
    /// fourth field, set for the two ordinary effect players
    /// (`sound/music_player_table.inc:30`-`:33`).
    pub(super) fn priority_guarded(self) -> bool {
        matches!(self, Self::Se1 | Self::Se2)
    }
}

/// A cue resolved for playback: the song and the player it is assigned to.
#[derive(Debug, Clone)]
pub struct ResolvedCue {
    slot: SessionSlot,
    song: audio::Song,
}

impl ResolvedCue {
    /// Pairs an already resolved song with the player it plays on, keeping
    /// only the tracks that player holds (`MPlayStart`, `m4a.c:643`).
    #[must_use]
    pub fn new(slot: SessionSlot, song: audio::Song) -> Self {
        let song = song.with_track_limit(slot.track_capacity());
        Self { slot, song }
    }

    /// The player this cue plays on.
    #[must_use]
    pub fn slot(&self) -> SessionSlot {
        self.slot
    }

    /// The resolved song.
    #[must_use]
    pub fn song(&self) -> &audio::Song {
        &self.song
    }

    pub(super) fn into_song(self) -> audio::Song {
        self.song
    }
}

/// Loads `audio/song/<name>` and routes it by its packed player assignment,
/// keeping only the tracks that player holds.
///
/// # Errors
///
/// [`MusicError::MissingCue`] when the pack has no such song,
/// [`MusicError::UnsupportedPlayer`] when its player index names no slot, and
/// the [`MusicError`]s of [`super::load_song_from_pack`] otherwise.
pub fn load_cue_from_pack(pack: &AssetPack, name: &str) -> Result<ResolvedCue, MusicError> {
    let packed = pack.song(name).map_err(|err| match err {
        PackError::UnknownAsset(_) => MusicError::MissingCue {
            name: name.to_owned(),
        },
        other => MusicError::Pack(other),
    })?;
    let slot = SessionSlot::from_player_id(packed.player()).ok_or_else(|| {
        MusicError::UnsupportedPlayer {
            name: name.to_owned(),
            player: packed.player().0,
        }
    })?;
    let song = convert_packed_song(pack, &packed, slot.track_capacity())?;
    Ok(ResolvedCue { slot, song })
}
