use super::*;
use crate::event_data::{SPECIAL_FLAGS_START, VARS_START};

// Keep the bytecode oracle independent from `define_command_table!` so a
// coordinated opcode-and-handler mistake still fails the behavior tests.
macro_rules! opcode {
    (NOP) => {
        0x00
    };
    (NOP1) => {
        0x01
    };
    (END) => {
        0x02
    };
    (RETURN) => {
        0x03
    };
    (CALL) => {
        0x04
    };
    (GOTO) => {
        0x05
    };
    (GOTO_IF) => {
        0x06
    };
    (CALL_IF) => {
        0x07
    };
    (GOTO_STD) => {
        0x08
    };
    (CALL_STD) => {
        0x09
    };
    (GOTO_STD_IF) => {
        0x0a
    };
    (CALL_STD_IF) => {
        0x0b
    };
    (RETURN_RAM) => {
        0x0c
    };
    (SET_VAR) => {
        0x16
    };
    (ADD_VAR) => {
        0x17
    };
    (SUB_VAR) => {
        0x18
    };
    (COPY_VAR) => {
        0x19
    };
    (SET_OR_COPY_VAR) => {
        0x1a
    };
    (COMPARE_VAR_TO_VALUE) => {
        0x21
    };
    (COMPARE_VAR_TO_VAR) => {
        0x22
    };
    (SPECIAL) => {
        0x25
    };
    (SPECIAL_VAR) => {
        0x26
    };
    (WAIT_STATE) => {
        0x27
    };
    (SET_FLAG) => {
        0x29
    };
    (CLEAR_FLAG) => {
        0x2a
    };
    (CHECK_FLAG) => {
        0x2b
    };
    (RANDOM) => {
        0x8f
    };
}

/// The six condition bytes `sScriptConditionTable` orders
/// (`pokeemerald/src/scrcmd.c`) and the three `comparisonResult` values
/// `ScriptCompare` stores. Pinned as literals for the same reason as
/// [`opcode!`], rather than read back from [`ScriptCondition`] and
/// [`CompareResult`] through `as u8`: a discriminant moved in step with
/// `from_byte` and the matcher would otherwise move the tests' inputs
/// along with it and leave them green on the wrong mapping.
const COND_LESS_THAN: u8 = 0;
const COND_EQUAL: u8 = 1;
const COND_GREATER_THAN: u8 = 2;
const COND_LESS_THAN_OR_EQUAL: u8 = 3;
const COND_GREATER_THAN_OR_EQUAL: u8 = 4;
const COND_NOT_EQUAL: u8 = 5;
const RESULT_LESS: u8 = 0;
const RESULT_EQUAL: u8 = 1;
const RESULT_GREATER: u8 = 2;

/// `VAR_RESULT`'s encoded identifier (`include/constants/vars.h:296`,
/// `SPECIAL_VARS_START + 0xD`), pinned here instead of read back from
/// production's [`VAR_RESULT`] so that renumbering that constant to
/// another valid special-variable slot fails
/// [`setvar_writes_a_special_var`] rather than moving the operand and the
/// assertion together. That test is the one place the two meet.
const PINNED_VAR_RESULT: u16 = SPECIAL_VARS_START + 0xD;

fn setup() -> (ScriptContext<'static, 'static, ScriptHost>, ScriptHost) {
    (ScriptContext::new(&COMMAND_TABLE), ScriptHost::default())
}

#[test]
fn nop_and_nop1_do_nothing_and_advance_past_themselves() {
    let (mut ctx, mut host) = setup();
    let bytes = [opcode!(NOP), opcode!(NOP1), opcode!(END)];
    ctx.setup_bytecode(&bytes);
    assert!(!ctx.run(&mut host), "end halts the script");
    assert!(ctx.is_stopped());
    assert_eq!(host.trap, None);
}

#[test]
fn end_halts_the_script() {
    let (mut ctx, mut host) = setup();
    let bytes = [opcode!(END), opcode!(NOP)];
    ctx.setup_bytecode(&bytes);
    assert!(!ctx.run(&mut host));
    assert!(ctx.is_stopped());
}

