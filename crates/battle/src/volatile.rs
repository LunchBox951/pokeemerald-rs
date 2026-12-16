//! Focus Energy, Charge, Defense Curl, Confusion, Flash Fire, Leech Seed,
//! infatuation, Yawn, Mud Sport and Water Sport state carried by one battler.
//!
//! Ordinary switches clear every one of them. Baton Pass preserves Focus Energy but
//! clears Charge's timer and Defense Curl's flag: its `status2` mask keeps
//! `STATUS2_FOCUS_ENERGY` but omits `STATUS2_DEFENSE_CURL`
//! (`src/battle_main.c:3173`-`:3217`), the opposite of how Focus Energy
//! itself survives the pass. Baton Pass is not modelled, so every switch
//! clears every one of them (`Battle::switch_enemy_to` and the player's reserve
//! send-out call `BattlePokemon::clear_battle_scratch`).
//!
//! Yawn's drowsiness is `STATUS3_YAWN` (`src/battle_script_commands.c:9352`)
//! and, unlike a primary status, is neither cleared nor refreshed when
//! another status lands. [`Volatiles::tick_yawn`] reports only the terminal
//! zero transition, at which `ENDTURN_YAWN` (`src/battle_util.c:1753`) tries
//! the guarded sleep.
//!
//! Charge's timer is also its active flag because upstream raises and clears
//! `STATUS3_CHARGED_UP` in lockstep with `chargeTimer`
//! (`src/battle_script_commands.c:9102`; `src/battle_util.c:1743`).
//!
//! The flinch flag (`STATUS2_FLINCHED`) is a one-turn latch rather than a
//! duration: a landed flinch secondary sets it, `CANCELER_FLINCH` consumes it,
//! and `HandleEndTurn_ContinueBattle` clears it for every battler at the end of
//! the turn (`src/battle_main.c:3941`-`:3945`); a switch clears it with the
//! rest of the scratch.
//!
//! Infatuation records the attracting battler beside `STATUS2_INFATUATION`
//! (`Cmd_tryinfatuating`, `src/battle_script_commands.c:7693`). It clears with
//! the infatuated battler's own scratch, and it also clears when the
//! attracting battler leaves the field ([`Volatiles::clear_infatuation_from`]),
//! which Leech Seed does not (`SwitchInClearSetData`, `src/battle_main.c:3195`
//! -`:3200`).
//!
//! Confusion decrements once per attacker action, not once per end-of-turn
//! tick like Charge (`CANCELER_CONFUSED`, `src/battle_util.c:2157`-`:2187`).
//! [`Volatiles::tick_confusion`] reports only the terminal zero transition;
//! [`draws_confusion_self_hit`] is the coin draw for a duration that is
//! still active after that decrement.

use assets::Type;

use crate::battle::BattlerSide;
use crate::damage::BattleRng;

