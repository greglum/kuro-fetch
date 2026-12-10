use kuro_fetch_core::{Block, BlockKind, DayKey, PlanMutation, PlannerContext};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::ai_prompt::{PLAN_OPS, RawPlanResponse};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalMutationView {
    pub op: String,
    pub block_id: Option<String>,
    pub target_day: Option<DayKey>,
    pub text_md: Option<String>,
    pub minutes: Option<i64>,
    pub goal_id: Option<String>,
    pub expected_updated_at: Option<String>,
    pub reason: String,
    pub block_text: Option<String>,
    pub current_day: Option<String>,
    pub goal_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanProposalView {
    pub provider: String,
    pub model: Option<String>,
    pub summary: String,
    pub base_data_version: i64,
    pub stale_warning: bool,
    pub dropped_count: i64,
    pub mutations: Vec<ProposalMutationView>,
}

pub fn validate_proposal(
    ctx: &PlannerContext,
    raw: RawPlanResponse,
    stale_warning: bool,
    provider: &str,
    model: Option<String>,
) -> PlanProposalView {
    let mut week_blocks: HashMap<&str, &Block> = HashMap::new();
    for bucket in &ctx.week.days {
        for b in &bucket.blocks {
            week_blocks.insert(b.id.as_str(), b);
        }
    }
    let backlog_blocks: HashMap<&str, &Block> =
        ctx.backlog.iter().map(|b| (b.id.as_str(), b)).collect();
    let goals: HashMap<&str, &str> = ctx
        .week
        .goals
        .iter()
        .filter(|g| !g.archived)
        .map(|g| (g.id.as_str(), g.name.as_str()))
        .collect();

    let mut dropped_count = 0_i64;
    let mut mutations = Vec::new();
    for item in raw.mutations {
        let op = item.op.trim().to_string();
        if !PLAN_OPS.contains(&op.as_str()) {
            dropped_count += 1;
            continue;
        }
        let target_day = match item.target_day.as_deref() {
            Some(raw_day) => match DayKey::parse(raw_day) {
                Ok(dk) => Some(dk),
                Err(_) => {
                    dropped_count += 1;
                    continue;
                }
            },
            None => None,
        };
        let goal_id = item
            .goal_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(gid) = goal_id.as_deref()
            && !goals.contains_key(gid)
        {
            dropped_count += 1;
            continue;
        }
        let goal_name = goal_id
            .as_deref()
            .and_then(|gid| goals.get(gid))
            .map(|s| (*s).to_string());

        if op == "add" {
            let text = item.text_md.as_deref().map(str::trim).unwrap_or("");
            if text.is_empty() || item.minutes.is_some_and(|m| !(0..=1440).contains(&m)) {
                dropped_count += 1;
                continue;
            }
            mutations.push(ProposalMutationView {
                op,
                block_id: None,
                target_day: Some(target_day.unwrap_or(DayKey::Notes)),
                text_md: Some(text.to_string()),
                minutes: item.minutes,
                goal_id,
                expected_updated_at: None,
                reason: item.reason,
                block_text: Some(text.to_string()),
                current_day: None,
                goal_name,
            });
            continue;
        }

        let Some(bid) = item
            .block_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            dropped_count += 1;
            continue;
        };
        let blk_opt = if op == "pull_from_backlog" {
            backlog_blocks.get(bid).copied()
        } else {
            week_blocks.get(bid).copied()
        };
        let Some(blk) = blk_opt else {
            dropped_count += 1;
            continue;
        };
        if blk.kind == BlockKind::Event
            && matches!(
                op.as_str(),
                "move" | "set_minutes" | "move_to_backlog" | "delete"
            )
        {
            dropped_count += 1;
            continue;
        }
        if op == "delete" && blk.done {
            dropped_count += 1;
            continue;
        }
        if op == "move" && target_day.is_none() {
            dropped_count += 1;
            continue;
        }
        if op == "set_minutes" && item.minutes.is_some_and(|m| !(0..=1440).contains(&m)) {
            dropped_count += 1;
            continue;
        }
        mutations.push(ProposalMutationView {
            op: op.clone(),
            block_id: Some(blk.id.clone()),
            target_day,
            text_md: None,
            minutes: item.minutes,
            goal_id,
            expected_updated_at: Some(blk.updated_at.clone()),
            reason: item.reason,
            block_text: Some(blk.text_md.clone()),
            current_day: Some(if op == "pull_from_backlog" {
                "backlog".into()
            } else {
                blk.day_key.as_str().into()
            }),
            goal_name,
        });
    }

    PlanProposalView {
        provider: provider.to_string(),
        model,
        summary: raw.summary,
        base_data_version: ctx.data_version,
        stale_warning,
        dropped_count,
        mutations,
    }
}

