use chrono::Utc;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::calendar::iso_week_label;
use crate::model::{BlockKind, CoreError, DayKey, ExportResult, WeekView};
use crate::settings::{expand_tilde_path, normalize_obsidian_export_subdir};

pub const SUMMARY_END_SENTINEL: &str = "<!-- kuro-fetch:summary:end -->";
/// Marker written before the app was renamed from Weekmark; still honored on re-export.
const LEGACY_SUMMARY_END_SENTINEL: &str = "<!-- weekmark:summary:end -->";

fn day_heading(day: DayKey) -> &'static str {
    match day {
        DayKey::Mon => "Monday",
        DayKey::Tue => "Tuesday",
        DayKey::Wed => "Wednesday",
        DayKey::Thu => "Thursday",
        DayKey::Fri => "Friday",
        DayKey::Weekend => "Weekend",
        DayKey::Notes => "Notes",
    }
}

fn format_mins(minutes: i64) -> String {
    if minutes <= 0 {
        return "0m".to_string();
    }
    let h = minutes / 60;
    let m = minutes % 60;
    if h == 0 {
        format!("{m}m")
    } else if m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h{m}m")
    }
}

fn format_block_text(text: &str) -> String {
    let mut lines = text.split('\n');
    let mut formatted = lines.next().unwrap_or_default().to_string();
    for line in lines {
        formatted.push_str("\n  ");
        push_generated_line(&mut formatted, line);
    }
    formatted
}

fn push_generated_line(out: &mut String, line: &str) {
    // The reader trims lines, so indentation alone cannot protect a marker.
    if matches!(
        line.trim(),
        SUMMARY_END_SENTINEL | LEGACY_SUMMARY_END_SENTINEL
    ) {
        out.push_str(&line.replacen('<', "\\<", 1));
    } else {
        out.push_str(line);
    }
}

fn format_inline_field(text: &str) -> String {
    let mut lines = text.split_inclusive('\n');
    let mut formatted = lines.next().unwrap_or_default().to_string();
    for line in lines {
        // The caller's prefix and suffix already protect the first and last lines.
        if line.ends_with('\n') {
            push_generated_line(&mut formatted, line);
        } else {
            formatted.push_str(line);
        }
    }
    formatted
}

