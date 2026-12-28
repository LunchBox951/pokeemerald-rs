//! `BattlePalace_TryEscapeStatus`: how a Battle Palace battler that cannot act
//! recovers from sleep or freeze (`pokeemerald/src/battle_util2.c:124`-`:215`).
//!
//! The helper only decides. The Uproar scan, running the selected battle script
//! and sending the status to the controller belong to the caller.

use assets::AbilityId;

use crate::damage::BattleRng;
use crate::status1::{draw_freeze_canceller, tick_sleep, FreezeCanceller, SleepTick, Status1};

/// Where a recovery attempt starts or resumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PalaceStatusPhase {
    /// The sleep check, upstream's phase 0.
    Sleep,
    /// The freeze check, upstream's phase 1.
    Freeze,
    /// Nothing left to check, upstream's phase 2.
    Done,
}

/// The battle script a recovery attempt selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PalaceStatusScript {
    /// `BattleScript_MoveUsedIsAsleep`.
    IsAsleep,
    /// `BattleScript_MoveUsedWokeUp`.
    WokeUp,
    /// `BattleScript_MoveUsedIsFrozen`.
    IsFrozen,
    /// `BattleScript_MoveUsedUnfroze`.
    Unfroze,
}

/// The message-table entry a recovery attempt chooses for its script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PalaceStatusMessage {
    /// `B_MSG_WOKE_UP`.
    WokeUp,
    /// `B_MSG_WOKE_UP_UPROAR`.
    WokeUpUproar,
    /// `B_MSG_DEFROSTED`.
    Defrosted,
}

/// What one recovery attempt decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PalaceStatusResult {
    /// The battler's primary status afterwards.
    pub status1: Status1,
    /// Whether the battler still has Nightmare.
    pub nightmare: bool,
    /// The selected script, or `None` for a battler with nothing to recover
    /// from in the phases checked.
    pub script: Option<PalaceStatusScript>,
    /// The chosen message, or `None` when upstream leaves the chooser unwritten.
    pub message_choice: Option<PalaceStatusMessage>,
    /// The phase the next attempt resumes from.
    pub next_phase: PalaceStatusPhase,
    /// Whether upstream sends `status1` to the controller, which it does for
    /// every selected script, changed status or not.
    pub update_controller_status: bool,
}

