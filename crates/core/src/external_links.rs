use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::icebox::{ICEBOX_WEEK_ID, ensure_icebox_week_tx};
use crate::ops::{ensure_week_tx, insert_block_row, last_sort_key, merge_field_clocks, upsert_fts};
use crate::undo::{capture_block_snapshot, record_block_batch_tx, snapshot_as_deleted};
use crate::week_math::{
    new_id, next_hlc_after, normalize_week_start, parse_iso_date, sort_key_between,
};
use crate::{
    BlockKind, CoreError, DayKey, ExternalImportResult, ExternalLink, ExternalLinkState,
    ExternalLinkStatus, Store,
};

#[path = "url_sanitize.rs"]
mod url_sanitize;

pub use url_sanitize::sanitize_external_url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalImportItem {
    pub connector_id: String,
    pub source_kind: String,
    pub source_label: String,
    pub external_id: String,
    pub external_url: Option<String>,
    pub text_md: String,
    pub target_day: DayKey,
    pub target_backlog: bool,
    pub minutes: Option<i64>,
    /// `YYYY-MM-DD`. Blocks have no due column, so it lands in the text as `📅 YYYY-MM-DD`,
    /// the Obsidian Tasks form the vault scan already reads back.
    pub due_date: Option<String>,
    pub goal_id: Option<String>,
    pub force_revive: bool,
}

fn slug_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
}

pub fn validate_connector_id(raw: &str) -> Result<String, CoreError> {
    if raw.len() <= 96
        && raw.split_once(':').is_some_and(|(kind, namespace)| {
            !kind.is_empty()
                && kind.bytes().all(slug_byte)
                && !namespace.is_empty()
                && namespace.bytes().all(|b| slug_byte(b) || b == b'.')
        })
    {
        return Ok(raw.to_owned());
    }
    Err(CoreError::Validation(
        "expected a namespaced connector ID".into(),
    ))
}

pub fn validate_connector_actor(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    let slug = clean
        .strip_prefix("connector:")
        .or_else(|| clean.strip_prefix("mcp:"))
        .unwrap_or(&clean);
    let slug: String = slug
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '_' | '-' | '.' => c,
            _ => '-',
        })
        .take(86)
        .collect();
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        return "connector:external".into();
    }
    format!("connector:{slug}")
}

fn link_columns(row: &Row<'_>) -> rusqlite::Result<ExternalLink> {
    Ok(ExternalLink {
        id: row.get(0)?,
        block_id: row.get(1)?,
        connector_id: row.get(2)?,
        source_kind: row.get(3)?,
        source_label: row.get(4)?,
        external_id: row.get(5)?,
        external_url: row.get(6)?,
        synced_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

const LINK_COLUMNS: &str = "l.id, l.block_id, l.connector_id, l.source_kind, l.source_label,
                            l.external_id, l.external_url, l.synced_at, l.updated_at";

pub(crate) fn list_all_external_links_conn(
    conn: &Connection,
) -> Result<Vec<ExternalLink>, CoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {LINK_COLUMNS} FROM external_links l ORDER BY l.id"
    ))?;
    Ok(stmt
        .query_map([], link_columns)?
        .collect::<Result<_, _>>()?)
}