/// Render a deterministic Obsidian-ready Weekly Review Markdown summary ending with the
/// `<!-- kuro-fetch:summary:end -->` sentinel so re-exports preserve human notes below it.
pub fn render_week_markdown(week: &WeekView) -> Result<String, CoreError> {
    let iso_week = iso_week_label(&week.start_date)?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let goal_names: BTreeMap<&str, &str> = week
        .goals
        .iter()
        .map(|g| (g.id.as_str(), g.name.as_str()))
        .collect();

    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("kind: review\n");
    out.push_str("status: draft\n");
    out.push_str(&format!("week_start: {}\n", week.start_date));
    out.push_str(&format!("iso_week: {iso_week}\n"));
    out.push_str(&format!("created: {today}\n"));
    out.push_str(&format!("updated: {today}\n"));
    out.push_str("source: kuro-fetch\n");
    out.push_str("generated_summary: true\n");
    out.push_str("---\n\n");
    out.push_str(&format!("# Week of {} ({iso_week})\n\n", week.start_date));

    if !week.intention.trim().is_empty() {
        out.push_str(&format!(
            "> *{}*\n\n",
            format_inline_field(week.intention.trim())
        ));
    }

    out.push_str(&format!(
        "- **Completed:** {} · **Open:** {} · **Planned:** {} / {}\n\n",
        week.total_done,
        week.total_open,
        format_mins(week.total_planned_minutes),
        format_mins(week.week_capacity_minutes),
    ));

    let mut goal_done_minutes: BTreeMap<&str, i64> = BTreeMap::new();
    let mut carried_items: Vec<(String, i64)> = Vec::new();

    for bucket in &week.days {
        if bucket.blocks.is_empty() {
            continue;
        }
        out.push_str(&format!("## {}\n", day_heading(bucket.day_key)));
        for b in &bucket.blocks {
            let prefix = match b.kind {
                BlockKind::Todo if b.done => "- [x] ",
                BlockKind::Todo => "- [ ] ",
                BlockKind::Event => "- [event] ",
                BlockKind::Text => "- ",
            };
            let text = format_block_text(&b.text_md);
            let mut line = format!("{prefix}{text}");
            if let Some(m) = b.minutes
                && m > 0
            {
                line.push_str(&format!(" ({})", format_mins(m)));
            }
            if let Some(gid) = b.goal_id.as_deref()
                && let Some(gname) = goal_names.get(gid)
            {
                line.push_str(&format!(" `#{}`", format_inline_field(gname)));
                if b.done
                    && let Some(m) = b.minutes
                {
                    let total = goal_done_minutes.entry(gname).or_insert(0);
                    *total = total.saturating_add(m);
                }
            }
            if b.carries > 0 {
                line.push_str(&format!(" [carried x{}]", b.carries));
                if !b.done {
                    carried_items.push((text, b.carries));
                }
            }
            out.push_str(&line);
            out.push('\n');
        }
        out.push('\n');
    }

    if !goal_done_minutes.is_empty() {
        out.push_str("## Goal Time Completed\n");
        for (name, mins) in goal_done_minutes {
            out.push_str(&format!(
                "- **{}:** {}\n",
                format_inline_field(name),
                format_mins(mins)
            ));
        }
        out.push('\n');
    }

    if !carried_items.is_empty() {
        out.push_str("## Carried Items Still Open\n");
        for (text, carries) in carried_items {
            out.push_str(&format!("- {text} (carried x{carries})\n"));
        }
        out.push('\n');
    }

    let reflection = week.reflection_md.trim_end();
    if !reflection.trim().is_empty() {
        out.push_str("## Weekly Wins & Highlights\n");
        // Every line goes through the sentinel guard so user prose cannot end the summary early.
        for line in reflection.split('\n') {
            push_generated_line(&mut out, line);
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str(SUMMARY_END_SENTINEL);
    out.push('\n');
    Ok(out)
}

/// Merge a fresh generated summary with an existing file, preserving all human prose below
/// `<!-- kuro-fetch:summary:end -->` (or preserving the entire existing body if the sentinel is absent).
pub fn merge_review_markdown(existing: &str, fresh_summary: &str) -> (String, bool) {
    let after_sentinel = |sentinel| {
        let mut tail = existing;
        for line in existing.split_inclusive('\n') {
            tail = &tail[line.len()..];
            if line.trim() == sentinel {
                return Some(tail);
            }
        }
        None
    };
    if let Some(tail) =
        after_sentinel(SUMMARY_END_SENTINEL).or_else(|| after_sentinel(LEGACY_SUMMARY_END_SENTINEL))
    {
        if tail.trim_matches(['\r', '\n']).is_empty() {
            return (fresh_summary.to_string(), false);
        }
        return (format!("{fresh_summary}{tail}"), true);
    }
    let trimmed = existing.trim();
    if trimmed.is_empty() {
        return (fresh_summary.to_string(), false);
    }
    (format!("{fresh_summary}\n{trimmed}\n"), true)
}

/// Resolve the final Markdown export path (`<target>` if `.md`, else `<target>/<week_start> Week Review.md`).
pub fn resolve_week_review_path(target: &Path, week_start: &str) -> PathBuf {
    if target.extension().and_then(|e| e.to_str()) == Some("md") {
        target.to_path_buf()
    } else {
        target.join(format!("{week_start} Week Review.md"))
    }
}

fn expand_path_if_utf8(path: &Path) -> Result<PathBuf, CoreError> {
    match path.to_str() {
        Some(raw) => expand_tilde_path(raw),
        None => Ok(path.to_path_buf()),
    }
}

fn write_week_review_markdown_inner(
    confined_root: Option<&Path>,
    target: &Path,
    week: &WeekView,
) -> Result<ExportResult, CoreError> {
    let expanded_root = confined_root.map(expand_path_if_utf8).transpose()?;
    let expanded_target = expand_path_if_utf8(target)?;
    let file_path = resolve_week_review_path(&expanded_target, &week.start_date);
    let fresh = render_week_markdown(week)?;
    let (written_path, preserved_notes) = crate::export_fs::write_confined_markdown_file(
        expanded_root.as_deref(),
        &file_path,
        |existing| {
            Ok(match existing {
                Some(prev) => merge_review_markdown(prev, &fresh),
                None => (format!("{fresh}\n## Reflections\n\n"), false),
            })
        },
    )?;

    Ok(ExportResult {
        path: written_path.to_string_lossy().to_string(),
        week_start: week.start_date.clone(),
        preserved_notes,
    })
}

/// Write a collision-safe weekly review Markdown file atomically (temp file + rename) into an
/// explicit user-selected directory or `.md` file path.
pub fn write_week_review_markdown(
    target: &Path,
    week: &WeekView,
) -> Result<ExportResult, CoreError> {
    write_week_review_markdown_inner(None, target, week)
}

/// Write a collision-safe weekly review Markdown file confined strictly inside `vault_root`.
pub fn write_week_review_markdown_in_root(
    vault_root: &Path,
    target: &Path,
    week: &WeekView,
) -> Result<ExportResult, CoreError> {
    write_week_review_markdown_inner(Some(vault_root), target, week)
}

/// Write a weekly review directly into `<vault_dir>/<export_subdir>/<week_start> Week Review.md`,
/// creating `export_subdir` inside the existing vault if needed and returning plain-English errors.
pub fn write_week_review_to_obsidian(
    vault_dir: &str,
    export_subdir: &str,
    week: &WeekView,
) -> Result<ExportResult, CoreError> {
    let expanded_root = expand_tilde_path(vault_dir)?;
    let meta = std::fs::metadata(&expanded_root).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => CoreError::NotFound(
            "Your Obsidian vault folder could not be found. Choose it again in Settings."
                .to_string(),
        ),
        std::io::ErrorKind::PermissionDenied => CoreError::Io(
            "Kuro Fetch does not have permission to write to your Obsidian vault. Allow folder access in System Settings > Privacy & Security, or choose the vault again in Settings."
                .to_string(),
        ),
        _ => CoreError::Io(
            "Could not open your Obsidian vault folder. Check that the folder is available and try again."
                .to_string(),
        ),
    })?;
    if !meta.is_dir() {
        return Err(CoreError::Validation(
            "The chosen Obsidian path is not a folder. Choose your Obsidian vault folder in Settings."
                .to_string(),
        ));
    }
    let subdir = normalize_obsidian_export_subdir(export_subdir)?;
    let target_dir = expanded_root.join(&subdir);
    write_week_review_markdown_in_root(&expanded_root, &target_dir, week).map_err(|err| match err {
        CoreError::Io(msg) if is_permission_message(&msg) => CoreError::Io(
            "Kuro Fetch does not have permission to write to your Obsidian vault. Allow folder access in System Settings > Privacy & Security, or choose the vault again in Settings."
                .to_string(),
        ),
        CoreError::Io(_) => CoreError::Io(
            "Could not save your weekly review to the Obsidian vault. Check folder permissions and try again."
                .to_string(),
        ),
        other => other,
    })
}

fn is_permission_message(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("permission denied")
        || lower.contains("operation not permitted")
        || lower.contains("read-only file system")
}
