use kuro_fetch_core::{
    AddBlockInput, Block, BlockKind, CalendarEventInput, CoreError, DayKey, PlaceBlockInput, Store,
};

const WEEK: &str = "2030-01-07";
const NEXT_WEEK: &str = "2030-01-14";
const LATER_WEEK: &str = "2030-01-21";
const ICEBOX_WEEK_ID: &str = "wm-icebox";

fn add(store: &mut Store, week: &str, day: DayKey, text: &str) -> Block {
    store
        .add_block(AddBlockInput {
            week_start: week.into(),
            day_key: day,
            kind: BlockKind::Todo,
            text_md: text.into(),
            minutes: None,
            goal_id: None,
        })
        .unwrap()
}

fn place(block: &Block, week: &str, day: DayKey, before: Option<&Block>) -> PlaceBlockInput {
    PlaceBlockInput {
        block_id: block.id.clone(),
        expected_week_id: block.week_id.clone(),
        expected_day_key: block.day_key,
        target_week_start: week.into(),
        target_day: day,
        before_block_id: before.map(|b| b.id.clone()),
    }
}

fn day_texts(store: &mut Store, week: &str, day: DayKey) -> Vec<String> {
    let view = store.get_week(week).unwrap();
    let bucket = view.days.iter().find(|d| d.day_key == day).unwrap();
    bucket.blocks.iter().map(|b| b.text_md.clone()).collect()
}

fn last_label(store: &Store) -> String {
    store.list_activity(1).unwrap()[0].label.clone()
}

fn assert_conflict(result: Result<Block, CoreError>) {
    match result {
        Err(CoreError::Validation(msg)) => assert!(msg.starts_with("conflict:"), "{msg}"),
        other => panic!("expected conflict, got {other:?}"),
    }
}

#[test]
fn place_block_moves_across_weeks_before_anchor_and_undoes_as_one_entry() {
    let mut store = Store::open_in_memory().unwrap();
    let a = add(&mut store, WEEK, DayKey::Mon, "Alpha");
    let b = add(&mut store, WEEK, DayKey::Mon, "Bravo");
    let c = add(&mut store, NEXT_WEEK, DayKey::Tue, "Charlie");
    let d = add(&mut store, NEXT_WEEK, DayKey::Tue, "Delta");

    let moved = store
        .place_block(place(&a, NEXT_WEEK, DayKey::Tue, Some(&d)))
        .unwrap();
    assert_eq!(moved.week_id, c.week_id);
    assert_eq!(moved.day_key, DayKey::Tue);
    assert_eq!(
        day_texts(&mut store, NEXT_WEEK, DayKey::Tue),
        ["Charlie", "Alpha", "Delta"]
    );
    assert_eq!(day_texts(&mut store, WEEK, DayKey::Mon), ["Bravo"]);
    assert_eq!(last_label(&store), "Move to week");

    // The caller's view is stale now: the guard rejects without writing.
    let seq_before = store.list_activity(1).unwrap()[0].seq;
    assert_conflict(store.place_block(place(&a, LATER_WEEK, DayKey::Fri, None)));
    assert_eq!(store.list_activity(1).unwrap()[0].seq, seq_before);

    // An anchor outside the destination bucket fails loudly instead of appending.
    assert_conflict(store.place_block(place(&b, NEXT_WEEK, DayKey::Wed, Some(&c))));
    assert_eq!(day_texts(&mut store, WEEK, DayKey::Mon), ["Bravo"]);
    assert!(matches!(
        store.place_block(place(&b, WEEK, DayKey::Mon, Some(&b))),
        Err(CoreError::Validation(_))
    ));

    assert_eq!(store.undo_last().unwrap().as_deref(), Some("Move to week"));
    assert_eq!(day_texts(&mut store, WEEK, DayKey::Mon), ["Alpha", "Bravo"]);
    assert_eq!(
        day_texts(&mut store, NEXT_WEEK, DayKey::Tue),
        ["Charlie", "Delta"]
    );
}

