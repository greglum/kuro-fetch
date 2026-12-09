use serde_json::{Value, json};

pub(super) fn tool_definitions() -> [Value; 6] {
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
    ]
}
