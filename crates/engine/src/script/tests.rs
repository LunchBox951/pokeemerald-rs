use super::*;

#[derive(Debug, Default)]
struct TestHost {
    ticks: u32,
}

fn command_noop(_ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
    false
}

fn command_yield(_ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
    true
}

fn command_increment(ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
    ctx.data_mut()[0] += 1;
    false
}

fn command_tick_host(_ctx: &mut ScriptContext<'_, '_, TestHost>, host: &mut TestHost) -> bool {
    host.ticks += 1;
    false
}

#[test]
fn sequential_dispatch_runs_commands_in_order_until_yield() {
    const INCREMENT: u8 = 0;
    const YIELD: u8 = 1;
    let commands: &[Command<TestHost>] = &[command_increment, command_yield];
    let bytecode = [INCREMENT, INCREMENT, INCREMENT, YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(context.run(&mut host), "should yield, not stop");
    assert_eq!(context.data()[0], 3, "all three increment commands ran");
    assert!(!context.is_stopped());
}

#[test]
fn commands_can_mutate_the_host_world() {
    const TICK_HOST: u8 = 0;
    const YIELD: u8 = 1;
    let commands: &[Command<TestHost>] = &[command_tick_host, command_yield];
    let bytecode = [TICK_HOST, TICK_HOST, YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(context.run(&mut host));
    assert_eq!(host.ticks, 2, "both ticks reached the host");
}

#[test]
fn static_command_table_drives_a_locally_owned_script() {
    const INCREMENT: u8 = 0;
    const YIELD: u8 = 1;
    static COMMANDS: &[Command<TestHost>] = &[command_increment, command_yield];
    let locally_owned_bytecode = vec![INCREMENT, INCREMENT, YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(COMMANDS);
    context.setup_bytecode(&locally_owned_bytecode);

    assert!(context.run(&mut host));
    assert_eq!(context.data()[0], 2);
}

#[test]
fn opcode_past_table_end_stops_the_script_without_panicking() {
    const UNKNOWN_OPCODE: u8 = 5;
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytecode = [UNKNOWN_OPCODE];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(
        !context.run(&mut host),
        "out-of-range opcode stops the script"
    );
    assert!(context.is_stopped());
}

#[test]
fn lookup_command_reports_the_offending_opcode() {
    const NOOP: u8 = 0;
    const UNKNOWN_OPCODE: u8 = 9;
    let commands: &[Command<TestHost>] = &[command_noop, command_yield];
    let context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(context.lookup_command(NOOP).map(|_| ()), Ok(()));
    assert_eq!(
        context.lookup_command(UNKNOWN_OPCODE),
        Err(ScriptError::OpcodeOutOfRange(UNKNOWN_OPCODE))
    );
}

#[test]
fn running_off_the_end_of_the_script_stops_cleanly() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytecode = [];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(!context.run(&mut host));
    assert!(context.is_stopped());
}

#[test]
fn a_context_that_was_never_started_reports_stopped() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    assert!(context.is_stopped());
    assert!(!context.run(&mut host));
}

#[test]
fn jump_redirects_the_cursor() {
    const INCREMENT: u8 = 0;
    const YIELD: u8 = 1;
    const JUMP: u8 = 2;
    static JUMP_TARGET: [u8; 2] = [INCREMENT, YIELD];

    fn command_jump_to_increment(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.jump(&JUMP_TARGET);
        false
    }
    let commands: &[Command<TestHost>] =
        &[command_increment, command_yield, command_jump_to_increment];
    let bytecode = [JUMP];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(context.run(&mut host));
    assert_eq!(context.data()[0], 1, "the jumped-to increment ran");
}

#[test]
fn call_and_return_resume_after_the_call_site() {
    const INCREMENT: u8 = 0;
    const YIELD: u8 = 1;
    const CALL_SUBROUTINE: u8 = 2;
    const RETURN: u8 = 3;
    static SUBROUTINE: [u8; 2] = [INCREMENT, RETURN];

    fn command_call_subroutine(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.call(&SUBROUTINE).expect("stack has room");
        false
    }
    fn command_return(ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        ctx.script_return().expect("stack is non-empty");
        false
    }
    let commands: &[Command<TestHost>] = &[
        command_increment,
        command_yield,
        command_call_subroutine,
        command_return,
    ];
    let bytecode = [CALL_SUBROUTINE, INCREMENT, YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(context.run(&mut host));
    assert_eq!(
        context.data()[0],
        2,
        "one increment inside the call, one after"
    );
    assert_eq!(context.stack_depth(), 0, "the return unwound the frame");
}

#[test]
fn nested_calls_unwind_in_reverse_order() {
    const INCREMENT: u8 = 0;
    const YIELD: u8 = 1;
    const CALL_INNER: u8 = 2;
    const RETURN: u8 = 3;
    const CALL_OUTER: u8 = 4;
    static INNER: [u8; 2] = [INCREMENT, RETURN];
    static OUTER: [u8; 3] = [CALL_INNER, INCREMENT, RETURN];

    fn command_call_inner(ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        ctx.call(&INNER).expect("stack has room");
        false
    }
    fn command_call_outer(ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        ctx.call(&OUTER).expect("stack has room");
        false
    }
    fn command_return(ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        ctx.script_return().expect("stack is non-empty");
        false
    }
    let commands: &[Command<TestHost>] = &[
        command_increment,
        command_yield,
        command_call_inner,
        command_return,
        command_call_outer,
    ];
    let bytecode = [CALL_OUTER, YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);

    assert!(context.run(&mut host));
    assert_eq!(context.data()[0], 2, "inner and outer each increment once");
    assert_eq!(context.stack_depth(), 0, "both frames unwound");
}

#[test]
fn stack_overflow_is_a_typed_error_not_a_panic() {
    const EMERALD_EFFECTIVE_CALL_DEPTH: usize = 19;
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    let filler: &'static [u8] = &[];

    let mut pushed = 0;
    loop {
        match context.push(filler) {
            Ok(()) => pushed += 1,
            Err(ScriptError::StackOverflow) => break,
            Err(other) => panic!("unexpected error: {other:?}"),
        }
    }
    assert_eq!(MAX_CALL_DEPTH, EMERALD_EFFECTIVE_CALL_DEPTH);
    assert_eq!(pushed, EMERALD_EFFECTIVE_CALL_DEPTH);
    assert_eq!(context.stack_depth(), EMERALD_EFFECTIVE_CALL_DEPTH);
    assert_eq!(context.push(filler), Err(ScriptError::StackOverflow));
}

#[test]
fn stack_underflow_is_a_typed_error_not_a_panic() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(context.pop(), Err(ScriptError::StackUnderflow));
    assert_eq!(context.script_return(), Err(ScriptError::StackUnderflow));
}

#[test]
fn call_does_not_jump_when_the_stack_is_full() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    let bytecode: &'static [u8] = &[1, 2, 3];
    context.setup_bytecode(bytecode);
    for _ in 0..MAX_CALL_DEPTH {
        context.push(&[]).unwrap();
    }

    let target: &'static [u8] = &[9];
    assert_eq!(context.call(target), Err(ScriptError::StackOverflow));
    assert_eq!(
        context.cursor(),
        Some(bytecode),
        "the cursor is untouched when the call is refused"
    );
}