/// The transient conditions carried by one battler.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag mirrors a distinct upstream status2/status3 bit"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Volatiles {
    /// Whether Focus Energy is active.
    pub focus_energy: bool,
    /// The remaining end-of-turn ticks before Charge expires.
    pub charge_timer: u8,
    /// Whether Defense Curl has been used.
    pub defense_curl: bool,
    /// The remaining action-gated ticks before confusion expires. Zero means
    /// inactive.
    pub confusion_turns: u8,
    /// Whether Flash Fire has absorbed a Fire move, boosting this battler's
    /// own Fire moves (`RESOURCE_FLAG_FLASH_FIRE`, `src/battle_util.c:2703-2726`).
    /// Cleared with the rest of the battle scratch on switch or faint.
    pub flash_fire: bool,
    /// Whether this battler flinched this turn (`STATUS2_FLINCHED`): a
    /// one-turn latch, set by a landed flinch secondary and consumed by
    /// `CANCELER_FLINCH` (`src/battle_util.c:2110`-`:2121`) or cleared for
    /// every battler at the end of the turn (`HandleEndTurn_ContinueBattle`,
    /// `src/battle_main.c:3941`-`:3945`).
    pub flinched: bool,
    /// The field slot that planted Leech Seed on this battler, or `None` when
    /// it is not seeded. Upstream stores the seeder's battler id beside
    /// `STATUS3_LEECHSEED` (`Cmd_setseeded`, `src/battle_script_commands.c:6733`
    /// -`:6734`), so the drain's receiver is whoever occupies that slot at
    /// end of turn, not the Pokémon that seeded.
    pub leech_seed_source: Option<BattlerSide>,
    /// The field slot whose Attract infatuated this battler, or `None` when
    /// it is not infatuated (`STATUS2_INFATUATED_WITH`).
    pub infatuated_by: Option<BattlerSide>,
    /// The remaining end-of-turn ticks before Yawn puts this battler to
    /// sleep. Zero means not drowsy.
    pub yawn_turns: u8,
    /// Whether this battler has been identified by Foresight or Odor Sleuth
    /// (`STATUS2_FORESIGHT`). Accuracy checks against it ignore its Evasion
    /// stage and type calculations drop the Normal and Fighting Ghost
    /// immunities. It has no timer and is not tied to the battler that set
    /// it.
    pub foresight: bool,
    /// Whether this battler carries Mud Sport (`STATUS3_MUDSPORT`, set by
    /// `Cmd_settypebasedhalvers`, `src/battle_script_commands.c:9764`-
    /// `:9769`). The flag has no timer; an ordinary switch or a faint clears
    /// it with the rest of the battle scratch (`src/battle_main.c:3173`-
    /// `:3192`), and it is never part of saved data.
    pub mud_sport: bool,
    /// Whether this battler carries Water Sport (`STATUS3_WATERSPORT`, set by
    /// `Cmd_settypebasedhalvers`, `src/battle_script_commands.c:9771`-
    /// `:9778`). It is independent of [`Volatiles::mud_sport`], has no timer,
    /// clears with the rest of the battle scratch on a switch or a faint, and
    /// is never part of saved data.
    pub water_sport: bool,
}

/// Whether a field sport on either active battler halves a move of
/// `move_type` once. `AbilityBattleEffects(ABILITYEFFECT_FIELD_SPORT)` scans
/// every battler for the status bit and reports one hit however many carry
/// it (`src/battle_util.c:3111`-`:3127`), with no HP or attacker/defender
/// distinction, so two flags never halve twice. Callers pass the two active
/// occupants' volatiles.
#[must_use]
pub const fn field_sport_halves_power(
    move_type: Type,
    attacker: Volatiles,
    defender: Volatiles,
) -> bool {
    attacker.sport_halves_power(move_type) || defender.sport_halves_power(move_type)
}

impl Volatiles {
    /// The number of end-of-turn ticks before Charge expires.
    pub const CHARGE_TURNS: u8 = 2;

    /// The number of end-of-turn ticks before Yawn's drowsiness expires.
    pub const YAWN_TURNS: u8 = 2;

    /// Whether Charge's Electric-type power boost is active.
    #[must_use]
    pub const fn charged_up(self) -> bool {
        self.charge_timer > 0
    }

    /// Activates Focus Energy.
    pub const fn set_focus_energy(&mut self) {
        self.focus_energy = true;
    }

    /// Marks this battler as identified. `Cmd_setforesight`
    /// (`src/battle_script_commands.c:8502`-`:8505`) unconditionally ORs in
    /// `STATUS2_FORESIGHT`, with no already-set guard and no `Random()`.
    pub const fn set_foresight(&mut self) {
        self.foresight = true;
    }

    /// Activates Defense Curl. `Cmd_setdefensecurlbit`
    /// (`src/battle_script_commands.c:8858`-`:8862`) unconditionally ORs in
    /// `STATUS2_DEFENSE_CURL`, with no already-set guard and no `Random()`.
    pub const fn set_defense_curl(&mut self) {
        self.defense_curl = true;
    }

    /// Latches Flash Fire's boost, reporting whether this activation was the
    /// first. Later activations still cancel the move but add no boost.
    pub const fn activate_flash_fire(&mut self) -> bool {
        let first = !self.flash_fire;
        self.flash_fire = true;
        first
    }

