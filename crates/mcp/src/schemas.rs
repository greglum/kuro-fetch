use serde_json::{Value, json};

pub fn tool_definitions() -> Value {
    let mut definitions = vec![
        json!({
            "name": "get_week",
            "description": "Read a week's day cards, intention, goals, and daily capacity totals.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string", "description": "Optional YYYY-MM-DD date inside the target week; defaults to current local week." }
                }
            }
        }),
        json!({
            "name": "set_intention",
            "description": "Set or clear the intention line for a week.",
            "inputSchema": {
                "type": "object",
                "required": ["intention"],
                "properties": {
                    "weekStart": { "type": "string" },
                    "intention": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "add_block",
            "description": "Add a todo, text, or event block to a day card (parses trailing durations like 2h or 45m if minutes omitted).",
            "inputSchema": {
                "type": "object",
                "required": ["day", "text"],
                "properties": {
                    "weekStart": { "type": "string" },
                    "day": { "type": "string", "description": "mon|tue|wed|thu|fri|weekend|notes" },
                    "kind": { "type": "string", "enum": ["todo", "text", "event"], "default": "todo" },
                    "text": { "type": "string", "description": "Inline CommonMark text" },
                    "minutes": { "type": "integer" },
                    "goalId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "update_block_text",
            "description": "Field-scoped update of a block's CommonMark text. A trailing duration such as 30m or 1h30 sets the block's minutes and is removed from the text.",
            "inputSchema": {
                "type": "object",
                "required": ["blockId", "text"],
                "properties": {
                    "blockId": { "type": "string" },
                    "text": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "toggle_todo",
            "description": "Field-scoped toggle of a todo block's done state.",
            "inputSchema": {
                "type": "object",
                "required": ["blockId"],
                "properties": {
                    "blockId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "move_block",
            "description": "Move a block to another day card or before another block.",
            "inputSchema": {
                "type": "object",
                "required": ["blockId", "targetDay"],
                "properties": {
                    "blockId": { "type": "string" },
                    "targetDay": { "type": "string" },
                    "beforeBlockId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "delete_block",
            "description": "Soft-delete (tombstone) a block and remove it from search.",
            "inputSchema": {
                "type": "object",
                "required": ["blockId"],
                "properties": {
                    "blockId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "search_blocks",
            "description": "Full-text FTS5 search across active blocks.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "default": 20 }
                }
            }
        }),
        json!({
            "name": "trigger_rollover",
            "description": "Idempotently carry unfinished non-routine todos from the previous week (Mon-Fri, Weekend, Notes) into the target week's Notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "import_ics",
            "description": "Parse RFC 5545 .ics calendar text and import non-held meetings into the target week.",
            "inputSchema": {
                "type": "object",
                "required": ["icsText"],
                "properties": {
                    "weekStart": { "type": "string" },
                    "icsText": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "export_week_markdown",
            "description": "Render a week's Obsidian-ready review Markdown (or write collision-safely to targetPath when provided).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string" },
                    "targetPath": { "type": "string", "description": "Optional folder or .md file path inside the configured export folder." }
                }
            }
        }),
        json!({
            "name": "undo_last",
            "description": "Atomically undo the latest reversible mutation (blocks, intentions, goals, or routines) and sync FTS5 search.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "redo_last",
            "description": "Atomically redo the most recently undone mutation (blocks, intentions, goals, or routines) and sync FTS5 search.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "list_routines",
            "description": "List all active recurring weekly routines.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "add_routine",
            "description": "Create a recurring weekly routine for specified Mon-Fri or Weekend days.",
            "inputSchema": {
                "type": "object",
                "required": ["text", "days"],
                "properties": {
                    "text": { "type": "string" },
                    "days": { "type": "array", "items": { "type": "string" } },
                    "minutes": { "type": "integer" },
                    "goalId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "delete_routine",
            "description": "Soft-delete a recurring routine by ID.",
            "inputSchema": {
                "type": "object",
                "required": ["routineId"],
                "properties": {
                    "routineId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "list_icebox",
            "description": "List unscheduled backlog items stored in the Icebox.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "add_icebox_item",
            "description": "Add a backlog task to the Icebox.",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": {
                    "text": { "type": "string" },
                    "minutes": { "type": "integer" },
                    "goalId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "move_block_to_week",
            "description": "Move a block between the Icebox and any week/day (use targetWeekStart=\"icebox\" to park).",
            "inputSchema": {
                "type": "object",
                "required": ["blockId", "targetWeekStart", "targetDay"],
                "properties": {
                    "blockId": { "type": "string" },
                    "targetWeekStart": { "type": "string" },
                    "targetDay": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "goal_balance",
            "description": "Compute done/open minutes and task counts across all active goals for a week (including 0-minute goals).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "get_stale_items",
            "description": "List open todos that have rolled over at least minCarries times.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "minCarries": { "type": "integer", "default": 2 }
                }
            }
        }),
        json!({
            "name": "close_day",
            "description": "Preview (confirmed=false) open todos on one day card, then move them (confirmed=true with the preview's openBlockIds as blockIds). Only listed ids move.",
            "inputSchema": {
                "type": "object",
                "required": ["fromDay", "toDay"],
                "properties": {
                    "weekStart": { "type": "string" },
                    "fromDay": { "type": "string" },
                    "toDay": { "type": "string" },
                    "confirmed": { "type": "boolean", "default": false },
                    "blockIds": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
        json!({
            "name": "mine_week_digest",
            "description": "Summarize completed work by goal and stale carry risks into a crisp Markdown digest.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "plan_workback",
            "description": "Run the capacity-aware DAG scheduler (workback or forward) subtracting booked calendar events.",
            "inputSchema": {
                "type": "object",
                "required": ["anchorDate", "tasks"],
                "properties": {
                    "anchorDate": { "type": "string" },
                    "mode": { "type": "string", "enum": ["workback", "forward"], "default": "workback" },
                    "holidayDates": { "type": "array", "items": { "type": "string" } },
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id", "name", "estimateHours"],
                            "properties": {
                                "id": { "type": "string" },
                                "name": { "type": "string" },
                                "estimateHours": { "type": "integer" },
                                "dependsOn": { "type": "array", "items": { "type": "string" } }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "list_archived_weeks",
            "description": "List past weeks before currentWeekStart with done/open/planned totals.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "currentWeekStart": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "export_json_snapshot",
            "description": "Export all active weeks, blocks, goals, routines, and settings as a portable JSON snapshot.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ];
    definitions.extend(crate::schemas_extra::tool_definitions());
    Value::Array(definitions)
}