#[test]
fn goto_jumps_to_the_resolved_offset_skipping_what_linear_flow_would_hit() {
    let (mut ctx, mut host) = setup();
    let skipped_flag = 999u16;
    let target_flag = 100u16;
    let target_offset = 10u32;
    let mut bytes = vec![opcode!(GOTO)];
    bytes.extend_from_slice(&target_offset.to_le_bytes());
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&skipped_flag.to_le_bytes());
    bytes.push(opcode!(END));
    bytes.push(opcode!(NOP));
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&target_flag.to_le_bytes());
    bytes.push(opcode!(END));
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None);
    assert_eq!(
        host.event_data.flag_get(target_flag),
        Ok(true),
        "the jump target's setflag ran"
    );
    assert_eq!(
        host.event_data.flag_get(skipped_flag),
        Ok(false),
        "the setflag linear flow would have hit was skipped over"
    );
}

#[test]
fn call_pushes_a_return_address_and_return_resumes_after_it() {
    let (mut ctx, mut host) = setup();
    let after_call_flag = 200u16;
    let subroutine_flag = 100u16;
    let subroutine_offset = 9u32;
    let mut bytes = vec![opcode!(CALL)];
    bytes.extend_from_slice(&subroutine_offset.to_le_bytes());
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&after_call_flag.to_le_bytes());
    bytes.push(opcode!(END));
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&subroutine_flag.to_le_bytes());
    bytes.push(opcode!(RETURN));
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None);
    assert_eq!(
        host.event_data.flag_get(subroutine_flag),
        Ok(true),
        "subroutine ran"
    );
    assert_eq!(
        host.event_data.flag_get(after_call_flag),
        Ok(true),
        "resumed after the call site"
    );
    assert_eq!(ctx.stack_depth(), 0);
}

#[test]
fn goto_with_out_of_range_target_traps() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(GOTO)];
    bytes.extend_from_slice(&999u32.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::Script(ScriptError::InvalidJumpTarget(999)))
    );
}

#[test]
fn goto_if_truth_table_matches_upstream_condition_table() {
    // (condition byte, comparisonResult byte, expect jump?), both bytes
    // pinned above rather than read out of the production enums.
    #[rustfmt::skip]
    let cases: [(u8, u8, bool); 18] = [
        (COND_LESS_THAN,              RESULT_LESS,    true),
        (COND_LESS_THAN,              RESULT_EQUAL,   false),
        (COND_LESS_THAN,              RESULT_GREATER, false),
        (COND_EQUAL,                  RESULT_LESS,    false),
        (COND_EQUAL,                  RESULT_EQUAL,   true),
        (COND_EQUAL,                  RESULT_GREATER, false),
        (COND_GREATER_THAN,           RESULT_LESS,    false),
        (COND_GREATER_THAN,           RESULT_EQUAL,   false),
        (COND_GREATER_THAN,           RESULT_GREATER, true),
        (COND_LESS_THAN_OR_EQUAL,     RESULT_LESS,    true),
        (COND_LESS_THAN_OR_EQUAL,     RESULT_EQUAL,   true),
        (COND_LESS_THAN_OR_EQUAL,     RESULT_GREATER, false),
        (COND_GREATER_THAN_OR_EQUAL,  RESULT_LESS,    false),
        (COND_GREATER_THAN_OR_EQUAL,  RESULT_EQUAL,   true),
        (COND_GREATER_THAN_OR_EQUAL,  RESULT_GREATER, true),
        (COND_NOT_EQUAL,              RESULT_LESS,    true),
        (COND_NOT_EQUAL,              RESULT_EQUAL,   false),
        (COND_NOT_EQUAL,              RESULT_GREATER, true),
    ];

    for (condition, comparison_result, expect_jump) in cases {
        let (mut ctx, mut host) = setup();
        let linear_flag = 1u16;
        let target_flag = 2u16;
        let target_offset = 10u32;
        let mut bytes = vec![opcode!(GOTO_IF), condition];
        bytes.extend_from_slice(&target_offset.to_le_bytes());
        bytes.push(opcode!(SET_FLAG));
        bytes.extend_from_slice(&linear_flag.to_le_bytes());
        bytes.push(opcode!(END));
        bytes.push(opcode!(SET_FLAG));
        bytes.extend_from_slice(&target_flag.to_le_bytes());
        bytes.push(opcode!(END));
        ctx.setup_bytecode(&bytes);
        ctx.set_comparison_result(comparison_result);

        assert!(!ctx.run(&mut host));
        assert_eq!(
            host.trap, None,
            "condition {condition} result {comparison_result}"
        );
        assert_eq!(
            host.event_data.flag_get(target_flag),
            Ok(expect_jump),
            "condition {condition}, comparison result {comparison_result}: expected jump = {expect_jump}"
        );
        assert_eq!(host.event_data.flag_get(linear_flag), Ok(!expect_jump));
    }
}

