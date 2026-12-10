use super::*;

#[test]
fn cancel_kills_a_process_group_that_ignores_sigterm() {
    let ticket = RunTicket {
        process_state: Arc::new(Mutex::new(AiProcessState::default())),
        run_seq: Arc::new(AtomicU64::new(1)),
        shutting_down: Arc::new(AtomicBool::new(false)),
        seq: 1,
    };
    let (state, seq) = (
        Arc::clone(&ticket.process_state),
        Arc::clone(&ticket.run_seq),
    );
    let canceller = std::thread::spawn(move || {
        let pid = loop {
            if let Some(pid) = state.lock().unwrap().active_pid {
                break pid;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        // Let the shell install its trap and fork before cancelling.
        std::thread::sleep(Duration::from_millis(300));
        // Read before cancelling: proves the probe, and so the kill syntax, reaches the group.
        let was_alive = group_alive(pid);
        seq.fetch_add(1, Ordering::SeqCst);
        (pid, was_alive)
    });

    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "trap '' TERM; sleep 30 & sleep 30"]);
    let started = Instant::now();
    assert!(matches!(
        run_cli(cmd, None, &ticket),
        Err(RuntimeError::Cancelled)
    ));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(ticket.process_state.lock().unwrap().active_pid, None);

    let (pid, was_alive) = canceller.join().unwrap();
    assert!(was_alive, "process group was never signalable");
    let gone = (0..GRACE_POLLS).any(|_| {
        std::thread::sleep(POLL);
        !group_alive(pid)
    });
    assert!(gone, "descendants survived cancellation");
}

fn ticket_for(process_state: &Arc<Mutex<AiProcessState>>) -> RunTicket {
    RunTicket {
        process_state: Arc::clone(process_state),
        run_seq: Arc::new(AtomicU64::new(1)),
        shutting_down: Arc::new(AtomicBool::new(false)),
        seq: 1,
    }
}

fn eventually(mut done: impl FnMut() -> bool) -> bool {
    (0..GRACE_POLLS).any(|_| {
        let ok = done();
        if !ok {
            std::thread::sleep(POLL);
        }
        ok
    })
}

#[test]
fn shutdown_field_is_public_set_by_shutdown_and_blocks_spawning() {
    assert_eq!(CANCELLED, RuntimeError::Cancelled.to_string());
    let state = Arc::new(Mutex::new(AiProcessState {
        active_pid: None,
        shutting_down: false,
    }));
    shutdown_active_pid(&state, &Arc::new(AtomicBool::new(false)));
    assert!(state.lock().unwrap().shutting_down);

    // The ticket is still live, so only the caller-set field can stop this spawn.
    let state = Arc::new(Mutex::new(AiProcessState {
        active_pid: None,
        shutting_down: true,
    }));
    let result = run_cli(Command::new("/usr/bin/true"), None, &ticket_for(&state));
    assert!(matches!(result, Err(RuntimeError::Cancelled)));
    assert_eq!(state.lock().unwrap().active_pid, None);
}

type Run = JoinHandle<Result<(i32, String, String), RuntimeError>>;

/// Run `script` on its own thread; it publishes its pid to `$1` once its descendant exists.
fn spawn_run(
    state: &Arc<Mutex<AiProcessState>>,
    marker: std::path::PathBuf,
    script: &str,
) -> (u32, Run) {
    let ticket = ticket_for(state);
    let mut cmd = Command::new("/bin/sh");
    let publish = r#"echo $$ > "$1.tmp"; mv "$1.tmp" "$1""#;
    cmd.args([
        "-c",
        &format!("trap '' TERM; sleep 30 & {publish}; {script}"),
    ]);
    cmd.arg("sh").arg(&marker);
    let run = std::thread::spawn(move || run_cli(cmd, None, &ticket));
    assert!(eventually(|| marker.exists()), "script never started");
    let pid = std::fs::read_to_string(&marker).unwrap();
    (pid.trim().parse().unwrap(), run)
}