#[test]
fn read_u8_advances_the_cursor() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x2A, 0xFF];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);

    assert_eq!(context.read_u8(), Ok(0x2A));
    assert_eq!(context.cursor(), Some(&bytes[1..]));
    assert_eq!(context.read_u8(), Ok(0xFF));
    assert_eq!(context.cursor(), Some(&bytes[2..]));
}

#[test]
fn read_u8_past_the_end_is_a_typed_error() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x01];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);
    assert_eq!(context.read_u8(), Ok(0x01));
    assert_eq!(context.read_u8(), Err(ScriptError::UnexpectedEnd));

    let mut fresh: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(fresh.read_u8(), Err(ScriptError::UnexpectedEnd));
}

#[test]
fn read_u16_is_little_endian_and_advances_the_cursor() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x34, 0x12, 0xAA];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);

    assert_eq!(context.read_u16(), Ok(0x1234));
    assert_eq!(context.cursor(), Some(&bytes[2..]));
}

#[test]
fn read_u32_is_little_endian_and_advances_the_cursor() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x78, 0x56, 0x34, 0x12, 0xFF];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);

    assert_eq!(context.read_u32(), Ok(0x1234_5678));
    assert_eq!(context.cursor(), Some(&bytes[4..]));
}

#[test]
fn reads_past_the_end_of_the_cursor_are_a_typed_error() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x01];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);
    assert_eq!(context.read_u16(), Err(ScriptError::UnexpectedEnd));

    let mut fresh: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(fresh.read_u32(), Err(ScriptError::UnexpectedEnd));
}

#[test]
fn native_mode_always_yields_and_can_hand_off_to_bytecode() {
    fn step_not_done(_ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        false
    }
    fn step_done(_ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
        true
    }
    const YIELD: u8 = 0;
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [YIELD];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);
    context.setup_native(step_not_done);

    assert!(
        context.run(&mut host),
        "native mode always yields this call"
    );
    assert!(!context.is_stopped());

    context.setup_native(step_done);
    assert!(
        context.run(&mut host),
        "still yields on the call that finishes the step"
    );
    assert!(context.run(&mut host), "bytecode command yields");
}

fn step_never_ready(_ctx: &mut ScriptContext<'_, '_, TestHost>, _host: &mut TestHost) -> bool {
    false
}

#[test]
fn native_step_that_stops_the_context_stays_stopped() {
    fn step_stop_then_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.stop();
        true
    }
    fn step_stop_not_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.stop();
        false
    }
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [0u8];
    let mut host = TestHost::default();

    for step in [step_stop_then_ready, step_stop_not_ready] {
        let mut context = ScriptContext::new(commands);
        context.setup_bytecode(&bytecode);
        context.setup_native(step);
        assert!(context.run(&mut host), "native mode always yields");
        assert!(context.is_stopped(), "stop() inside the step was lost");
        assert!(!context.run(&mut host));
    }
}

