use serde_json::{Value, json};

pub(super) fn tool_definitions() -> [Value; 18] {
    [
        json!({
            "name": "list_workback_plans",
            "description": "List saved workback plans with the live status of linked week blocks.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "save_workback_plan",
            "description": "Create a workback plan or update it by ID (updates require expectedUpdatedAt from list_workback_plans). Step IDs keep existing week-block links.",
            "inputSchema": {
                "type": "object",
                "required": ["name", "anchorDate", "mode", "steps"],
                "properties": {
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "anchorDate": { "type": "string" },
                    "mode": { "type": "string", "enum": ["workback", "forward"] },
                    "expectedUpdatedAt": { "type": "string", "description": "Required when updating an existing plan by id." },
                    "holidayDates": { "type": "array", "items": { "type": "string" } },
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id", "name", "estimateHours"],
                            "properties": {
                                "id": { "type": "string" },
                                "name": { "type": "string" },
                                "estimateHours": { "type": "integer", "minimum": 0 },
                                "dependsOn": { "type": "array", "items": { "type": "string" } }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "delete_workback_plan",
            "description": "Soft-delete a saved workback plan and its steps. Linked week blocks are kept.",
            "inputSchema": {
                "type": "object",
                "required": ["planId"],
                "properties": { "planId": { "type": "string" } }
            }
        }),
        json!({
            "name": "schedule_workback_plan",
            "description": "Schedule unlinked steps around booked meetings in one undoable batch.",
            "inputSchema": {
                "type": "object",
                "required": ["planId"],
                "properties": { "planId": { "type": "string" } }
            }
        }),
        json!({
            "name": "list_activity",
            "description": "List recent block activity newest first, including actor and undo availability.",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 } }
            }
        }),
        json!({
            "name": "quick_capture",
            "description": "Add an item using text with an optional kind prefix, day, goal tag, and duration.",
            "inputSchema": {
                "type": "object",
                "required": ["raw"],
                "properties": {
                    "raw": { "type": "string" },
                    "referenceWeekStart": { "type": "string", "description": "Defaults to the current local week." },
                    "defaultDay": {
                        "type": "string",
                        "enum": ["mon", "tue", "wed", "thu", "fri", "weekend", "notes"],
                        "default": "notes"
                    }
                }
            }
        }),
        json!({
            "name": "set_block_goal",
            "description": "Assign or clear a goal on an existing block (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["blockId"],
                "properties": {
                    "blockId": { "type": "string" },
                    "goalId": { "type": ["string", "null"], "description": "Goal ID, or null/empty to clear." }
                }
            }
        }),
        json!({
            "name": "set_block_minutes",
            "description": "Set or clear estimated duration in minutes (0..1440) on an existing block (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["blockId"],
                "properties": {
                    "blockId": { "type": "string" },
                    "minutes": { "type": ["integer", "null"], "minimum": 0, "maximum": 1440 }
                }
            }
        }),
        json!({
            "name": "create_goal",
            "description": "Create a new strategic goal badge for categorizing week blocks.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string" },
                    "hue": { "type": "integer", "minimum": 0, "maximum": 5, "default": 0, "description": "Palette hue index 0..5." }
                }
            }
        }),
        json!({
            "name": "undo_activity_entry",
            "description": "Revert one reversible block activity entry by sequence number from list_activity.",
            "inputSchema": {
                "type": "object",
                "required": ["seq"],
                "properties": {
                    "seq": { "type": "integer", "minimum": 1 }
                }
            }
        }),
        json!({
            "name": "update_goal",
            "description": "Rename, recolor, archive, or unarchive an existing goal (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["goalId"],
                "properties": {
                    "goalId": { "type": "string" },
                    "name": { "type": ["string", "null"] },
                    "hue": { "type": ["integer", "null"], "minimum": 0, "maximum": 5 },
                    "archived": { "type": ["boolean", "null"] }
                }
            }
        }),
        json!({
            "name": "archive_goal",
            "description": "Archive an existing active goal (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["goalId"],
                "properties": {
                    "goalId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "update_routine",
            "description": "Edit an existing recurring routine's text, days, duration, or goal (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["routineId", "text", "days"],
                "properties": {
                    "routineId": { "type": "string" },
                    "text": { "type": "string" },
                    "days": {
                        "type": "array",
                        "minItems": 1,
                        "items": { "type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "weekend"] }
                    },
                    "minutes": { "type": ["integer", "null"], "minimum": 0, "maximum": 1440 },
                    "goalId": { "type": ["string", "null"] }
                }
            }
        }),
        json!({
            "name": "start_next_week",
            "description": "Carry unfinished non-routine todos from currentWeekStart into the next week's Notes bucket.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "currentWeekStart": { "type": "string", "description": "Defaults to the current local week." }
                }
            }
        }),
        json!({
            "name": "mark_week_reviewed",
            "description": "Mark or unmark a week as reviewed in Weekly Review.",
            "inputSchema": {
                "type": "object",
                "required": ["reviewed"],
                "properties": {
                    "weekStart": { "type": "string", "description": "Defaults to the current local week." },
                    "reviewed": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "set_week_reflection",
            "description": "Set or clear the week's reflection Markdown (wins and highlights) shown in Weekly Review and exported above the summary sentinel (undoable).",
            "inputSchema": {
                "type": "object",
                "required": ["reflection"],
                "properties": {
                    "weekStart": { "type": "string", "description": "Defaults to the current local week." },
                    "reflection": { "type": "string", "description": "Markdown text. An empty string clears the reflection." }
                }
            }
        }),
        json!({
            "name": "prep_meetings",
            "description": "Preview (apply=false) or create 15-minute 'Prep: <meeting>' todos linked by prep_for before week meetings (undoable).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "weekStart": { "type": "string", "description": "Defaults to the current local week." },
                    "eventBlockIds": { "type": ["array", "null"], "items": { "type": "string" } },
                    "apply": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "update_settings",
            "description": "Update safe display, sound, and calendar preferences only (theme, density, surface, dayHours, calendarAutoSync, hideMeetingTimes, soundEffects).",
            "inputSchema": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "theme": { "type": "string", "enum": ["light", "dark", "system"] },
                    "density": { "type": "string", "enum": ["comfortable", "compact"] },
                    "surface": { "type": "string", "enum": ["slate", "oceanic", "linen", "cedar"] },
                    "dayHours": { "type": "integer", "minimum": 1, "maximum": 24 },
                    "calendarAutoSync": { "type": "boolean" },
                    "hideMeetingTimes": { "type": "boolean" },
                    "soundEffects": { "type": "boolean" }
                }
            }
        }),
    ]
}
