use kuro_fetch_core::{AddBlockInput, BlockKind, DayKey};
use kuro_fetch_runtime::{KuroRuntime, ProposalMutationView, RuntimeError};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;

#[test]
fn apply_ai_plan_requires_expected_updated_at_and_attributes_actor() {
    let rt = KuroRuntime::open_in_memory().unwrap();
    let blk = rt
        .with_store_mut(|s| {
            s.add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Todo,
                text_md: "Ship native core".into(),
                minutes: Some(30),
                goal_id: None,
            })
        })
        .unwrap();

    let bad = rt.apply_ai_plan(
        "2026-12-07".into(),
        "Claude".into(),
        "Rebalance".into(),
        vec![ProposalMutationView {
            op: "move".into(),
            block_id: Some(blk.id.clone()),
            target_day: Some(DayKey::Tue),
            text_md: None,
            minutes: None,
            goal_id: None,
            expected_updated_at: None,
            reason: "Missing stamp".into(),
            block_text: None,
            current_day: None,
            goal_name: None,
        }],
    );
    assert!(matches!(bad, Err(RuntimeError::Validation(_))));

    let ok = rt
        .apply_ai_plan(
            "2026-12-07".into(),
            "  Codex ".into(),
            "Rebalance".into(),
            vec![ProposalMutationView {
                op: "move".into(),
                block_id: Some(blk.id.clone()),
                target_day: Some(DayKey::Tue),
                text_md: None,
                minutes: None,
                goal_id: None,
                expected_updated_at: Some(blk.updated_at),
                reason: "Balance day".into(),
                block_text: None,
                current_day: None,
                goal_name: None,
            }],
        )
        .unwrap();
    assert_eq!(ok.applied, 1);
    let activity = rt.with_store(|s| s.list_activity(5)).unwrap();
    assert_eq!(activity[0].actor, "ai:codex");
}

#[test]
fn run_ai_plan_detects_stale_warning_and_cancels_lock_free() {
    let rt = Arc::new(KuroRuntime::open_in_memory().unwrap());
    let blk = rt
        .with_store_mut(|s| {
            s.add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Todo,
                text_md: "Review PR".into(),
                minutes: Some(30),
                goal_id: None,
            })
        })
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");
    rt.with_store_mut(|s| {
        s.apply_settings_patch(kuro_fetch_core::UpdateSettingsInput {
            ai_ollama_url: Some(url.clone()),
            ..Default::default()
        })
    })
    .unwrap();

    let rt_srv = Arc::clone(&rt);
    let srv = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut req_buf = [0_u8; 4096];
        let _ = sock.read(&mut req_buf);
        rt_srv
            .with_store_mut(|s| s.update_block_text(&blk.id, "Review PR updated"))
            .unwrap();
        let content = serde_json::json!({
            "summary": "Move review",
            "mutations": [{
                "op": "move",
                "blockId": blk.id,
                "targetDay": "wed",
                "textMd": null,
                "minutes": null,
                "goalId": null,
                "reason": "Fit Wednesday"
            }]
        });
        let body = serde_json::json!({
            "message": { "content": content.to_string() }
        })
        .to_string();
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        sock.write_all(resp.as_bytes()).unwrap();
    });

    let proposal = rt
        .run_ai_plan(
            "2026-12-07".into(),
            "ollama".into(),
            Some("qwen4:35b-a3b-nvfp4".into()),
            "rebalance".into(),
            String::new(),
        )
        .unwrap();
    srv.join().unwrap();
    assert!(proposal.stale_warning);
    assert_eq!(proposal.mutations.len(), 1);
}

#[test]
fn pre_queued_cancel_and_terminal_shutdown_reject_ai_runs() {
    let rt = KuroRuntime::open_in_memory().unwrap();
    let ticket_seq = rt.reserve_ai_run().unwrap();
    rt.cancel_ai_plan();

    let cancelled = rt.run_ai_plan_with_ticket(
        ticket_seq,
        "2026-12-07".into(),
        "ollama".into(),
        None,
        "rebalance".into(),
        String::new(),
    );
    assert!(matches!(cancelled, Err(RuntimeError::Cancelled)));

    rt.shutdown_ai();
    assert!(matches!(rt.reserve_ai_run(), Err(RuntimeError::Cancelled)));
    assert!(matches!(
        rt.run_ai_plan(
            "2026-12-07".into(),
            "ollama".into(),
            None,
            "rebalance".into(),
            String::new(),
        ),
        Err(RuntimeError::Cancelled)
    ));
}

#[test]
fn in_flight_ai_cancel_aborts_stalled_request_without_blocking_store() {
    let rt = Arc::new(KuroRuntime::open_in_memory().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    rt.with_store_mut(|s| {
        s.apply_settings_patch(kuro_fetch_core::UpdateSettingsInput {
            ai_ollama_url: Some(url),
            ..Default::default()
        })
    })
    .unwrap();

    let (connected_tx, connected_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let srv = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut buf = [0_u8; 4096];
        let _ = sock.read(&mut buf);
        let _ = connected_tx.send(());
        let _ = release_rx.recv_timeout(std::time::Duration::from_secs(10));
    });

    let ticket = rt.reserve_ai_run().unwrap();
    let rt_worker = Arc::clone(&rt);
    let worker = std::thread::spawn(move || {
        rt_worker.run_ai_plan_with_ticket(
            ticket,
            "2026-12-07".into(),
            "ollama".into(),
            Some("qwen4:35b-a3b-nvfp4".into()),
            "rebalance".into(),
            String::new(),
        )
    });

    connected_rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .expect("server should receive Ollama request");
    assert!(
        rt.with_store(|s| s.data_version()).is_ok()
            && rt.with_store_mut(|s| s.get_week("2026-12-07")).is_ok(),
        "store reads must remain lock-free while AI request is in flight"
    );
    rt.cancel_ai_plan();

    let res = worker.join().unwrap();
    assert!(matches!(res, Err(RuntimeError::Cancelled)), "{res:?}");
    let _ = release_tx.send(());
    srv.join().unwrap();
}