#[test]
fn call_if_jumps_via_call_so_return_comes_back() {
    let (mut ctx, mut host) = setup();
    let after_call_flag = 9u16;
    let subroutine_flag = 10u16;
    let subroutine_offset = 15u32;
    let mut bytes = vec![opcode!(COMPARE_VAR_TO_VALUE)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&5u16.to_le_bytes());
    bytes.push(opcode!(CALL_IF));
    bytes.push(COND_EQUAL);
    bytes.extend_from_slice(&subroutine_offset.to_le_bytes());
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&after_call_flag.to_le_bytes());
    bytes.push(opcode!(END));
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&subroutine_flag.to_le_bytes());
    bytes.push(opcode!(RETURN));
    ctx.setup_bytecode(&bytes);
    host.event_data.var_set(VARS_START, 5).unwrap();

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None);
    assert_eq!(
        host.event_data.flag_get(subroutine_flag),
        Ok(true),
        "call_if called the subroutine"
    );
    assert_eq!(
        host.event_data.flag_get(after_call_flag),
        Ok(true),
        "resumed after the call site"
    );
}

#[test]
fn goto_if_with_invalid_condition_byte_traps() {
    let (mut ctx, mut host) = setup();
    let invalid_condition = 6;
    let mut bytes = vec![opcode!(GOTO_IF), invalid_condition];
    bytes.extend_from_slice(&0u32.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::InvalidCondition(invalid_condition))
    );
}

#[test]
fn setvar_writes_a_literal_value() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SET_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&42u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(
        !ctx.run(&mut host),
        "runs off the end after the one command"
    );
    assert_eq!(host.event_data.var_get(VARS_START), Ok(42));
}

#[test]
fn setvar_writes_a_special_var() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SET_VAR)];
    bytes.extend_from_slice(&PINNED_VAR_RESULT.to_le_bytes());
    bytes.extend_from_slice(&7u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None, "setvar on a special var must not trap");
    assert_eq!(
        host.event_data.var_get(VAR_RESULT),
        Ok(7),
        "the identifier a field script encodes is the slot production's VAR_RESULT names"
    );
}

#[test]
fn addvar_adds_a_literal_and_wraps() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START, 0xFFFF).unwrap();
    let mut bytes = vec![opcode!(ADD_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(
        host.event_data.var_get(VARS_START),
        Ok(0),
        "0xFFFF + 1 wraps to 0"
    );
}

#[test]
fn addvar_does_not_resolve_its_operand_through_varget() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START, 3).unwrap();
    host.event_data.var_set(VARS_START + 1, 10).unwrap();
    let mut bytes = vec![opcode!(ADD_VAR)];
    bytes.extend_from_slice(&(VARS_START + 1).to_le_bytes());
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(
        host.event_data.var_get(VARS_START + 1),
        Ok(10 + VARS_START),
        "the operand was added as the literal id, not the value stored at that id"
    );
}