pub fn context_stamps(ctx: &PlannerContext) -> Vec<(String, String)> {
    let mut stamps: Vec<(String, String)> = ctx
        .week
        .days
        .iter()
        .flat_map(|d| d.blocks.iter())
        .chain(ctx.backlog.iter())
        .map(|b| (b.id.clone(), b.updated_at.clone()))
        .chain(ctx.week.goals.iter().map(|g| {
            (
                format!("goal:{}", g.id),
                format!("{}:{}", g.archived, g.name),
            )
        }))
        .collect();
    stamps.sort();
    stamps
}

impl From<ProposalMutationView> for PlanMutation {
    fn from(v: ProposalMutationView) -> Self {
        Self {
            op: v.op,
            block_id: v.block_id,
            target_day: v.target_day,
            text_md: v.text_md,
            minutes: v.minutes,
            goal_id: v.goal_id,
            expected_updated_at: v.expected_updated_at,
            reason: v.reason,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_prompt::{RawMutation, parse_provider_output, plan_response_schema};
    use kuro_fetch_core::{AddBlockInput, Store};
    use std::collections::HashSet;

    #[test]
    fn parses_provider_envelopes_and_filters_hallucinated_ids() {
        let schema = plan_response_schema();
        let item_schema = &schema["properties"]["mutations"]["items"];
        let req: HashSet<&str> = item_schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for key in item_schema["properties"].as_object().unwrap().keys() {
            assert!(
                req.contains(key.as_str()),
                "strict schema missing required property {key}"
            );
        }

        let claude = r#"{"type":"result","is_error":false,"structured_output":{"summary":"Balanced week","mutations":[{"op":"move","blockId":"missing","targetDay":"fri","reason":"Hallucinated"}]}}"#;
        let parsed = parse_provider_output("claude", claude, None).expect("claude");
        assert_eq!(parsed.summary, "Balanced week");

        let agy_ndjson = concat!(
            "{\"event\":\"init\",\"conversation_id\":\"c1\"}\n",
            "{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"denied_actions\":[],\"response\":\"{\\\"summary\\\":\\\"Agy ndjson\\\",\\\"mutations\\\":[]}\"}}\n"
        );
        assert_eq!(
            parse_provider_output("agy", agy_ndjson, None)
                .unwrap()
                .summary,
            "Agy ndjson"
        );

        let agy_single = r#"{"status":"SUCCESS","response":"```json\n{\"summary\":\"Agy single\",\"mutations\":[]}\n```"}"#;
        assert_eq!(
            parse_provider_output("agy", agy_single, None)
                .unwrap()
                .summary,
            "Agy single"
        );

        let agy_denied = r#"{"event":"result","result":{"status":"SUCCESS","denied_actions":["mcp(kuro-fetch/delete_block)"],"response":"{\"summary\":\"nope\",\"mutations\":[]}"}}"#;
        assert!(parse_provider_output("agy", agy_denied, None).is_err());

        let grok = r#"{"text":"{\"summary\":\"Grok plan\",\"mutations\":[]}"}"#;
        assert_eq!(
            parse_provider_output("grok", grok, None).unwrap().summary,
            "Grok plan"
        );

        let mut store = Store::open_in_memory().unwrap();
        let todo = store
            .add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Todo,
                text_md: "Task".into(),
                minutes: Some(30),
                goal_id: None,
            })
            .unwrap();
        let done_todo = store
            .add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Tue,
                kind: BlockKind::Todo,
                text_md: "Finished".into(),
                minutes: Some(15),
                goal_id: None,
            })
            .unwrap();
        store.toggle_todo(&done_todo.id).unwrap();
        let ev = store
            .add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Event,
                text_md: "Meeting".into(),
                minutes: Some(60),
                goal_id: None,
            })
            .unwrap();
        let ctx = store.build_planner_context("2026-12-07").unwrap();
        let raw = RawPlanResponse {
            summary: "Test".into(),
            mutations: vec![
                RawMutation {
                    op: "move".into(),
                    block_id: Some(todo.id.clone()),
                    target_day: Some("wed".into()),
                    text_md: None,
                    minutes: None,
                    goal_id: None,
                    reason: "Valid".into(),
                },
                RawMutation {
                    op: "set_minutes".into(),
                    block_id: Some(ev.id.clone()),
                    target_day: None,
                    text_md: None,
                    minutes: Some(90),
                    goal_id: None,
                    reason: "Event minutes should drop".into(),
                },
                RawMutation {
                    op: "delete".into(),
                    block_id: Some(done_todo.id.clone()),
                    target_day: None,
                    text_md: None,
                    minutes: None,
                    goal_id: None,
                    reason: "Completed delete should drop".into(),
                },
                RawMutation {
                    op: "delete".into(),
                    block_id: Some("nope".into()),
                    target_day: None,
                    text_md: None,
                    minutes: None,
                    goal_id: None,
                    reason: "Missing id".into(),
                },
            ],
        };
        let view = validate_proposal(&ctx, raw, false, "codex", None);
        assert_eq!(view.mutations.len(), 1);
        assert_eq!(view.dropped_count, 3);
        assert_eq!(view.mutations[0].expected_updated_at, Some(todo.updated_at));
    }

    #[test]
    fn validate_proposal_drops_out_of_range_add_minutes_and_edge_variants() {
        let mut store = Store::open_in_memory().unwrap();
        let archived = store.create_goal("Archived Goal", 0).unwrap();
        store.archive_goal(&archived.id).unwrap();
        let todo = store
            .add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Todo,
                text_md: "Task".into(),
                minutes: Some(30),
                goal_id: None,
            })
            .unwrap();
        let ev = store
            .add_block(AddBlockInput {
                week_start: "2026-12-07".into(),
                day_key: DayKey::Mon,
                kind: BlockKind::Event,
                text_md: "Meeting".into(),
                minutes: Some(60),
                goal_id: None,
            })
            .unwrap();
        let ctx = store.build_planner_context("2026-12-07").unwrap();
        let raw_item = |op: &str,
                        bid: Option<&str>,
                        day: Option<&str>,
                        txt: Option<&str>,
                        mins: Option<i64>,
                        gid: Option<&str>| RawMutation {
            op: op.into(),
            block_id: bid.map(str::to_string),
            target_day: day.map(str::to_string),
            text_md: txt.map(str::to_string),
            minutes: mins,
            goal_id: gid.map(str::to_string),
            reason: "check".into(),
        };
        let raw = RawPlanResponse {
            summary: "Edge variants".into(),
            mutations: vec![
                raw_item("add", None, Some("mon"), Some("Neg mins"), Some(-5), None),
                raw_item("add", None, Some("mon"), Some("Over day"), Some(2000), None),
                raw_item("launch_rockets", Some(&todo.id), None, None, None, None),
                raw_item("move", Some(&todo.id), Some("funday"), None, None, None),
                raw_item(
                    "add",
                    None,
                    Some("mon"),
                    Some("Arch"),
                    Some(15),
                    Some(&archived.id),
                ),
                raw_item("add", None, Some("mon"), Some("   "), Some(15), None),
                raw_item("move", Some(&todo.id), None, None, None, None),
                raw_item("pull_from_backlog", Some(&todo.id), None, None, None, None),
                raw_item("move_to_backlog", Some(&ev.id), None, None, None, None),
            ],
        };
        let view = validate_proposal(&ctx, raw, false, "ollama", None);
        assert!(
            view.mutations.is_empty(),
            "expected all 9 items dropped, got {:?}",
            view.mutations
        );
        assert_eq!(view.dropped_count, 9);
    }
}
