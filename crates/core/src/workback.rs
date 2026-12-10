use chrono::{Datelike, Duration, NaiveDate, Weekday};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::model::{CoreError, ScheduledTask, WorkbackPlan, WorkbackTaskInput};
use crate::week_math::parse_iso_date;
pub use crate::workback_schedule::booked_minutes_for_range;

const MAX_HORIZON_DAYS: i64 = 365;

fn is_working_day(date: NaiveDate, holidays: &HashSet<NaiveDate>) -> bool {
    !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) && !holidays.contains(&date)
}

fn focus_capacity_minutes(
    date: NaiveDate,
    default_day_hours: i64,
    booked_by_date: &HashMap<NaiveDate, i64>,
) -> i64 {
    let day_total = default_day_hours.saturating_mul(60);
    let booked = booked_by_date.get(&date).copied().unwrap_or(0).max(0);
    day_total.saturating_sub(booked)
}

fn snap_working_day(
    mut date: NaiveDate,
    step: i64,
    anchor: NaiveDate,
    holidays: &HashSet<NaiveDate>,
) -> Result<NaiveDate, CoreError> {
    loop {
        if (date - anchor).num_days().abs() > MAX_HORIZON_DAYS {
            return Err(CoreError::Validation(
                "schedule exceeds the 365-day planning horizon".to_string(),
            ));
        }
        if is_working_day(date, holidays) {
            return Ok(date);
        }
        date += Duration::days(step);
    }
}

fn parse_holidays(raw: &HashSet<String>) -> Result<HashSet<NaiveDate>, CoreError> {
    raw.iter().map(|s| parse_iso_date(s)).collect()
}

fn parse_booked(raw: &HashMap<String, i64>) -> Result<HashMap<NaiveDate, i64>, CoreError> {
    raw.iter()
        .map(|(k, v)| Ok((parse_iso_date(k)?, *v)))
        .collect()
}

fn iso(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub(crate) fn validate_and_toposort(
    tasks: &[WorkbackTaskInput],
) -> Result<(Vec<usize>, Vec<Vec<usize>>), CoreError> {
    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(tasks.len());
    for (idx, t) in tasks.iter().enumerate() {
        let id = t.id.trim();
        if id.is_empty() || t.name.trim().is_empty() {
            return Err(CoreError::Validation(
                "task id and name cannot be empty".to_string(),
            ));
        }
        if t.estimate_hours < 0 {
            return Err(CoreError::Validation(format!(
                "task '{}' estimate_hours must be >= 0",
                t.id
            )));
        }
        if index_by_id.insert(id, idx).is_some() {
            return Err(CoreError::Validation(format!(
                "duplicate task id '{}'",
                t.id
            )));
        }
    }

    let n = tasks.len();
    let mut in_degree = vec![0_usize; n];
    let mut dependents = vec![Vec::<usize>::new(); n];
    for (idx, t) in tasks.iter().enumerate() {
        let mut seen_deps = HashSet::new();
        for dep in &t.depends_on {
            let dep_trimmed = dep.trim();
            let Some(&dep_idx) = index_by_id.get(dep_trimmed) else {
                return Err(CoreError::Validation(format!(
                    "task '{}' depends on unknown task '{dep}'",
                    t.id
                )));
            };
            if dep_idx == idx {
                return Err(CoreError::Validation(format!(
                    "dependency cycle detected: {}",
                    t.id
                )));
            }
            if seen_deps.insert(dep_idx) {
                dependents[dep_idx].push(idx);
                in_degree[idx] += 1;
            }
        }
    }

    let mut queue = VecDeque::new();
    for (idx, deg) in in_degree.iter().enumerate() {
        if *deg == 0 {
            queue.push_back(idx);
        }
    }

    let mut topo = Vec::with_capacity(n);
    while let Some(u) = queue.pop_front() {
        topo.push(u);
        for &v in &dependents[u] {
            in_degree[v] -= 1;
            if in_degree[v] == 0 {
                queue.push_back(v);
            }
        }
    }

    if topo.len() != n {
        let cycle_nodes: Vec<&str> = tasks
            .iter()
            .enumerate()
            .filter(|(i, _)| in_degree[*i] > 0)
            .map(|(_, t)| t.id.as_str())
            .collect();
        return Err(CoreError::Validation(format!(
            "dependency cycle detected: {}",
            cycle_nodes.join(", ")
        )));
    }

    Ok((topo, dependents))
}

pub(crate) type DaySlices = Vec<(NaiveDate, i64)>;

struct Scheduler<'a> {
    default_day_hours: i64,
    booked: &'a HashMap<NaiveDate, i64>,
    holidays: &'a HashSet<NaiveDate>,
    remaining: HashMap<NaiveDate, i64>,
}