pub(crate) fn repoint_links_on_rollover_tx(
    tx: &Transaction<'_>,
    src_id: &str,
    new_block_id: &str,
    hlc: &str,
) -> Result<(), CoreError> {
    let mut stmt =
        tx.prepare("SELECT id, field_clocks, updated_at FROM external_links WHERE block_id = ?1")?;
    let links = stmt
        .query_map([src_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, clocks, prev) in links {
        let stamp = if prev.as_str() >= hlc {
            next_hlc_after(Some(&prev))
        } else {
            hlc.to_owned()
        };
        let clocks = merge_field_clocks(&clocks, &[("block_id", &stamp)]);
        tx.execute(
            "UPDATE external_links SET block_id = ?1, updated_at = ?2, field_clocks = ?3 WHERE id = ?4",
            params![new_block_id, stamp, clocks, id],
        )?;
    }
    Ok(())
}

fn block_clocks(raw: &str) -> BTreeMap<String, String> {
    serde_json::from_str(raw).unwrap_or_default()
}

impl Store {
    pub fn import_external_items(
        &mut self,
        week_start: &str,
        label: &str,
        actor: &str,
        items: &[ExternalImportItem],
    ) -> Result<ExternalImportResult, CoreError> {
        let week_start = normalize_week_start(week_start)?;
        let label: String = label.trim().chars().take(80).collect();
        let mut result = ExternalImportResult {
            undo_label: if label.is_empty() {
                "Import external items".into()
            } else {
                label
            },
            ..Default::default()
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let mut seen = HashSet::new();
        for item in items {
            let connector_id = validate_connector_id(&item.connector_id)?;
            let url = item
                .external_url
                .as_deref()
                .map(sanitize_external_url)
                .transpose()?;
            let base = item.text_md.trim();
            if item.external_id.trim().is_empty()
                || item.source_kind.trim().is_empty()
                || base.is_empty()
                || item.minutes.is_some_and(|minutes| minutes < 0)
            {
                return Err(CoreError::Validation(
                    "external items require an ID, source kind, text, and nonnegative minutes"
                        .into(),
                ));
            }
            // Composed before the change check so a re-import with the same date is unchanged.
            let text = match item.due_date.as_deref().map(str::trim) {
                Some(due) if !due.is_empty() && !base.contains('📅') => {
                    parse_iso_date(due)?;
                    format!("{base} 📅 {due}")
                }
                _ => base.to_owned(),
            };
            let text = text.as_str();
            // Keep the first selected occurrence and at most one undo pair per block.
            if !seen.insert((&item.connector_id, &item.external_id)) {
                result.skipped_existing += 1;
                continue;
            }
            let existing = tx
                .query_row(
                    "SELECT id, block_id, field_clocks, updated_at FROM external_links
                 WHERE connector_id = ?1 AND external_id = ?2",
                    params![connector_id, item.external_id],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()?;
            let prev = match existing.as_ref() {
                Some((_, id, _, _)) => match capture_block_snapshot(&tx, id) {
                    Ok(snap) => Some(snap),
                    Err(CoreError::NotFound(_)) => None,
                    Err(err) => return Err(err),
                },
                None => None,
            };
            let hlc = next_hlc_after(
                existing
                    .as_ref()
                    .map(|(_, _, _, stamp)| stamp.as_str())
                    .max(prev.as_ref().map(|snap| snap.updated_at.as_str())),
            );
            let mut link_fields = vec![
                ("source_label", hlc.as_str()),
                ("external_url", &hlc),
                ("synced_at", &hlc),
            ];
            let block_id = if let Some(snap) =
                prev.as_ref().filter(|snap| snap.deleted_at.is_none())
            {
                let clocks = block_clocks(&snap.field_clocks);
                let fields = [
                    ("text_md", snap.text_md != text),
                    ("minutes", snap.minutes != item.minutes),
                ]
                .into_iter()
                .filter(|(_, changed)| *changed)
                .map(|(field, _)| (field, hlc.as_str()))
                .collect::<Vec<_>>();
                if fields.is_empty()
                    || clocks.contains_key("user_edited_text")
                    || clocks.contains_key("user_edited_minutes")
                {
                    result.skipped_existing += 1;
                } else {
                    let clocks = merge_field_clocks(&snap.field_clocks, &fields);
                    tx.execute(
                        "UPDATE blocks SET text_md = ?1, minutes = ?2, updated_at = ?3, field_clocks = ?4 WHERE id = ?5",
                        params![text, item.minutes, hlc, clocks, snap.id],
                    )?;
                    if snap.text_md != text {
                        upsert_fts(&tx, &snap.id, text)?;
                    }
                    before.push(snap.clone());
                    after.push(capture_block_snapshot(&tx, &snap.id)?);
                    result.updated += 1;
                }
                snap.id.clone()
            } else {
                if !item.force_revive
                    && prev.as_ref().is_some_and(|snap| {
                        block_clocks(&snap.field_clocks).contains_key("user_deleted")
                    })
                {
                    result.skipped_tombstoned += 1;
                    continue;
                }
                let (week, day) = if item.target_backlog {
                    ensure_icebox_week_tx(&tx)?;
                    (ICEBOX_WEEK_ID.to_owned(), DayKey::Notes)
                } else {
                    (ensure_week_tx(&tx, &week_start)?.0, item.target_day)
                };
                let block_id = if let Some(snap) = prev {
                    let sort_key =
                        sort_key_between(last_sort_key(&tx, &week, day)?.as_deref(), None);
                    let mut clocks = block_clocks(&snap.field_clocks);
                    clocks.remove("user_deleted");
                    clocks.remove("user_edited_text");
                    clocks.remove("user_edited_minutes");
                    for field in [
                        "week_id",
                        "day_key",
                        "text_md",
                        "done",
                        "minutes",
                        "goal_id",
                        "sort_key",
                        "deleted_at",
                    ] {
                        clocks.insert(field.into(), hlc.clone());
                    }
                    let clocks = serde_json::to_string(&clocks)
                        .map_err(|err| CoreError::Database(err.to_string()))?;
                    tx.execute(
                        "UPDATE blocks SET week_id = ?1, day_key = ?2, text_md = ?3, done = 0, minutes = ?4,
                         goal_id = ?5, sort_key = ?6, deleted_at = NULL, updated_at = ?7, field_clocks = ?8
                         WHERE id = ?9",
                        params![week, day.as_str(), text, item.minutes, item.goal_id, sort_key, hlc, clocks, snap.id],
                    )?;
                    upsert_fts(&tx, &snap.id, text)?;
                    after.push(capture_block_snapshot(&tx, &snap.id)?);
                    let id = snap.id.clone();
                    before.push(snap);
                    id
                } else {
                    let id = insert_block_row(
                        &tx,
                        &week,
                        day,
                        BlockKind::Todo,
                        text,
                        item.minutes,
                        item.goal_id.as_deref(),
                    )?;
                    let snap = capture_block_snapshot(&tx, &id)?;
                    before.push(snapshot_as_deleted(&snap));
                    after.push(snap);
                    link_fields.push(("block_id", &hlc));
                    id
                };
                result.created_block_ids.push(block_id.clone());
                if existing.is_some() {
                    result.revived += 1;
                } else {
                    result.added += 1;
                }
                block_id
            };
            let (id, clocks) = existing.map_or_else(
                || {
                    link_fields.extend([
                        ("source_kind", hlc.as_str()),
                        ("connector_id", &hlc),
                        ("external_id", &hlc),
                    ]);
                    (new_id(), "{}".into())
                },
                |(id, _, clocks, _)| (id, clocks),
            );
            tx.execute(
                "INSERT INTO external_links (id, block_id, connector_id, source_kind, source_label,
                 external_id, external_url, synced_at, updated_at, field_clocks)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET block_id = excluded.block_id, source_label = excluded.source_label,
                     external_url = excluded.external_url, synced_at = excluded.synced_at,
                     updated_at = excluded.updated_at, field_clocks = excluded.field_clocks",
                params![id, block_id, connector_id, item.source_kind, item.source_label, item.external_id,
                        url, hlc, merge_field_clocks(&clocks, &link_fields)],
            )?;
        }
        if !before.is_empty() {
            record_block_batch_tx(
                &tx,
                &result.undo_label,
                &before,
                &after,
                &validate_connector_actor(actor),
            )?;
        }
        tx.commit()?;
        Ok(result)
    }

    pub fn lookup_external_link_statuses(
        &self,
        connector_id: &str,
        external_ids: &[String],
    ) -> Result<Vec<ExternalLinkStatus>, CoreError> {
        let connector_id = validate_connector_id(connector_id)?;
        let tx = self.conn.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            "SELECT b.id, w.start_date, b.day_key, b.done, b.deleted_at, b.field_clocks
             FROM external_links l JOIN blocks b ON b.id = l.block_id JOIN weeks w ON w.id = b.week_id
             WHERE l.connector_id = ?1 AND l.external_id = ?2",
        )?;
        let mut statuses = Vec::with_capacity(external_ids.len());
        for external_id in external_ids {
            let mut status = ExternalLinkStatus {
                connector_id: connector_id.clone(),
                external_id: external_id.clone(),
                state: ExternalLinkState::New,
                block_id: None,
                week_start: None,
                day_key: None,
                done: false,
            };
            let mut rows = stmt.query(params![connector_id, external_id])?;
            if let Some(row) = rows.next()? {
                status.block_id = row.get(0)?;
                status.week_start = row.get(1)?;
                status.day_key = Some(DayKey::parse(&row.get::<_, String>(2)?)?);
                status.done = row.get(3)?;
                status.state = if row.get::<_, Option<String>>(4)?.is_none() {
                    ExternalLinkState::Active
                } else if block_clocks(&row.get::<_, String>(5)?).contains_key("user_deleted") {
                    ExternalLinkState::UserDeleted
                } else {
                    ExternalLinkState::Undone
                };
            }
            statuses.push(status);
        }
        Ok(statuses)
    }

    pub fn list_external_links_for_week(
        &self,
        week_start: &str,
    ) -> Result<Vec<ExternalLink>, CoreError> {
        let week = normalize_week_start(week_start)?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {LINK_COLUMNS} FROM external_links l JOIN blocks b ON b.id = l.block_id
             JOIN weeks w ON w.id = b.week_id WHERE b.deleted_at IS NULL
             AND (w.start_date = ?1 OR b.week_id = ?2) ORDER BY l.id"
        ))?;
        Ok(stmt
            .query_map(params![week, ICEBOX_WEEK_ID], link_columns)?
            .collect::<Result<_, _>>()?)
    }
}
