use super::*;

fn d(raw: &str) -> NaiveDate {
    parse_iso_date(raw).unwrap()
}

fn task(id: &str, hours: i64, deps: &[&str]) -> WorkbackTaskInput {
    WorkbackTaskInput {
        id: id.into(),
        name: id.into(),
        estimate_hours: hours,
        depends_on: deps.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[test]
fn horizon_applies_even_when_the_first_date_is_a_working_day() {
    // 2028-02-09 is a Wednesday, 400 days after 2027-01-05.
    let err = snap_working_day(d("2028-02-09"), 1, d("2027-01-05"), &HashSet::new());
    assert!(err.is_err());
    assert_eq!(
        snap_working_day(d("2027-01-09"), 1, d("2027-01-05"), &HashSet::new()).unwrap(),
        d("2027-01-11")
    );
}

#[test]
fn correction_pass_releases_capacity_of_discarded_slices() {
    // Week 1: Mon 2027-01-04 .. Fri 2027-01-08; week 2: Mon 2027-01-11 .. Fri 2027-01-15.
    let tasks = [
        task("p1", 0, &[]),
        task("p2", 0, &[]),
        task("y", 8, &["p1"]),
        task("q", 8, &["p2"]),
        task("r", 0, &["y"]),
        task("r2", 0, &["q"]),
    ];
    let pinned: HashMap<String, (NaiveDate, NaiveDate)> = [
        ("p1", "2027-01-13"),
        ("p2", "2027-01-11"),
        ("r", "2027-01-11"),
        ("r2", "2027-01-08"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), (d(v), d(v))))
    .collect();
    let (plan, _) = plan_schedule(
        &tasks,
        "2027-01-15",
        "2027-01-01",
        false,
        8,
        &HashMap::new(),
        &HashSet::new(),
        &pinned,
        &HashSet::new(),
    )
    .unwrap();
    let start = |id: &str| {
        plan.tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.start_date.clone())
            .unwrap()
    };
    // y leaves Monday for Wednesday, so q (pushed to Monday by p2) reuses Monday's capacity.
    assert_eq!(start("y"), "2027-01-13");
    assert_eq!(start("q"), "2027-01-11");
}

fn run_forward(
    tasks: &[WorkbackTaskInput],
    anchor: &str,
    pinned: &[(&str, &str)],
    skipped: &[&str],
) -> Result<WorkbackPlan, CoreError> {
    let pin_map: HashMap<String, (NaiveDate, NaiveDate)> = pinned
        .iter()
        .map(|(k, v)| ((*k).to_string(), (d(v), d(v))))
        .collect();
    let skip_set: HashSet<String> = skipped.iter().map(|s| (*s).to_string()).collect();
    plan_schedule(
        tasks,
        anchor,
        anchor,
        true,
        8,
        &HashMap::new(),
        &HashSet::new(),
        &pin_map,
        &skip_set,
    )
    .map(|(plan, _)| plan)
}

#[test]
fn forward_pin_ceilings_reject_overrun_and_transitive_backlog_prereqs() {
    let overrun = [task("a", 12, &[]), task("b", 8, &["a"])];
    let Err(CoreError::Validation(msg)) =
        run_forward(&overrun, "2027-01-04", &[("b", "2027-01-04")], &[])
    else {
        panic!("expected validation error when unlinked prerequisite overruns pinned dependent");
    };
    assert!(
        msg.contains("a")
            && msg.contains("2027-01-05")
            && msg.contains("b")
            && msg.contains("2027-01-04")
    );

    // Zero-hour milestone anchored after a pinned dependent must also be rejected.
    let milestone = [task("m", 0, &[]), task("b", 8, &["m"])];
    assert!(matches!(
        run_forward(&milestone, "2027-01-06", &[("b", "2027-01-04")], &[]),
        Err(CoreError::Validation(_))
    ));

    // Unlinked step routed through a backlog-parked step must inherit the downstream pin ceiling.
    let transitive = [
        task("u", 16, &[]),
        task("s", 8, &["u"]),
        task("p", 8, &["s"]),
    ];
    let Err(CoreError::Validation(tmsg)) =
        run_forward(&transitive, "2027-01-04", &[("p", "2027-01-04")], &["s"])
    else {
        panic!("expected validation error for transitive prerequisite through skipped step");
    };
    assert!(tmsg.contains("u") && tmsg.contains("p"));
}

#[test]
fn forward_pin_ceilings_allow_same_day_backlog_skip_and_pinned_inversions() {
    let same_day = [task("a", 8, &[]), task("b", 8, &["a"])];
    assert!(run_forward(&same_day, "2027-01-04", &[("b", "2027-01-04")], &[]).is_ok());

    // Backlog-parked linked prerequisite alone creates no new block even when anchor moves past pin.
    let parked = [task("s", 8, &[]), task("b", 8, &["s"])];
    assert!(run_forward(&parked, "2027-01-06", &[("b", "2027-01-04")], &["s"]).is_ok());

    // Earlier manual inversion p1 (01-14) -> p2 (01-07) does not cascade 01-07 past p1 onto u.
    let inverted = [
        task("u", 16, &[]),
        task("p1", 8, &["u"]),
        task("p2", 8, &["p1"]),
    ];
    assert!(
        run_forward(
            &inverted,
            "2027-01-07",
            &[("p1", "2027-01-14"), ("p2", "2027-01-07")],
            &[]
        )
        .is_ok()
    );
}
