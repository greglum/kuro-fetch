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