#[test]
fn place_block_labels_icebox_moves_and_same_week_reorders() {
    let mut store = Store::open_in_memory().unwrap();
    let iced = store.add_icebox_item("Someday idea", None, None).unwrap();
    let scheduled = store
        .place_block(place(&iced, WEEK, DayKey::Wed, None))
        .unwrap();
    assert_eq!(scheduled.day_key, DayKey::Wed);
    assert_eq!(last_label(&store), "Schedule from icebox");

    let backlog = store
        .place_block(place(&scheduled, "backlog", DayKey::Fri, None))
        .unwrap();
    assert_eq!(backlog.week_id, ICEBOX_WEEK_ID);
    assert_eq!(backlog.day_key, DayKey::Notes);
    assert_eq!(last_label(&store), "Move to icebox");

    let d = add(&mut store, WEEK, DayKey::Fri, "Draft");
    let e = add(&mut store, WEEK, DayKey::Fri, "Edit");
    let reordered = store
        .place_block(place(&e, WEEK, DayKey::Fri, Some(&d)))
        .unwrap();
    assert_eq!(day_texts(&mut store, WEEK, DayKey::Fri), ["Edit", "Draft"]);
    assert_eq!(last_label(&store), "Move block");

    // Dropping a block where it already sits records nothing.
    let seq = store.list_activity(1).unwrap()[0].seq;
    store
        .place_block(place(&reordered, WEEK, DayKey::Fri, Some(&d)))
        .unwrap();
    assert_eq!(store.list_activity(1).unwrap()[0].seq, seq);

    store
        .place_block(place(&reordered, WEEK, DayKey::Thu, None))
        .unwrap();
    assert_eq!(last_label(&store), "Move block");
}

#[test]
fn move_block_to_week_labels_week_to_week_moves() {
    let mut store = Store::open_in_memory().unwrap();
    let a = add(&mut store, WEEK, DayKey::Mon, "Alpha");
    store
        .move_block_to_week(&a.id, NEXT_WEEK, DayKey::Tue)
        .unwrap();
    assert_eq!(last_label(&store), "Move to week");
    store
        .move_block_to_week(&a.id, "icebox", DayKey::Tue)
        .unwrap();
    assert_eq!(last_label(&store), "Move to icebox");
    store
        .move_block_to_week(&a.id, LATER_WEEK, DayKey::Thu)
        .unwrap();
    assert_eq!(last_label(&store), "Schedule from icebox");
    assert_eq!(day_texts(&mut store, LATER_WEEK, DayKey::Thu), ["Alpha"]);
}

#[test]
fn json_v4_round_trip_preserves_calendar_override_clocks() {
    let mut src = Store::open_in_memory().unwrap();
    let event = CalendarEventInput {
        source_prefix: "ek".into(),
        event_id: "evt-1".into(),
        occurrence_start: "2030-01-07T09:00:00Z".into(),
        local_date: WEEK.into(),
        start_time_label: Some("09:00".into()),
        title: "Standup".into(),
        minutes: Some(30),
        all_day: false,
        busy: true,
        cancelled: false,
        declined: false,
    };
    src.import_calendar_events(WEEK, std::slice::from_ref(&event), None)
        .unwrap();
    let imported = src.get_week(WEEK).unwrap().days[0].blocks[0].clone();
    let moved = src
        .place_block(place(&imported, WEEK, DayKey::Tue, None))
        .unwrap();
    src.update_block_text(&moved.id, "Standup - prep").unwrap();
    src.set_block_minutes(&moved.id, Some(45)).unwrap();

    let snapshot_json = src.export_json_snapshot().unwrap();
    let mut restored = Store::open_in_memory().unwrap();
    restored
        .restore_json_snapshot(&snapshot_json, None)
        .unwrap();

    let reconcile = restored
        .import_calendar_events(WEEK, &[], Some("ek"))
        .unwrap();
    assert_eq!(reconcile.removed_stale, 0);

    restored
        .import_calendar_events(WEEK, std::slice::from_ref(&event), Some("ek"))
        .unwrap();
    let week = restored.get_week(WEEK).unwrap();
    assert!(week.days[0].blocks.is_empty());
    let tue_block = &week.days[1].blocks[0];
    assert_eq!(tue_block.text_md, "Standup - prep");
    assert_eq!(tue_block.minutes, Some(45));
}
