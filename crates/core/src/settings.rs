use rusqlite::{Connection, TransactionBehavior, params};

use crate::model::{CoreError, Settings, UpdateSettingsInput};
use crate::week_math::next_hlc;

pub const DEFAULT_CAPTURE_SHORTCUT: &str = "CmdOrCtrl+Alt+W";

const VALID_ACCENTS: [&str; 10] = [
    "cerulean", "violet", "teal", "emerald", "amber", "slate", "iris", "green", "rose", "graphite",
];

pub fn read_settings(conn: &Connection) -> Result<Settings, CoreError> {
    let mut theme = "system".to_string();
    let mut density: Option<String> = None;
    let mut legacy_look: Option<String> = None;
    let mut surface = "slate".to_string();
    let mut accent = "cerulean".to_string();
    let mut day_hours = 8_i64;
    let mut capture_shortcut = DEFAULT_CAPTURE_SHORTCUT.to_string();
    let mut obsidian_dir: Option<String> = None;

    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for pair in rows {
        let (k, v) = pair?;
        match k.as_str() {
            "theme" => theme = v,
            "density" if matches!(v.as_str(), "comfortable" | "compact") => density = Some(v),
            "look" => match v.as_str() {
                "clean" => legacy_look = Some("comfortable".to_string()),
                "modern" => legacy_look = Some("compact".to_string()),
                _ => {}
            },
            "surface" if matches!(v.as_str(), "slate" | "oceanic") => surface = v,
            "accent" if VALID_ACCENTS.contains(&v.as_str()) => accent = v,
            "day_hours" => {
                if let Ok(parsed) = v.parse::<i64>()
                    && (1..=24).contains(&parsed)
                {
                    day_hours = parsed;
                }
            }
            "capture_shortcut" if !v.trim().is_empty() => capture_shortcut = v,
            "obsidian_dir" if !v.trim().is_empty() => obsidian_dir = Some(v),
            _ => {}
        }
    }
    let density = density
        .or(legacy_look)
        .unwrap_or_else(|| "comfortable".to_string());
    Ok(Settings {
        theme,
        density,
        surface,
        accent,
        day_hours,
        capture_shortcut,
        obsidian_dir,
    })
}

pub fn apply_settings_patch(
    conn: &mut Connection,
    input: UpdateSettingsInput,
) -> Result<Settings, CoreError> {
    let density = input.density.as_deref().map(|d| match d {
        "clean" => "comfortable",
        "modern" => "compact",
        other => other,
    });
    if let Some(t) = input.theme.as_deref()
        && !matches!(t, "light" | "dark" | "system")
    {
        return Err(CoreError::Validation(format!("invalid theme '{t}'")));
    }
    if let Some(d) = density
        && !matches!(d, "comfortable" | "compact")
    {
        return Err(CoreError::Validation(format!("invalid density '{d}'")));
    }
    if let Some(s) = input.surface.as_deref()
        && !matches!(s, "slate" | "oceanic")
    {
        return Err(CoreError::Validation(format!("invalid surface '{s}'")));
    }
    if let Some(a) = input.accent.as_deref()
        && !VALID_ACCENTS.contains(&a.trim())
    {
        return Err(CoreError::Validation(format!(
            "invalid accent '{}'",
            a.trim()
        )));
    }
    if let Some(h) = input.day_hours
        && !(1..=24).contains(&h)
    {
        return Err(CoreError::Validation(
            "day_hours must be between 1 and 24".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let hlc = next_hlc();
    let upsert = |tx: &rusqlite::Transaction<'_>,
                  key: &str,
                  value: &str|
     -> Result<(), CoreError> {
        tx.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, hlc],
        )?;
        Ok(())
    };
    if let Some(t) = input.theme.as_deref() {
        upsert(&tx, "theme", t)?;
    }
    if let Some(d) = density {
        upsert(&tx, "density", d)?;
    }
    if let Some(s) = input.surface.as_deref() {
        upsert(&tx, "surface", s)?;
    }
    if let Some(a) = input.accent.as_deref() {
        upsert(&tx, "accent", a.trim())?;
    }
    if let Some(h) = input.day_hours {
        upsert(&tx, "day_hours", &h.to_string())?;
    }
    if let Some(sc) = input.capture_shortcut.as_deref()
        && !sc.trim().is_empty()
    {
        upsert(&tx, "capture_shortcut", sc.trim())?;
    }
    if let Some(dir) = input.obsidian_dir.as_deref() {
        upsert(&tx, "obsidian_dir", dir.trim())?;
    }
    tx.commit()?;
    read_settings(conn)
}

pub fn update_settings(
    conn: &mut Connection,
    theme: Option<&str>,
    density: Option<&str>,
    accent: Option<&str>,
    day_hours: Option<i64>,
    capture_shortcut: Option<&str>,
    obsidian_dir: Option<&str>,
) -> Result<Settings, CoreError> {
    apply_settings_patch(
        conn,
        UpdateSettingsInput {
            theme: theme.map(str::to_string),
            density: density.map(str::to_string),
            surface: None,
            accent: accent.map(str::to_string),
            day_hours,
            capture_shortcut: capture_shortcut.map(str::to_string),
            obsidian_dir: obsidian_dir.map(str::to_string),
        },
    )
}
