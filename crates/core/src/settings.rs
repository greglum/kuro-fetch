use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::{Path, PathBuf};

use crate::model::{CoreError, Settings, UpdateSettingsInput};
use crate::week_math::next_hlc_after;

pub const DEFAULT_CAPTURE_SHORTCUT: &str = "CmdOrCtrl+Alt+W";
pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_OBSIDIAN_EXPORT_SUBDIR: &str = "Kuro Fetch";

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let raw = std::env::var_os("HOME");
    #[cfg(not(unix))]
    let raw = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    raw.filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// Expand leading `~` or `~/` against the current user's home directory.
pub fn expand_tilde_path(raw: &str) -> Result<PathBuf, CoreError> {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return user_home_dir().ok_or_else(|| {
            CoreError::Validation(
                "Could not find your home folder to open that Obsidian path.".to_string(),
            )
        });
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = user_home_dir().ok_or_else(|| {
            CoreError::Validation(
                "Could not find your home folder to open that Obsidian path.".to_string(),
            )
        })?;
        return Ok(home.join(rest));
    }
    Ok(PathBuf::from(trimmed))
}

/// Validate and normalize the weekly review export subfolder inside an Obsidian vault.
pub fn normalize_obsidian_export_subdir(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_OBSIDIAN_EXPORT_SUBDIR.to_string());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.starts_with('~') {
        return Err(CoreError::Validation(
            "Export subfolder must be a folder name inside your Obsidian vault.".to_string(),
        ));
    }
    if trimmed.contains('\\') || trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err(CoreError::Validation(
            "Export subfolder contains unsupported characters.".to_string(),
        ));
    }
    let clean = trimmed.trim_end_matches('/');
    if clean.is_empty() {
        return Ok(DEFAULT_OBSIDIAN_EXPORT_SUBDIR.to_string());
    }
    if clean.chars().count() > 120 {
        return Err(CoreError::Validation(
            "Export subfolder must be 120 characters or fewer.".to_string(),
        ));
    }
    for segment in clean.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(CoreError::Validation(
                "Export subfolder must be a folder name inside your Obsidian vault.".to_string(),
            ));
        }
        if segment.starts_with('.') {
            return Err(CoreError::Validation(
                "Export subfolder cannot use a hidden folder name.".to_string(),
            ));
        }
    }
    Ok(clean.to_string())
}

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
    let mut obsidian_export_subdir = DEFAULT_OBSIDIAN_EXPORT_SUBDIR.to_string();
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
            "obsidian_export_subdir" => {
                if let Ok(subdir) = normalize_obsidian_export_subdir(&v) {
                    obsidian_export_subdir = subdir;
                }
            }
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
        obsidian_export_subdir,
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
    let normalized_export_subdir = input
        .obsidian_export_subdir
        .as_deref()
        .map(normalize_obsidian_export_subdir)
        .transpose()?;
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
    if let Some(subdir) = normalized_export_subdir.as_deref() {
        upsert(&tx, "obsidian_export_subdir", subdir)?;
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
            obsidian_export_subdir: None,
            ai_provider: None,
            ai_model: None,
            ai_ollama_url: None,
            calendar_auto_sync: None,
            hide_meeting_times: None,
            sound_effects: None,
        },
    )
}

/// Migrate a legacy `obsidian_dir` that pointed at a subfolder inside an Obsidian vault
/// (e.g. `.../Vault/Kuro Fetch`) into `(obsidian_dir = vault root, obsidian_export_subdir = subfolder)`.
pub fn migrate_legacy_obsidian_dir(conn: &mut Connection) -> Result<(), CoreError> {
    let existing_subdir: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'obsidian_export_subdir'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if existing_subdir.is_some() {
        return Ok(());
    }
    let existing_dir: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'obsidian_dir'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw_dir) = existing_dir.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let Ok(expanded) = expand_tilde_path(&raw_dir) else {
        return Ok(());
    };
    if !expanded.is_dir() {
        return Ok(());
    }
    let migration = detect_vault_root_and_subdir(&expanded);
    let Some((new_root, subdir)) = migration else {
        return Ok(());
    };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let prev: Option<String> =
        tx.query_row("SELECT MAX(updated_at) FROM settings", [], |r| r.get(0))?;
    let hlc = next_hlc_after(prev.as_deref());
    if let Some(root_path) = new_root {
        tx.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('obsidian_dir', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![root_path, hlc],
        )?;
    }
    tx.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES ('obsidian_export_subdir', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![subdir, hlc],
    )?;
    tx.commit()?;
    Ok(())
}

fn detect_vault_root_and_subdir(expanded: &Path) -> Option<(Option<String>, String)> {
    if expanded.join(".obsidian").is_dir() {
        return Some((None, DEFAULT_OBSIDIAN_EXPORT_SUBDIR.to_string()));
    }
    let home = user_home_dir();
    let mut cursor = expanded.parent();
    for _ in 0..4 {
        let ancestor = cursor?;
        if ancestor.parent().is_none() {
            break;
        }
        if let Some(home_dir) = home.as_deref()
            && expanded.starts_with(home_dir)
            && !ancestor.starts_with(home_dir)
        {
            break;
        }
        if ancestor.join(".obsidian").is_dir() {
            let rel = expanded.strip_prefix(ancestor).ok()?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let subdir = normalize_obsidian_export_subdir(&rel_str).ok()?;
            return Some((Some(ancestor.to_string_lossy().into_owned()), subdir));
        }
        cursor = ancestor.parent();
    }
    None
}