#[test]
fn native_step_that_installs_another_wait_keeps_it() {
    fn step_rearm_then_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.setup_gate(step_never_ready);
        true
    }
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [0u8];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);
    context.setup_native(step_rearm_then_ready);

    assert!(context.run(&mut host));
    assert!(context.run(&mut host), "installed gate still blocks");
    assert_eq!(
        context.cursor(),
        Some(&bytecode[..]),
        "bytecode did not run"
    );
}

#[test]
fn gate_step_that_installs_another_gate_keeps_it() {
    fn gate_rearm_then_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.setup_gate(step_never_ready);
        true
    }
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [0u8];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_bytecode(&bytecode);
    context.setup_gate(gate_rearm_then_ready);

    assert!(context.run(&mut host));
    assert_eq!(context.cursor(), Some(&bytecode[..]), "bytecode ran early");
    assert!(context.run(&mut host), "installed gate still blocks");
    assert_eq!(context.cursor(), Some(&bytecode[..]));
}

#[test]
fn gate_step_that_stops_the_context_reports_no_work_left() {
    fn gate_stop_then_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.stop();
        true
    }
    fn gate_stop_not_ready(
        ctx: &mut ScriptContext<'_, '_, TestHost>,
        _host: &mut TestHost,
    ) -> bool {
        ctx.stop();
        false
    }
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [0u8];
    let mut host = TestHost::default();

    for gate in [gate_stop_then_ready, gate_stop_not_ready] {
        let mut context = ScriptContext::new(commands);
        context.setup_bytecode(&bytecode);
        context.setup_gate(gate);
        assert!(!context.run(&mut host));
        assert!(context.is_stopped());
    }
}

#[test]
fn unready_native_and_gate_steps_keep_polling() {
    let commands: &[Command<TestHost>] = &[command_yield];
    let bytecode = [0u8];
    let mut host = TestHost::default();

    let mut native = ScriptContext::new(commands);
    native.setup_bytecode(&bytecode);
    native.setup_native(step_never_ready);
    assert!(native.run(&mut host));
    assert!(native.run(&mut host));
    assert_eq!(native.cursor(), Some(&bytecode[..]));

    let mut gate = ScriptContext::new(commands);
    gate.setup_bytecode(&bytecode);
    gate.setup_gate(step_never_ready);
    assert!(gate.run(&mut host));
    assert!(gate.run(&mut host));
    assert_eq!(gate.cursor(), Some(&bytecode[..]));
}

#[test]
fn native_step_can_inspect_context_and_host() {
    const TICKS_UNTIL_DONE: u32 = 2;

    fn step_wait_two_ticks(ctx: &mut ScriptContext<'_, '_, TestHost>, host: &mut TestHost) -> bool {
        host.ticks += 1;
        ctx.data_mut()[0] = host.ticks;
        host.ticks >= TICKS_UNTIL_DONE
    }
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut host = TestHost::default();
    let mut context = ScriptContext::new(commands);
    context.setup_native(step_wait_two_ticks);

    assert!(context.run(&mut host), "still waiting after one tick");
    assert_eq!(host.ticks, 1);
    assert_eq!(
        context.data()[0],
        1,
        "native step wrote context scratch state"
    );

    assert!(context.run(&mut host), "yields on the finishing call too");
    assert_eq!(host.ticks, 2, "native step reached the host again");
}

#[test]
fn resolve_returns_the_suffix_at_the_given_offset() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x10, 0x11, 0x12, 0x13];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);

    assert_eq!(context.resolve(0), Ok(&bytes[..]));
    assert_eq!(context.resolve(2), Ok(&bytes[2..]));
    assert_eq!(
        context.resolve(4),
        Ok(&bytes[4..]),
        "offset == len is the empty tail"
    );
}

#[test]
fn resolve_past_the_end_is_a_typed_error() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let bytes = [0x10, 0x11];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    context.setup_bytecode(&bytes);

    assert_eq!(context.resolve(3), Err(ScriptError::InvalidJumpTarget(3)));
    assert_eq!(
        context.resolve(u32::MAX),
        Err(ScriptError::InvalidJumpTarget(u32::MAX))
    );
}

#[test]
fn resolve_with_no_script_loaded_is_a_typed_error() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(context.resolve(0), Err(ScriptError::InvalidJumpTarget(0)));
}

#[test]
fn comparison_result_and_data_registers_round_trip() {
    let commands: &[Command<TestHost>] = &[command_noop];
    let mut context: ScriptContext<'_, '_, TestHost> = ScriptContext::new(commands);
    assert_eq!(context.comparison_result(), 0);
    context.set_comparison_result(7);
    assert_eq!(context.comparison_result(), 7);

    assert_eq!(context.data(), [0; DATA_REGISTER_COUNT]);
    context.data_mut()[2] = 42;
    assert_eq!(context.data(), [0, 0, 42, 0]);
}