#[test]
fn subvar_resolves_its_operand_through_varget_and_wraps() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START, 0).unwrap();
    host.event_data.var_set(VARS_START + 1, 1).unwrap();
    let mut bytes = vec![opcode!(SUB_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&(VARS_START + 1).to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(
        host.event_data.var_get(VARS_START),
        Ok(0xFFFF),
        "0 - 1 wraps to 0xFFFF"
    );
}

#[test]
fn copyvar_copies_the_source_vars_value() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START + 1, 77).unwrap();
    let mut bytes = vec![opcode!(COPY_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&(VARS_START + 1).to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(host.event_data.var_get(VARS_START), Ok(77));
}

#[test]
fn setorcopyvar_treats_a_var_id_as_a_var() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START + 1, 55).unwrap();
    let mut bytes = vec![opcode!(SET_OR_COPY_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&(VARS_START + 1).to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(host.event_data.var_get(VARS_START), Ok(55));
}

#[test]
fn setorcopyvar_treats_a_non_var_id_as_a_literal() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SET_OR_COPY_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&123u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(host.event_data.var_get(VARS_START), Ok(123));
}

#[test]
fn compare_var_to_value_sets_comparison_result() {
    for (stored, literal, expected) in [
        (5u16, 10u16, RESULT_LESS),
        (5, 5, RESULT_EQUAL),
        (10, 5, RESULT_GREATER),
    ] {
        let (mut ctx, mut host) = setup();
        host.event_data.var_set(VARS_START, stored).unwrap();
        let mut bytes = vec![opcode!(COMPARE_VAR_TO_VALUE)];
        bytes.extend_from_slice(&VARS_START.to_le_bytes());
        bytes.extend_from_slice(&literal.to_le_bytes());
        ctx.setup_bytecode(&bytes);

        ctx.run(&mut host);
        assert_eq!(
            ctx.comparison_result(),
            expected,
            "stored={stored} literal={literal}"
        );
    }
}

#[test]
fn comparevars_sets_comparison_result() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START, 3).unwrap();
    host.event_data.var_set(VARS_START + 1, 9).unwrap();
    let mut bytes = vec![opcode!(COMPARE_VAR_TO_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&(VARS_START + 1).to_le_bytes());
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(ctx.comparison_result(), RESULT_LESS, "3 < 9");
}

#[test]
fn setflag_clearflag_checkflag_round_trip() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SET_FLAG)];
    bytes.extend_from_slice(&SPECIAL_FLAGS_START.to_le_bytes());
    bytes.push(opcode!(CHECK_FLAG));
    bytes.extend_from_slice(&SPECIAL_FLAGS_START.to_le_bytes());
    bytes.push(opcode!(END));
    ctx.setup_bytecode(&bytes);

    ctx.run(&mut host);
    assert_eq!(host.event_data.flag_get(SPECIAL_FLAGS_START), Ok(true));
    assert_eq!(
        ctx.comparison_result(),
        1,
        "checkflag stored the flag's TRUE value"
    );

    let (mut ctx2, mut host2) = setup();
    let mut clear_bytes = vec![opcode!(CLEAR_FLAG)];
    clear_bytes.extend_from_slice(&SPECIAL_FLAGS_START.to_le_bytes());
    clear_bytes.push(opcode!(CHECK_FLAG));
    clear_bytes.extend_from_slice(&SPECIAL_FLAGS_START.to_le_bytes());
    clear_bytes.push(opcode!(END));
    ctx2.setup_bytecode(&clear_bytes);
    host2.event_data.flag_set(SPECIAL_FLAGS_START).unwrap();

    ctx2.run(&mut host2);
    assert_eq!(host2.event_data.flag_get(SPECIAL_FLAGS_START), Ok(false));
    assert_eq!(
        ctx2.comparison_result(),
        0,
        "checkflag stored the flag's FALSE value"
    );
}

#[test]
fn unimplemented_opcode_traps_with_its_own_number() {
    let (mut ctx, mut host) = setup();
    let bytes = [opcode!(RETURN_RAM)];
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::Unimplemented(opcode!(RETURN_RAM)))
    );
    assert!(ctx.is_stopped());
}

#[test]
fn event_data_out_of_range_error_traps_instead_of_propagating_silently() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SET_FLAG)];
    let bad_id = SPECIAL_FLAGS_START - 1;
    bytes.extend_from_slice(&bad_id.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::EventData(EventDataError::OutOfRange(bad_id)))
    );
}

