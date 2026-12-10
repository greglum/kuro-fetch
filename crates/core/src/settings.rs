use rusqlite::{Connection, TransactionBehavior, params};

use crate::model::{CoreError, Settings, UpdateSettingsInput};
use crate::week_math::next_hlc_after;

pub const DEFAULT_CAPTURE_SHORTCUT: &str = "CmdOrCtrl+Alt+W";
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

/// Surface palettes accepted everywhere settings are read, patched, or restored.
pub fn is_valid_surface(raw: &str) -> bool {
    matches!(raw, "slate" | "oceanic" | "linen" | "cedar")
}

pub fn is_valid_loopback_ollama_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return false;
    };
    if rest.chars().any(|c| c.is_control() || c.is_whitespace()) || rest.contains(['@', '?', '#']) {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or("");
    if let Some(after_v6) = authority.strip_prefix("[::1]") {
        return after_v6.is_empty()
            || after_v6
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    let host_ok = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    let port_ok = port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    host_ok && port_ok
}

pub fn read_settings(conn: &Connection) -> Result<Settings, CoreError> {
    let mut theme = "system".to_string();
    let mut density: Option<String> = None;
    let mut legacy_look: Option<String> = None;
    let mut surface = "slate".to_string();
    let mut day_hours = 8_i64;
    let mut capture_shortcut = DEFAULT_CAPTURE_SHORTCUT.to_string();
    let mut obsidian_dir: Option<String> = None;
    let mut ai_provider: Option<String> = None;
    let mut ai_model: Option<String> = None;
    let mut ai_ollama_url: Option<String> = None;
    let mut calendar_auto_sync = false;
    let mut hide_meeting_times = false;
    let mut sound_effects = false;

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
            "surface" if is_valid_surface(&v) => surface = v,
            "day_hours" => {
                if let Ok(parsed) = v.parse::<i64>()
                    && (1..=24).contains(&parsed)
                {
                    day_hours = parsed;
                }
            }
            "capture_shortcut" if !v.trim().is_empty() => capture_shortcut = v,
            "obsidian_dir" if !v.trim().is_empty() => obsidian_dir = Some(v),
            "ai_provider"
                if matches!(v.as_str(), "claude" | "codex" | "agy" | "grok" | "ollama") =>
            {
                ai_provider = Some(v)
            }
            "ai_model" if !v.trim().is_empty() => ai_model = Some(v),
            "ai_ollama_url" if is_valid_loopback_ollama_url(&v) => ai_ollama_url = Some(v),
            "calendar_auto_sync" => calendar_auto_sync = v == "true" || v == "1",
            "hide_meeting_times" => hide_meeting_times = v == "true" || v == "1",
            "sound_effects" => sound_effects = v == "true" || v == "1",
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
        day_hours,
        capture_shortcut,
        obsidian_dir,
        ai_provider,
        ai_model,
        ai_ollama_url,
        calendar_auto_sync,
        hide_meeting_times,
        sound_effects,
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
        && !is_valid_surface(s)
    {
        return Err(CoreError::Validation(format!("invalid surface '{s}'")));
    }
    if let Some(h) = input.day_hours
        && !(1..=24).contains(&h)
    {
        return Err(CoreError::Validation(
            "day_hours must be between 1 and 24".to_string(),
        ));
    }
    if let Some(p) = input.ai_provider.as_deref().map(str::trim)
        && !p.is_empty()
        && !matches!(p, "claude" | "codex" | "agy" | "grok" | "ollama")
    {
        return Err(CoreError::Validation(format!("invalid ai_provider '{p}'")));
    }
    if let Some(m) = input.ai_model.as_deref().map(str::trim)
        && m.chars().count() > 120
    {
        return Err(CoreError::Validation(
            "ai_model must be 120 characters or fewer".to_string(),
        ));
    }
    if let Some(u) = input.ai_ollama_url.as_deref().map(str::trim)
        && !u.is_empty()
        && !is_valid_loopback_ollama_url(u)
    {
        return Err(CoreError::Validation(
            "Ollama URL must use loopback http://127.0.0.1 or http://localhost".to_string(),
        ));
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let prev: Option<String> =
        tx.query_row("SELECT MAX(updated_at) FROM settings", [], |r| r.get(0))?;
    let hlc = next_hlc_after(prev.as_deref());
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
    if let Some(p) = input.ai_provider.as_deref() {
        upsert(&tx, "ai_provider", p.trim())?;
    }
    if let Some(m) = input.ai_model.as_deref() {
        upsert(&tx, "ai_model", m.trim())?;
    }
    if let Some(u) = input.ai_ollama_url.as_deref() {
        upsert(&tx, "ai_ollama_url", u.trim())?;
    }
    if let Some(auto) = input.calendar_auto_sync {
        upsert(
            &tx,
            "calendar_auto_sync",
            if auto { "true" } else { "false" },
        )?;
    }
    if let Some(hide) = input.hide_meeting_times {
        upsert(
            &tx,
            "hide_meeting_times",
            if hide { "true" } else { "false" },
        )?;
    }
    if let Some(sound) = input.sound_effects {
        upsert(&tx, "sound_effects", if sound { "true" } else { "false" })?;
    }
    tx.commit()?;
    read_settings(conn)
}

pub fn update_settings(
    conn: &mut Connection,
    theme: Option<&str>,
    density: Option<&str>,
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
            day_hours,
            capture_shortcut: capture_shortcut.map(str::to_string),
            obsidian_dir: obsidian_dir.map(str::to_string),
            ai_provider: None,
            ai_model: None,
            ai_ollama_url: None,
            calendar_auto_sync: None,
            hide_meeting_times: None,
            sound_effects: None,
        },
    )
}