    /// Latches Mud Sport on this battler, reporting whether this activation
    /// was the first. An already-flagged user fails the move
    /// (`Cmd_settypebasedhalvers`, `src/battle_script_commands.c:9764`-
    /// `:9769`); the other battler's flag is not consulted.
    pub const fn activate_mud_sport(&mut self) -> bool {
        let first = !self.mud_sport;
        self.mud_sport = true;
        first
    }

    /// Latches Water Sport on this battler, reporting whether this activation
    /// was the first. An already-flagged user fails the move
    /// (`Cmd_settypebasedhalvers`, `src/battle_script_commands.c:9771`-
    /// `:9778`); the other battler's flag is not consulted.
    pub const fn activate_water_sport(&mut self) -> bool {
        let first = !self.water_sport;
        self.water_sport = true;
        first
    }

    /// Whether the field sport this battler carries halves a move of
    /// `move_type`: Mud Sport halves Electric moves and Water Sport halves
    /// Fire moves (`CalculateBaseDamage`, `src/pokemon.c:3215`-`:3218`). A
    /// move has one type, so at most one of the two checks can match it.
    #[must_use]
    pub const fn sport_halves_power(self, move_type: Type) -> bool {
        (self.mud_sport && matches!(move_type, Type::Electric))
            || (self.water_sport && matches!(move_type, Type::Fire))
    }

    /// Latches the flinch flag.
    pub const fn set_flinched(&mut self) {
        self.flinched = true;
    }

    /// Clears the flinch flag, reporting whether it was set. Both the
    /// canceller that consumes it and the end-of-turn clear use this.
    pub const fn take_flinched(&mut self) -> bool {
        let was_set = self.flinched;
        self.flinched = false;
        was_set
    }

    /// Whether Leech Seed is draining this battler.
    #[must_use]
    pub const fn seeded(self) -> bool {
        self.leech_seed_source.is_some()
    }

    /// Records `seeder` as the slot Leech Seed heals (`STATUS3_LEECHSEED`
    /// with the seeder's battler id, `src/battle_script_commands.c:6733`-
    /// `:6734`).
    pub const fn set_seeded_by(&mut self, seeder: BattlerSide) {
        self.leech_seed_source = Some(seeder);
    }

    /// Whether Attract holds this battler.
    #[must_use]
    pub const fn infatuated(self) -> bool {
        self.infatuated_by.is_some()
    }

    /// Records `attractor` as the slot this battler is infatuated with
    /// (`STATUS2_INFATUATED_WITH`, `src/battle_script_commands.c:7693`).
    pub const fn set_infatuated_by(&mut self, attractor: BattlerSide) {
        self.infatuated_by = Some(attractor);
    }

    /// Ends the infatuation held for `attractor`, which has left the field
    /// (`src/battle_main.c:3195`-`:3200`, `:3277`-`:3280`). An infatuation
    /// held for the other slot stays.
    pub fn clear_infatuation_from(&mut self, attractor: BattlerSide) {
        if self.infatuated_by == Some(attractor) {
            self.infatuated_by = None;
        }
    }

    /// Activates or refreshes Charge.
    pub const fn set_charge(&mut self) {
        self.charge_timer = Self::CHARGE_TURNS;
    }

    /// Advances Charge by one end-of-turn tick.
    pub const fn tick_charge(&mut self) {
        if self.charge_timer > 0 {
            self.charge_timer -= 1;
        }
    }

    /// Whether Yawn's drowsiness is active.
    #[must_use]
    pub const fn drowsy(self) -> bool {
        self.yawn_turns > 0
    }

    /// Makes this battler drowsy for [`Self::YAWN_TURNS`] end-of-turn ticks
    /// (`Cmd_setyawn`, `src/battle_script_commands.c:9352`-`:9364`). The
    /// caller refuses an already-drowsy battler first.
    pub const fn set_yawn(&mut self) {
        self.yawn_turns = Self::YAWN_TURNS;
    }