/// Runs one recovery attempt from `phase`, stopping after the first phase that
/// finds its status.
///
/// `uproar_wakes` is the verdict of upstream's `UproarWakeUpCheck` for this
/// battler, not merely whether an Uproar is active. Only a frozen battler
/// draws, exactly once.
#[must_use]
pub fn try_escape_status(
    status1: Status1,
    nightmare: bool,
    ability: AbilityId,
    phase: PalaceStatusPhase,
    uproar_wakes: bool,
    rng: &mut impl BattleRng,
) -> PalaceStatusResult {
    let status1 = status1.normalised();
    let recovery = |status1, nightmare, script, message_choice, next_phase| PalaceStatusResult {
        status1,
        nightmare,
        script: Some(script),
        message_choice,
        next_phase,
        update_controller_status: true,
    };

    if phase == PalaceStatusPhase::Sleep && status1.is_asleep() {
        let woke = |message| {
            recovery(
                Status1::Healthy,
                false,
                PalaceStatusScript::WokeUp,
                Some(message),
                PalaceStatusPhase::Freeze,
            )
        };
        if uproar_wakes {
            return woke(PalaceStatusMessage::WokeUpUproar);
        }
        match tick_sleep(status1, ability) {
            SleepTick::WokeUp => return woke(PalaceStatusMessage::WokeUp),
            SleepTick::StillAsleep(status1) => {
                return recovery(
                    status1,
                    nightmare,
                    PalaceStatusScript::IsAsleep,
                    None,
                    PalaceStatusPhase::Freeze,
                );
            }
            SleepTick::NotAsleep => {}
        }
    }

    if phase != PalaceStatusPhase::Done && status1.is_frozen() {
        // No move is being attempted, so none can thaw its user.
        return match draw_freeze_canceller(status1, false, rng) {
            FreezeCanceller::Thawed => recovery(
                Status1::Healthy,
                nightmare,
                PalaceStatusScript::Unfroze,
                Some(PalaceStatusMessage::Defrosted),
                PalaceStatusPhase::Done,
            ),
            FreezeCanceller::NotFrozen
            | FreezeCanceller::FrozenSolid
            | FreezeCanceller::ThawsWithMove => recovery(
                status1,
                nightmare,
                PalaceStatusScript::IsFrozen,
                None,
                PalaceStatusPhase::Done,
            ),
        };
    }

    PalaceStatusResult {
        status1,
        nightmare,
        script: None,
        message_choice: None,
        next_phase: PalaceStatusPhase::Done,
        update_controller_status: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        try_escape_status, PalaceStatusMessage, PalaceStatusPhase, PalaceStatusResult,
        PalaceStatusScript,
    };
    use crate::script_rng::SequenceRng;
    use crate::status1::Status1;
    use assets::AbilityId;

    fn asleep(turns: u8) -> Status1 {
        Status1::Asleep { turns }
    }

    fn no_outcome(status1: Status1, nightmare: bool) -> PalaceStatusResult {
        PalaceStatusResult {
            status1,
            nightmare,
            script: None,
            message_choice: None,
            next_phase: PalaceStatusPhase::Done,
            update_controller_status: false,
        }
    }

    fn still_asleep(turns: u8, nightmare: bool) -> PalaceStatusResult {
        PalaceStatusResult {
            status1: asleep(turns),
            nightmare,
            script: Some(PalaceStatusScript::IsAsleep),
            message_choice: None,
            next_phase: PalaceStatusPhase::Freeze,
            update_controller_status: true,
        }
    }

    fn woke(message: PalaceStatusMessage) -> PalaceStatusResult {
        PalaceStatusResult {
            status1: Status1::Healthy,
            nightmare: false,
            script: Some(PalaceStatusScript::WokeUp),
            message_choice: Some(message),
            next_phase: PalaceStatusPhase::Freeze,
            update_controller_status: true,
        }
    }

    /// Runs one attempt that must not draw.
    fn attempt_without_a_draw(
        status1: Status1,
        nightmare: bool,
        ability: AbilityId,
        phase: PalaceStatusPhase,
        uproar_wakes: bool,
    ) -> PalaceStatusResult {
        let mut rng = SequenceRng::new([]);
        try_escape_status(status1, nightmare, ability, phase, uproar_wakes, &mut rng)
    }

    #[test]
    fn the_sleep_counter_drops_by_one_or_two_without_underflow_and_stops_at_the_freeze_phase() {
        // Turns left afterwards for counters 1..=7; zero is a wake-up.
        for (ability, remaining) in [
            (AbilityId::NONE, [0, 1, 2, 3, 4, 5, 6]),
            (AbilityId::EARLY_BIRD, [0, 0, 1, 2, 3, 4, 5]),
        ] {
            for (turns, left) in (1..=7).zip(remaining) {
                let expected = if left == 0 {
                    woke(PalaceStatusMessage::WokeUp)
                } else {
                    still_asleep(left, true)
                };
                assert_eq!(
                    attempt_without_a_draw(
                        asleep(turns),
                        true,
                        ability,
                        PalaceStatusPhase::Sleep,
                        false,
                    ),
                    expected,
                    "ability {ability:?}, turns {turns}"
                );
            }
            assert_eq!(
                attempt_without_a_draw(asleep(0), true, ability, PalaceStatusPhase::Sleep, false),
                no_outcome(Status1::Healthy, true),
                "a cleared sleep counter is not asleep"
            );
        }
    }

    #[test]
    fn a_still_asleep_battler_without_nightmare_does_not_gain_it() {
        assert_eq!(
            attempt_without_a_draw(
                asleep(3),
                false,
                AbilityId::NONE,
                PalaceStatusPhase::Sleep,
                false,
            ),
            still_asleep(2, false)
        );
    }

    #[test]
    fn an_uproar_wake_takes_priority_over_the_counter() {
        for ability in [AbilityId::NONE, AbilityId::EARLY_BIRD] {
            for turns in [1, 7] {
                for nightmare in [false, true] {
                    assert_eq!(
                        attempt_without_a_draw(
                            asleep(turns),
                            nightmare,
                            ability,
                            PalaceStatusPhase::Sleep,
                            true,
                        ),
                        woke(PalaceStatusMessage::WokeUpUproar)
                    );
                }
            }
        }
    }

    #[test]
    fn an_uproar_does_nothing_for_a_battler_that_is_not_asleep() {
        for status1 in [Status1::Healthy, asleep(0)] {
            assert_eq!(
                attempt_without_a_draw(
                    status1,
                    true,
                    AbilityId::NONE,
                    PalaceStatusPhase::Sleep,
                    true,
                ),
                no_outcome(Status1::Healthy, true)
            );
        }
    }

    #[test]
    fn a_battler_neither_asleep_nor_frozen_reaches_the_last_phase() {
        for status1 in [
            Status1::Healthy,
            Status1::Paralysed,
            Status1::Poisoned,
            Status1::Burned,
            Status1::BadPoisoned { counter: 0 },
            Status1::BadPoisoned { counter: 15 },
        ] {
            for phase in [PalaceStatusPhase::Sleep, PalaceStatusPhase::Freeze] {
                assert_eq!(
                    attempt_without_a_draw(status1, true, AbilityId::NONE, phase, false),
                    no_outcome(status1, true)
                );
            }
        }
    }

    #[test]
    fn the_freeze_phase_does_not_revisit_sleep() {
        assert_eq!(
            attempt_without_a_draw(
                asleep(3),
                true,
                AbilityId::NONE,
                PalaceStatusPhase::Freeze,
                true,
            ),
            no_outcome(asleep(3), true)
        );
    }

    #[test]
    fn the_last_phase_does_nothing() {
        for status1 in [Status1::Healthy, asleep(3), Status1::Frozen] {
            assert_eq!(
                attempt_without_a_draw(
                    status1,
                    true,
                    AbilityId::NONE,
                    PalaceStatusPhase::Done,
                    true,
                ),
                no_outcome(status1, true)
            );
        }
    }

    #[test]
    fn a_frozen_battler_draws_once_and_thaws_on_a_full_word_divisible_by_five() {
        // 256 and 260 give the opposite verdict if only the low byte is read.
        for (draw, thaws) in [
            (0, true),
            (1, false),
            (2, false),
            (3, false),
            (4, false),
            (0x0100, false),
            (0x0104, true),
            (u16::MAX, true),
        ] {
            let expected = |nightmare| PalaceStatusResult {
                status1: if thaws {
                    Status1::Healthy
                } else {
                    Status1::Frozen
                },
                nightmare,
                script: Some(if thaws {
                    PalaceStatusScript::Unfroze
                } else {
                    PalaceStatusScript::IsFrozen
                }),
                message_choice: thaws.then_some(PalaceStatusMessage::Defrosted),
                next_phase: PalaceStatusPhase::Done,
                update_controller_status: true,
            };
            for phase in [PalaceStatusPhase::Sleep, PalaceStatusPhase::Freeze] {
                for (nightmare, uproar_wakes) in [(false, true), (true, false)] {
                    let mut rng = SequenceRng::new([draw]);
                    let result = try_escape_status(
                        Status1::Frozen,
                        nightmare,
                        AbilityId::EARLY_BIRD,
                        phase,
                        uproar_wakes,
                        &mut rng,
                    );
                    assert_eq!(result, expected(nightmare), "draw {draw}");
                    rng.assert_exhausted();
                }
            }
        }
    }

    #[test]
    fn a_recovered_or_held_battler_resumes_without_a_second_outcome_or_draw() {
        for (turns, uproar_wakes) in [(1, false), (3, true)] {
            let woken = attempt_without_a_draw(
                asleep(turns),
                true,
                AbilityId::NONE,
                PalaceStatusPhase::Sleep,
                uproar_wakes,
            );
            assert_eq!(
                attempt_without_a_draw(
                    woken.status1,
                    woken.nightmare,
                    AbilityId::NONE,
                    woken.next_phase,
                    uproar_wakes,
                ),
                no_outcome(Status1::Healthy, false)
            );
        }
        for draw in [0, 1] {
            let mut rng = SequenceRng::new([draw]);
            let first = try_escape_status(
                Status1::Frozen,
                false,
                AbilityId::NONE,
                PalaceStatusPhase::Sleep,
                false,
                &mut rng,
            );
            assert_eq!(
                attempt_without_a_draw(
                    first.status1,
                    first.nightmare,
                    AbilityId::NONE,
                    first.next_phase,
                    false,
                ),
                no_outcome(first.status1, false)
            );
            rng.assert_exhausted();
        }
    }
}