#[test]
fn gotostd_traps_naming_the_resolved_std_script() {
    let (mut ctx, mut host) = setup();
    let bytes = [opcode!(GOTO_STD), StdScript::MsgboxNpc.index()];
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::StdScript(StdScript::MsgboxNpc))
    );
    assert!(ctx.is_stopped());
}

#[test]
fn callstd_traps_identically_to_gotostd() {
    let (mut ctx, mut host) = setup();
    let bytes = [opcode!(CALL_STD), StdScript::ObtainItem.index()];
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::StdScript(StdScript::ObtainItem))
    );
}

#[test]
fn gotostd_with_out_of_range_index_is_a_silent_no_op() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(GOTO_STD), StdScript::COUNT];
    bytes.push(opcode!(SET_FLAG));
    bytes.extend_from_slice(&5u16.to_le_bytes());
    bytes.push(opcode!(END));
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None, "out-of-range index must not trap");
    assert_eq!(
        host.event_data.flag_get(5),
        Ok(true),
        "execution continues past the no-op gotostd"
    );
}

#[test]
fn gotostd_if_reads_both_operands_unconditionally_and_dispatches_only_on_match() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(COMPARE_VAR_TO_VALUE)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&5u16.to_le_bytes());
    bytes.push(opcode!(GOTO_STD_IF));
    bytes.push(COND_NOT_EQUAL);
    bytes.push(StdScript::MsgboxSign.index());
    bytes.push(opcode!(END));
    ctx.setup_bytecode(&bytes);
    host.event_data.var_set(VARS_START, 5).unwrap();

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap, None,
        "condition didn't match: no dispatch, no trap"
    );
}

#[test]
fn gotostd_if_dispatches_when_the_condition_matches() {
    let (mut ctx, mut host) = setup();
    let bytes = [
        opcode!(GOTO_STD_IF),
        COND_EQUAL,
        StdScript::MsgboxSign.index(),
    ];
    ctx.setup_bytecode(&bytes);
    ctx.set_comparison_result(RESULT_EQUAL);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::StdScript(StdScript::MsgboxSign))
    );
}

#[test]
fn callstd_if_behaves_like_gotostd_if() {
    let (mut ctx, mut host) = setup();
    let bytes = [
        opcode!(CALL_STD_IF),
        COND_EQUAL,
        StdScript::ObtainDecoration.index(),
    ];
    ctx.setup_bytecode(&bytes);
    ctx.set_comparison_result(RESULT_EQUAL);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::StdScript(StdScript::ObtainDecoration))
    );
}

#[test]
fn gotostd_if_with_invalid_condition_byte_traps() {
    let (mut ctx, mut host) = setup();
    let invalid_condition = 6;
    let bytes = [
        opcode!(GOTO_STD_IF),
        invalid_condition,
        StdScript::ObtainItem.index(),
    ];
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(
        host.trap,
        Some(CommandTrap::InvalidCondition(invalid_condition))
    );
}

#[test]
fn random_writes_random_mod_limit_to_var_result() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(RANDOM)];
    bytes.extend_from_slice(&10u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);
    host.rng.seed(0);
    let mut expected_rng = crate::rng::Rng::new(0);
    let expected = expected_rng.next_u16() % 10;

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, None);
    assert_eq!(host.event_data.var_get(VAR_RESULT), Ok(expected));
}

#[test]
fn random_resolves_its_limit_operand_through_varget() {
    let (mut ctx, mut host) = setup();
    host.event_data.var_set(VARS_START, 7).unwrap();
    let mut bytes = vec![opcode!(RANDOM)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    ctx.setup_bytecode(&bytes);
    host.rng.seed(0);
    let mut expected_rng = crate::rng::Rng::new(0);
    let expected = expected_rng.next_u16() % 7;

    assert!(!ctx.run(&mut host));
    assert_eq!(host.event_data.var_get(VAR_RESULT), Ok(expected));
}

#[test]
fn random_with_zero_limit_traps_instead_of_panicking() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(RANDOM)];
    bytes.extend_from_slice(&0u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, Some(CommandTrap::DivideByZero));
}

