use chrono::Utc;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::calendar::iso_week_label;
use crate::model::{BlockKind, CoreError, DayKey, ExportResult, WeekView};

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
        out.push_str(&format!("> *{}*\n\n", week.intention.trim()));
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
            let mut line = format!("{prefix}{}", b.text_md);
            if let Some(m) = b.minutes
                && m > 0
            {
                line.push_str(&format!(" ({})", format_mins(m)));
            }
            if let Some(gid) = b.goal_id.as_deref()
                && let Some(gname) = goal_names.get(gid)
            {
                line.push_str(&format!(" `#{gname}`"));
                if b.done
                    && let Some(m) = b.minutes
                {
                    *goal_done_minutes.entry(gname).or_insert(0) += m;
                }
            }
            if b.carries > 0 {
                line.push_str(&format!(" [carried x{}]", b.carries));
                if !b.done {
                    carried_items.push((b.text_md.clone(), b.carries));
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
            out.push_str(&format!("- **{name}:** {}\n", format_mins(mins)));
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

    out.push_str(SUMMARY_END_SENTINEL);
    out.push('\n');
    Ok(out)
}

/// Merge a fresh generated summary with an existing file, preserving all human prose below
/// `<!-- kuro-fetch:summary:end -->` (or preserving the entire existing body if the sentinel is absent).
pub fn merge_review_markdown(existing: &str, fresh_summary: &str) -> (String, bool) {
    let split = existing
        .split_once(SUMMARY_END_SENTINEL)
        .or_else(|| existing.split_once(LEGACY_SUMMARY_END_SENTINEL));
    if let Some((_, tail)) = split {
        let preserved = tail.trim_start_matches('\n');
        if preserved.is_empty() {
            return (fresh_summary.to_string(), false);
        }
        return (format!("{fresh_summary}\n{preserved}"), true);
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

fn ensure_dir_within_root(root: Option<&Path>, dir: &Path) -> Result<PathBuf, CoreError> {
    let root_real = root.map(std::fs::canonicalize).transpose()?;
    if let Some(ref allowed) = root_real {
        let mut existing = dir;
        while let Err(err) = std::fs::symlink_metadata(existing) {
            if err.kind() != std::io::ErrorKind::NotFound {
                return Err(err.into());
            }
            existing = existing
                .parent()
                .ok_or_else(|| CoreError::Validation("invalid export target path".to_string()))?;
        }
        let existing_real = std::fs::canonicalize(existing)?;
        if !existing_real.starts_with(allowed) {
            return Err(CoreError::Validation(
                "export destination must stay inside the configured Obsidian folder".to_string(),
            ));
        }
    }
    std::fs::create_dir_all(dir)?;
    let canonical_dir = std::fs::canonicalize(dir)?;
    if let Some(ref allowed) = root_real
        && !canonical_dir.starts_with(allowed)
    {
        return Err(CoreError::Validation(
            "export destination must stay inside the configured Obsidian folder".to_string(),
        ));
    }
    Ok(canonical_dir)
}

fn read_existing_regular_file(path: &Path) -> Result<Option<String>, CoreError> {
    let link_meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if link_meta.file_type().is_symlink() {
        return Err(CoreError::Validation(
            "export destination must not be a symlink".to_string(),
        ));
    }
    if !link_meta.file_type().is_file() {
        return Err(CoreError::Validation(
            "export destination must be a regular file".to_string(),
        ));
    }
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let open_meta = file.metadata()?;
        if open_meta.dev() != link_meta.dev() || open_meta.ino() != link_meta.ino() {
            return Err(CoreError::Validation(
                "export destination changed during open".to_string(),
            ));
        }
    }
    let mut out = String::new();
    file.read_to_string(&mut out)?;
    Ok(Some(out))
}

fn write_week_review_markdown_inner(
    confined_root: Option<&Path>,
    target: &Path,
    week: &WeekView,
) -> Result<ExportResult, CoreError> {
    let file_path = resolve_week_review_path(target, &week.start_date);
    let parent = file_path
        .parent()
        .ok_or_else(|| CoreError::Validation("invalid export target path".to_string()))?;
    let canonical_parent = ensure_dir_within_root(confined_root, parent)?;
    let file_name = file_path
        .file_name()
        .ok_or_else(|| CoreError::Validation("missing export filename".to_string()))?;
    let canonical_file = canonical_parent.join(file_name);

    let fresh = render_week_markdown(week)?;
    let (final_content, preserved_notes) =
        if let Some(existing) = read_existing_regular_file(&canonical_file)? {
            merge_review_markdown(&existing, &fresh)
        } else {
            (format!("{fresh}\n## Reflections\n\n"), false)
        };

    let stem = canonical_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("kuro-fetch-export");
    write_atomic_exclusive(
        &canonical_parent,
        &canonical_file,
        stem,
        final_content.as_bytes(),
    )?;

    Ok(ExportResult {
        path: canonical_file.to_string_lossy().to_string(),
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

fn write_atomic_exclusive(
    dir: &Path,
    dest: &Path,
    stem: &str,
    bytes: &[u8],
) -> Result<(), CoreError> {
    use std::io::Write;
    let pid = std::process::id();
    for attempt in 0..32_u32 {
        let nonce = crate::week_math::next_hlc();
        let tmp_path = dir.join(format!(".{stem}.{pid}.{nonce}.{attempt}.tmp"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(mut file) => {
                if let Err(err) = file
                    .write_all(bytes)
                    .and_then(|()| file.sync_all())
                    .and_then(|()| {
                        drop(file);
                        std::fs::rename(&tmp_path, dest)
                    })
                {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(err.into());
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Err(CoreError::Io(
        "failed to create unique export temp file".to_string(),
    ))
}
