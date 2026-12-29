//! Emerald's game-state and field-behavior primitives.
//!
//! Use this crate for deterministic randomness ([`rng`]), field-script
//! execution ([`script`]), flags and variables ([`event_data`]), text and
//! dialogue presentation ([`text`]), bag-menu selection state ([`bag_menu`]), field-special classifiers
//! ([`field_specials`]), Day Care parent compatibility
//! ([`daycare_compatibility`]), save data and file persistence ([`save`]),
//! a Dewford trend's numbers ([`dewford_trend`]),
//! overworld rules ([`overworld`]), the Battle Frontier's daily rotations
//! ([`frontier_daily`]), Pokéblock nature preference
//! ([`pokeblock_gain`]), the order of decoration inventory slots
//! ([`decoration_inventory`]), and the roaming Pokémon's map movement
//! ([`roamer`]).
//!
//! Typed game assets come from `assets`; shared data-directory resolution
//! comes from `pack-format`. Callers supply script hosts, input, and frame
//! timing. Display backends, audio playback, and application flow remain
//! outside this crate.

pub mod bag_menu;
pub mod daycare_compatibility;
pub mod decoration_inventory;
pub mod dewford_trend;
pub mod dewford_trend_order;
pub mod event_data;
pub mod field_specials;
pub mod frontier_daily;
pub mod overworld;
pub mod pokeblock_gain;
pub mod rng;
pub mod roamer;
pub mod save;
pub mod script;
pub mod settings;
pub mod text;