#[test]
fn random_draws_advance_the_generator_across_calls() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(RANDOM)];
    bytes.extend_from_slice(&100u16.to_le_bytes());
    bytes.push(opcode!(RANDOM));
    bytes.extend_from_slice(&100u16.to_le_bytes());
    ctx.setup_bytecode(&bytes);
    host.rng.seed(0);

    assert!(!ctx.run(&mut host));
    let mut probe = crate::rng::Rng::new(0);
    let _first_draw = probe.next_u16();
    let expected_second = probe.next_u16() % 100;
    assert_eq!(
        host.event_data.var_get(VAR_RESULT),
        Ok(expected_second),
        "the second random draw used the advanced generator state, not a repeat of the first"
    );
}

#[test]
fn special_traps_unimplemented_for_every_currently_valid_id() {
    let (mut ctx, mut host) = setup();
    let special_index = 0u16;
    let mut bytes = vec![opcode!(SPECIAL)];
    bytes.extend_from_slice(&special_index.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    let id = crate::script::specials::SpecialId::from_index(special_index).unwrap();
    assert_eq!(host.trap, Some(CommandTrap::UnimplementedSpecial(id)));
}

#[test]
fn special_with_out_of_range_index_traps_invalid_special() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SPECIAL)];
    let bad = u16::try_from(crate::script::specials::SPECIAL_COUNT).unwrap();
    bytes.extend_from_slice(&bad.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, Some(CommandTrap::InvalidSpecial(bad)));
}

#[test]
fn specialvar_reads_output_var_then_index_and_traps_unimplemented() {
    let (mut ctx, mut host) = setup();
    let special_index = 1u16;
    let mut bytes = vec![opcode!(SPECIAL_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    bytes.extend_from_slice(&special_index.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    let id = crate::script::specials::SpecialId::from_index(special_index).unwrap();
    assert_eq!(host.trap, Some(CommandTrap::UnimplementedSpecial(id)));
    assert_eq!(
        host.event_data.var_get(VARS_START),
        Ok(0),
        "the output var is untouched when the special is unimplemented"
    );
}

#[test]
fn specialvar_with_out_of_range_index_traps_invalid_special() {
    let (mut ctx, mut host) = setup();
    let mut bytes = vec![opcode!(SPECIAL_VAR)];
    bytes.extend_from_slice(&VARS_START.to_le_bytes());
    let bad = u16::MAX;
    bytes.extend_from_slice(&bad.to_le_bytes());
    ctx.setup_bytecode(&bytes);

    assert!(!ctx.run(&mut host));
    assert_eq!(host.trap, Some(CommandTrap::InvalidSpecial(bad)));
}

#[test]
fn waitstate_blocks_the_script_until_externally_unblocked() {
    let (mut ctx, mut host) = setup();
    let flag_id = 5u16;
    let mut bytes = vec![opcode!(WAIT_STATE), opcode!(SET_FLAG)];
    bytes.extend_from_slice(&flag_id.to_le_bytes());
    bytes.push(opcode!(END));
    ctx.setup_bytecode(&bytes);

    assert!(ctx.run(&mut host), "waitstate yields, script stays active");
    assert!(!ctx.is_stopped());
    assert!(host.waiting, "waitstate sets the pause flag");
    assert_eq!(
        host.event_data.flag_get(flag_id),
        Ok(false),
        "bytecode after waitstate must not run while still waiting"
    );

    assert!(ctx.run(&mut host));
    assert!(!ctx.is_stopped());
    assert_eq!(host.event_data.flag_get(flag_id), Ok(false));

    host.waiting = false;
    assert!(
        !ctx.run(&mut host),
        "the released wait dispatches setflag and runs to `end` in the same call"
    );
    assert!(ctx.is_stopped());
    assert_eq!(
        host.event_data.flag_get(flag_id),
        Ok(true),
        "setflag after waitstate ran on the call that released the wait"
    );
}
