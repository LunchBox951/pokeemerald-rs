//! Splits the music test suite by independent seam: frame-driven playback,
//! packed-song conversion, the mGBA oracle comparison, PSG fade, and the
//! player output tail, fade, and reverb context.

mod player_shared;
mod shared;

mod conversion;
mod fade;
mod fanfare;
mod fanfare_wait;
mod oracle;
mod playback;
mod player_fade;
mod player_output_tail;
mod player_reverb_context;
mod session;
mod session_fade;
mod session_fade_turns;
mod session_routing;