impl<'a> Scheduler<'a> {
    fn remaining_for(&mut self, date: NaiveDate) -> i64 {
        *self
            .remaining
            .entry(date)
            .or_insert_with(|| focus_capacity_minutes(date, self.default_day_hours, self.booked))
    }

    /// Return a discarded placement's minutes to the daily capacity it consumed.
    fn release(&mut self, slices: &DaySlices) {
        for (date, minutes) in slices {
            if let Some(left) = self.remaining.get_mut(date) {
                *left += minutes;
            }
        }
    }

    fn allocate(
        &mut self,
        anchor: NaiveDate,
        bound_date: NaiveDate,
        minutes_needed: i64,
        step: i64,
    ) -> Result<(NaiveDate, NaiveDate, DaySlices), CoreError> {
        let mut cursor = snap_working_day(bound_date, step, anchor, self.holidays)?;
        if minutes_needed == 0 {
            return Ok((cursor, cursor, Vec::new()));
        }

        while self.remaining_for(cursor) <= 0 {
            cursor = snap_working_day(cursor + Duration::days(step), step, anchor, self.holidays)?;
        }

        let mut remaining_needed = minutes_needed;
        let first_date = cursor;
        let mut last_date = cursor;
        let mut slices: BTreeMap<NaiveDate, i64> = BTreeMap::new();

        while remaining_needed > 0 {
            let cap = self.remaining_for(cursor);
            if cap <= 0 {
                cursor =
                    snap_working_day(cursor + Duration::days(step), step, anchor, self.holidays)?;
                continue;
            }
            let take = cap.min(remaining_needed);
            self.remaining.insert(cursor, cap - take);
            *slices.entry(cursor).or_insert(0) += take;
            last_date = cursor;
            remaining_needed -= take;
            if remaining_needed > 0 {
                cursor =
                    snap_working_day(cursor + Duration::days(step), step, anchor, self.holidays)?;
            }
        }

        Ok((
            first_date.min(last_date),
            first_date.max(last_date),
            slices.into_iter().collect(),
        ))
    }
}

pub fn plan_workback(
    tasks: &[WorkbackTaskInput],
    due_iso: &str,
    today_iso: &str,
    default_day_hours: i64,
    booked_minutes_by_date: &HashMap<String, i64>,
    holiday_dates: &HashSet<String>,
) -> Result<WorkbackPlan, CoreError> {
    plan_schedule(
        tasks,
        due_iso,
        today_iso,
        false,
        default_day_hours,
        booked_minutes_by_date,
        holiday_dates,
        &HashMap::new(),
        &HashSet::new(),
    )
    .map(|(plan, _)| plan)
}

pub fn plan_forward(
    tasks: &[WorkbackTaskInput],
    start_iso: &str,
    default_day_hours: i64,
    booked_minutes_by_date: &HashMap<String, i64>,
    holiday_dates: &HashSet<String>,
) -> Result<WorkbackPlan, CoreError> {
    plan_schedule(
        tasks,
        start_iso,
        start_iso,
        true,
        default_day_hours,
        booked_minutes_by_date,
        holiday_dates,
        &HashMap::new(),
        &HashSet::new(),
    )
    .map(|(plan, _)| plan)
}