    /// Advances Yawn by one end-of-turn tick, reporting whether this tick is
    /// the one that expired it (`ENDTURN_YAWN`, `src/battle_util.c:1753`-
    /// `:1771`). An inactive drowsiness reports no transition.
    pub const fn tick_yawn(&mut self) -> bool {
        if self.yawn_turns == 0 {
            return false;
        }
        self.yawn_turns -= 1;
        self.yawn_turns == 0
    }

    /// Whether confusion is active.
    #[must_use]
    pub const fn confused(self) -> bool {
        self.confusion_turns > 0
    }

    /// Activates confusion for `turns` actions.
    pub const fn set_confusion(&mut self, turns: u8) {
        self.confusion_turns = turns;
    }

    /// Advances confusion by one attacker action, reporting whether this
    /// tick is the one that ended it. Ticking an already-inactive confusion
    /// draws nothing and reports no transition, matching
    /// `AtkCanceler_UnableToUseMove`'s own `&&` short-circuit on a zero
    /// duration (`src/battle_util.c:2157`-`:2187`).
    pub const fn tick_confusion(&mut self) -> bool {
        if self.confusion_turns == 0 {
            return false;
        }
        self.confusion_turns -= 1;
        self.confusion_turns == 0
    }
}

/// Confusion's coin draw for a battler whose duration is still active after
/// this action's decrement: reports whether the chosen move is cancelled for
/// a self-hit rather than continuing. `Random() & 1` odd continues the
/// chosen move; even self-hits (`CANCELER_CONFUSED`,
/// `src/battle_util.c:2157`-`:2187`).
///
/// Draws exactly once. Callers must not call this for an inactive or
/// just-expired confusion, which draw nothing.
#[must_use]
pub fn draws_confusion_self_hit(rng: &mut impl BattleRng) -> bool {
    rng.next_u16().is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::{draws_confusion_self_hit, Volatiles};
    use crate::battle::BattlerSide;
    use crate::damage::BattleRng;

    struct FixedRng(u16);
    impl BattleRng for FixedRng {
        fn next_u16(&mut self) -> u16 {
            self.0
        }
    }

    struct CountingRng {
        value: u16,
        draws: u32,
    }
    impl BattleRng for CountingRng {
        fn next_u16(&mut self) -> u16 {
            self.draws += 1;
            self.value
        }
    }

    #[test]
    fn an_even_draw_self_hits_and_an_odd_draw_continues() {
        assert!(draws_confusion_self_hit(&mut FixedRng(0)));
        assert!(draws_confusion_self_hit(&mut FixedRng(2)));
        assert!(!draws_confusion_self_hit(&mut FixedRng(1)));
        assert!(!draws_confusion_self_hit(&mut FixedRng(3)));
    }

    #[test]
    fn the_confusion_coin_draws_exactly_once() {
        let mut rng = CountingRng { value: 1, draws: 0 };
        let _ = draws_confusion_self_hit(&mut rng);
        assert_eq!(rng.draws, 1);
    }

    #[test]
    fn a_fresh_battler_carries_no_volatiles() {
        let volatiles = Volatiles::default();
        assert!(!volatiles.focus_energy);
        assert!(!volatiles.charged_up());
        assert_eq!(volatiles.charge_timer, 0);
        assert!(!volatiles.defense_curl);
        assert!(!volatiles.confused());
        assert_eq!(volatiles.confusion_turns, 0);
        assert!(!volatiles.flinched);
        assert!(!volatiles.seeded());
        assert_eq!(volatiles.leech_seed_source, None);
        assert!(!volatiles.infatuated());
        assert_eq!(volatiles.infatuated_by, None);
        assert_eq!(volatiles.yawn_turns, 0);
    }

    #[test]
    fn flinch_latches_once_and_is_consumed_by_take() {
        let mut volatiles = Volatiles::default();
        assert!(!volatiles.take_flinched(), "nothing to consume yet");
        volatiles.set_flinched();
        volatiles.set_flinched();
        assert!(volatiles.flinched);
        assert!(volatiles.take_flinched());
        assert!(!volatiles.flinched);
        assert!(!volatiles.take_flinched(), "consumed exactly once");
    }

    #[test]
    fn infatuation_remembers_its_attractor_slot() {
        let mut volatiles = Volatiles::default();
        volatiles.set_infatuated_by(BattlerSide::Player);
        assert!(volatiles.infatuated());
        assert_eq!(volatiles.infatuated_by, Some(BattlerSide::Player));
    }

    #[test]
    fn infatuation_clears_only_for_the_attractor_that_left() {
        let mut volatiles = Volatiles::default();
        volatiles.set_infatuated_by(BattlerSide::Player);
        volatiles.clear_infatuation_from(BattlerSide::Enemy);
        assert!(
            volatiles.infatuated(),
            "another slot leaving changes nothing"
        );
        volatiles.clear_infatuation_from(BattlerSide::Player);
        assert!(!volatiles.infatuated());
    }

    #[test]
    fn leech_seed_remembers_its_seeder_slot() {
        let mut volatiles = Volatiles::default();
        volatiles.set_seeded_by(BattlerSide::Enemy);
        assert!(volatiles.seeded());
        assert_eq!(volatiles.leech_seed_source, Some(BattlerSide::Enemy));
    }

    #[test]
    fn yawn_drowsiness_expires_on_the_second_tick() {
        let mut volatiles = Volatiles::default();
        assert!(!volatiles.drowsy());
        assert!(!volatiles.tick_yawn(), "inactive drowsiness never expires");
        volatiles.set_yawn();
        assert_eq!(volatiles.yawn_turns, 2);
        assert!(volatiles.drowsy());
        assert!(!volatiles.tick_yawn(), "first tick leaves one");
        assert_eq!(volatiles.yawn_turns, 1);
        assert!(volatiles.tick_yawn(), "second tick expires");
        assert!(!volatiles.drowsy());
        assert!(!volatiles.tick_yawn(), "and does not underflow");
        assert_eq!(volatiles.yawn_turns, 0);
    }

    #[test]
    fn charge_covers_its_own_turn_and_one_more() {
        let mut volatiles = Volatiles::default();
        volatiles.set_charge();
        assert!(volatiles.charged_up(), "the Charge turn itself");
        volatiles.tick_charge();
        assert!(volatiles.charged_up(), "the turn after");
        volatiles.tick_charge();
        assert!(!volatiles.charged_up(), "and no further");
        volatiles.tick_charge();
        assert_eq!(volatiles.charge_timer, 0);
    }

    #[test]
    fn focus_energy_is_a_latch() {
        let mut volatiles = Volatiles::default();
        volatiles.set_focus_energy();
        assert!(volatiles.focus_energy);
        volatiles.set_focus_energy();
        assert!(volatiles.focus_energy);
    }

    #[test]
    fn defense_curl_is_a_latch() {
        let mut volatiles = Volatiles::default();
        volatiles.set_defense_curl();
        assert!(volatiles.defense_curl);
        volatiles.set_defense_curl();
        assert!(volatiles.defense_curl);
    }

    #[test]
    fn confusion_expires_on_the_tick_that_reaches_zero() {
        let mut volatiles = Volatiles::default();
        volatiles.set_confusion(2);
        assert!(volatiles.confused());
        assert!(!volatiles.tick_confusion(), "one turn remains after this");
        assert!(volatiles.confused());
        assert!(volatiles.tick_confusion(), "this tick reaches zero");
        assert!(!volatiles.confused());
        assert_eq!(volatiles.confusion_turns, 0);
    }

    #[test]
    fn ticking_inactive_confusion_reports_no_transition() {
        let mut volatiles = Volatiles::default();
        assert!(!volatiles.tick_confusion());
        assert!(!volatiles.confused());
    }

    #[test]
    fn set_confusion_refreshes_an_already_active_duration() {
        let mut volatiles = Volatiles::default();
        volatiles.set_confusion(1);
        volatiles.set_confusion(3);
        assert_eq!(volatiles.confusion_turns, 3);
    }
}