#[test]
fn shutdown_kills_overlapping_groups_including_one_whose_leader_exited() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(Mutex::new(AiProcessState::default()));
    let (older, older_run) = spawn_run(&state, dir.path().join("older"), "sleep 30");
    // This leader exits at once while its descendant keeps stdout open.
    let (newer, newer_run) = spawn_run(&state, dir.path().join("newer"), "exit 0");
    let leader_reaped = eventually(|| {
        !Command::new("/bin/kill")
            .args(["-0", &newer.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    assert!(leader_reaped);
    assert_eq!(OwnedGroup::pids(&state), [older, newer]);
    assert!(group_alive(older) && group_alive(newer));

    // A flag the tickets do not watch, so only shutdown's own signals can end these groups.
    shutdown_active_pid(&state, &Arc::new(AtomicBool::new(false)));
    assert!(eventually(|| !group_alive(older) && !group_alive(newer)));
    older_run.join().unwrap().unwrap();
    newer_run.join().unwrap().unwrap();
    assert_eq!(state.lock().unwrap().active_pid, None);
    assert!(OwnedGroup::pids(&state).is_empty());
}

#[test]
fn run_cli_kills_descendant_that_closed_stdio_after_leader_exits() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("detached");
    let ticket = RunTicket {
        process_state: Arc::new(Mutex::new(AiProcessState::default())),
        run_seq: Arc::new(AtomicU64::new(1)),
        shutting_down: Arc::new(AtomicBool::new(false)),
        seq: 1,
    };
    let mut cmd = Command::new("/bin/sh");
    cmd.args([
        "-c",
        r#"trap "" TERM; sleep 30 </dev/null >/dev/null 2>&1 & echo $$ > "$1.tmp"; mv "$1.tmp" "$1"; exit 0"#,
    ]);
    cmd.arg("sh").arg(&marker);
    let (code, _, _) = run_cli(cmd, None, &ticket).unwrap();
    assert_eq!(code, 0);
    let pid: u32 = std::fs::read_to_string(&marker)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        !group_alive(pid),
        "detached descendant survived run_cli return"
    );
}

#[test]
fn cancel_active_runs_does_not_signal_newer_run() {
    let state = Arc::new(Mutex::new(AiProcessState::default()));
    let run_seq = Arc::new(AtomicU64::new(1));
    let shutting_down = Arc::new(AtomicBool::new(false));
    let ticket1 = RunTicket {
        process_state: Arc::clone(&state),
        run_seq: Arc::clone(&run_seq),
        shutting_down: Arc::clone(&shutting_down),
        seq: 1,
    };
    let run1 = std::thread::spawn(move || {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30"]);
        run_cli(cmd, None, &ticket1)
    });

    assert!(eventually(|| state.lock().unwrap().active_pid.is_some()));

    let (state_c, seq_c) = (Arc::clone(&state), Arc::clone(&run_seq));
    let canceller = std::thread::spawn(move || {
        cancel_active_runs(&state_c, &seq_c);
    });

    // Wait until cancel has atomically bumped run_seq inside the state lock.
    while run_seq.load(Ordering::SeqCst) == 1 {
        std::thread::yield_now();
    }
    let seq2 = run_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let ticket2 = RunTicket {
        process_state: Arc::clone(&state),
        run_seq: Arc::clone(&run_seq),
        shutting_down: Arc::clone(&shutting_down),
        seq: seq2,
    };
    let mut cmd2 = Command::new("/bin/sh");
    cmd2.args(["-c", "trap 'exit 42' TERM; sleep 0.25"]);
    let res2 = run_cli(cmd2, None, &ticket2).unwrap();
    assert_eq!(res2.0, 0, "newer run received stray SIGTERM");

    canceller.join().unwrap();
    assert!(matches!(run1.join().unwrap(), Err(RuntimeError::Cancelled)));
}

#[test]
fn invalid_process_group_ids_report_unknown_status() {
    assert_eq!(pgid_target(0), None);
    assert_eq!(pgid_target(1), None);
    assert_eq!(pgid_target(u32::MAX), None);
    assert_eq!(group_status(0), GroupStatus::Unknown);
    assert_eq!(group_status(1), GroupStatus::Unknown);
    assert_eq!(group_status(u32::MAX), GroupStatus::Unknown);
}

#[test]
fn unconfirmed_cleanup_wraps_early_return_errors() {
    assert!(matches!(
        with_unconfirmed_cleanup(RuntimeError::Cancelled, true),
        RuntimeError::Cancelled
    ));
    match with_unconfirmed_cleanup(RuntimeError::Cancelled, false) {
        RuntimeError::Io(msg) => {
            assert!(msg.contains(CANCELLED), "{msg}");
            assert!(
                msg.contains("failed to confirm provider process group exited"),
                "{msg}"
            );
        }
        other => panic!("expected RuntimeError::Io, got {other:?}"),
    }
}

#[test]
fn retire_when_gone_deregisters_group_after_exit() {
    use std::os::unix::process::CommandExt;
    let state = Arc::new(Mutex::new(AiProcessState::default()));
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "sleep 0.25"]).process_group(0);
    let mut child = cmd.spawn().unwrap();
    let pid = child.id();
    let owned = {
        let mut guard = state.lock().unwrap();
        OwnedGroup::register(&mut guard, &state, pid)
    };
    owned.retire_when_gone();
    assert_eq!(OwnedGroup::pids(&state), vec![pid]);
    let _ = child.wait();
    assert!(eventually(|| OwnedGroup::pids(&state).is_empty()));
    assert_eq!(state.lock().unwrap().active_pid, None);
}