fn validate_forward_pin_ceilings(
    tasks: &[WorkbackTaskInput],
    topo: &[usize],
    idx_by_id: &HashMap<&str, usize>,
    pinned: &HashMap<String, (NaiveDate, NaiveDate)>,
    skip_allocation: &HashSet<String>,
    placements: &[Option<(NaiveDate, NaiveDate, DaySlices)>],
) -> Result<(), CoreError> {
    let mut ceilings: Vec<Option<(NaiveDate, usize)>> = vec![None; tasks.len()];
    for &idx in topo.iter().rev() {
        let key = tasks[idx].id.trim();
        // Stop downstream pin propagation at already-pinned steps so manual pin
        // inversions never cascade to earlier prerequisites.
        let propagate = pinned
            .get(key)
            .map(|&(pin_start, _)| (pin_start, idx))
            .or(ceilings[idx]);
        let Some((cand_date, pin_idx)) = propagate else {
            continue;
        };
        for dep in &tasks[idx].depends_on {
            let Some(&di) = idx_by_id.get(dep.trim()) else {
                continue;
            };
            if ceilings[di].is_none_or(|(d, _)| cand_date < d) {
                ceilings[di] = Some((cand_date, pin_idx));
            }
        }
    }
    for &idx in topo {
        let key = tasks[idx].id.trim();
        if pinned.contains_key(key) || skip_allocation.contains(key) {
            continue;
        }
        let (Some((_, end, _)), Some((pin_start, pin_idx))) = (&placements[idx], ceilings[idx])
        else {
            continue;
        };
        if *end > pin_start {
            return Err(CoreError::Validation(format!(
                "step '{}' ends on {} after pinned step '{}' starts on {}; move or unschedule '{}', or remove the dependency",
                tasks[idx].name,
                iso(*end),
                tasks[pin_idx].name,
                iso(pin_start),
                tasks[pin_idx].name,
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_schedule(
    tasks: &[WorkbackTaskInput],
    anchor_iso: &str,
    today_iso: &str,
    forward: bool,
    default_day_hours: i64,
    booked_minutes_by_date: &HashMap<String, i64>,
    holiday_dates: &HashSet<String>,
    pinned: &HashMap<String, (NaiveDate, NaiveDate)>,
    skip_allocation: &HashSet<String>,
) -> Result<(WorkbackPlan, HashMap<String, DaySlices>), CoreError> {
    if !(1..=24).contains(&default_day_hours) {
        return Err(CoreError::Validation(
            "default_day_hours must be between 1 and 24".to_string(),
        ));
    }
    let anchor = parse_iso_date(anchor_iso)?;
    let today_date = parse_iso_date(today_iso)?;
    let mode_name = if forward { "forward" } else { "workback" }.to_string();
    if tasks.is_empty() {
        let a = iso(anchor);
        return Ok((
            WorkbackPlan {
                anchor_date: a.clone(),
                mode: mode_name,
                finish_date: a,
                tasks: Vec::new(),
                late_tasks: Vec::new(),
            },
            HashMap::new(),
        ));
    }

    let holidays = parse_holidays(holiday_dates)?;
    let booked = parse_booked(booked_minutes_by_date)?;
    let (topo, dependents) = validate_and_toposort(tasks)?;
    let idx_by_id: HashMap<&str, usize> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.trim(), i))
        .collect();
    let mut scheduler = Scheduler {
        default_day_hours,
        booked: &booked,
        holidays: &holidays,
        remaining: HashMap::new(),
    };
    let mut placements: Vec<Option<(NaiveDate, NaiveDate, DaySlices)>> = vec![None; tasks.len()];

    if forward {
        for &idx in &topo {
            let key = tasks[idx].id.trim();
            if let Some(&(pin_start, pin_end)) = pinned.get(key) {
                placements[idx] = Some((pin_start, pin_end, Vec::new()));
                continue;
            }
            let bound = tasks[idx].depends_on.iter().fold(anchor, |acc, d| {
                idx_by_id
                    .get(d.trim())
                    .and_then(|&di| placements[di].as_ref())
                    .map_or(acc, |(_, dep_end, _)| acc.max(*dep_end))
            });
            let mins = if skip_allocation.contains(key) {
                0
            } else {
                tasks[idx].estimate_hours.saturating_mul(60)
            };
            placements[idx] = Some(scheduler.allocate(anchor, bound, mins, 1)?);
        }
        if !pinned.is_empty() {
            validate_forward_pin_ceilings(
                tasks,
                &topo,
                &idx_by_id,
                pinned,
                skip_allocation,
                &placements,
            )?;
        }
    } else {
        for &idx in topo.iter().rev() {
            let key = tasks[idx].id.trim();
            if let Some(&(pin_start, pin_end)) = pinned.get(key) {
                placements[idx] = Some((pin_start, pin_end, Vec::new()));
                continue;
            }
            let bound = dependents[idx].iter().fold(anchor, |acc, &di| {
                placements[di].as_ref().map_or(acc, |(s, _, _)| acc.min(*s))
            });
            let mins = if skip_allocation.contains(key) {
                0
            } else {
                tasks[idx].estimate_hours.saturating_mul(60)
            };
            placements[idx] = Some(scheduler.allocate(anchor, bound, mins, -1)?);
        }
        // Keep unlinked steps from being scheduled ahead of pinned prerequisites.
        for &idx in &topo {
            let key = tasks[idx].id.trim();
            if pinned.contains_key(key) {
                continue;
            }
            let floor = tasks[idx]
                .depends_on
                .iter()
                .filter_map(|d| {
                    idx_by_id
                        .get(d.trim())
                        .and_then(|&di| placements[di].as_ref())
                })
                .map(|(_, dep_end, _)| *dep_end)
                .max();
            if let (Some(min_start), Some((cur_start, _, _))) = (floor, &placements[idx])
                && *cur_start < min_start
            {
                if let Some((_, _, discarded)) = placements[idx].take() {
                    scheduler.release(&discarded);
                }
                let mins = if skip_allocation.contains(key) {
                    0
                } else {
                    tasks[idx].estimate_hours.saturating_mul(60)
                };
                placements[idx] = Some(scheduler.allocate(min_start, min_start, mins, 1)?);
            }
        }
    }

    let mut scheduled = Vec::with_capacity(tasks.len());
    let mut slices_by_key = HashMap::new();
    let mut late_tasks = Vec::new();
    let (mut earliest_start, mut latest_end) = (anchor, anchor);
    for &idx in &topo {
        let Some((start, end, slices)) = placements[idx].take() else {
            continue;
        };
        earliest_start = earliest_start.min(start);
        latest_end = latest_end.max(end);
        let late = !forward && start < today_date;
        if late {
            late_tasks.push(tasks[idx].id.clone());
        }
        scheduled.push(ScheduledTask {
            id: tasks[idx].id.clone(),
            name: tasks[idx].name.clone(),
            start_date: iso(start),
            end_date: iso(end),
            estimate_hours: tasks[idx].estimate_hours,
            working_days_used: slices.len() as i64,
            late,
            depends_on: tasks[idx].depends_on.clone(),
        });
        slices_by_key.insert(tasks[idx].id.trim().to_string(), slices);
    }
    let finish = if forward { latest_end } else { earliest_start };
    Ok((
        WorkbackPlan {
            anchor_date: iso(anchor),
            mode: mode_name,
            finish_date: iso(finish),
            tasks: scheduled,
            late_tasks,
        },
        slices_by_key,
    ))
}

#[cfg(test)]
#[path = "workback_tests.rs"]
mod workback_tests;
