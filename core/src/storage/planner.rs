//! Persistence for local planner items (calendar events and to-dos).
use chrono::{SecondsFormat, Utc};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Storage;
use crate::error::{AppError, ErrorCode};
use crate::mail::planner::{
    MAX_PLANNER_TITLE_CHARS, PlannerItem, PlannerKind, clean_notes, clean_optional, is_too_many,
    not_found, validate_new, validate_update,
};
use crate::mail::{CreatePlannerItemRequest, UpdatePlannerItemRequest};

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<PlannerItem> {
    let kind: String = row.get("kind")?;
    let all_day: i64 = row.get("all_day")?;
    let done: i64 = row.get("done")?;
    Ok(PlannerItem {
        id: row.get("id")?,
        kind: PlannerKind::from_db(&kind).unwrap_or(PlannerKind::Task),
        title: row.get("title")?,
        start_at: row.get("start_at")?,
        end_at: row.get("end_at")?,
        all_day: all_day != 0,
        remind_at: row.get("remind_at")?,
        location: row.get("location")?,
        url: row.get("url")?,
        notes: row.get("notes")?,
        matched_text: row.get("matched_text")?,
        email_id: row.get("email_id")?,
        account_id: row.get("account_id")?,
        done: done != 0,
        sort_order: row.get("sort_order")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

const COLUMNS: &str = "id, kind, title, start_at, end_at, all_day, remind_at, location, url, notes, matched_text, email_id, account_id, done, sort_order, created_at, updated_at";

/// Minimal row for the periodic reminder worker: avoids loading notes,
/// matched text, locations and other unused fields for every planner item.
pub(crate) struct DuePlannerReminder {
    pub(crate) id: String,
    pub(crate) kind: PlannerKind,
    pub(crate) title: String,
    pub(crate) remind_at: String,
}

impl Storage {
    pub(crate) fn list_due_planner_reminders(&self) -> Result<Vec<DuePlannerReminder>, AppError> {
        let mut stmt = self.db.prepare_cached(
            "SELECT id, kind, title, remind_at FROM planner_items
             WHERE done = 0 AND remind_at IS NOT NULL
             ORDER BY remind_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let kind: String = row.get("kind")?;
            Ok(DuePlannerReminder {
                id: row.get("id")?,
                kind: PlannerKind::from_db(&kind).unwrap_or(PlannerKind::Task),
                title: row.get("title")?,
                remind_at: row.get("remind_at")?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn list_planner_items(&self) -> Result<Vec<PlannerItem>, AppError> {
        let mut stmt = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM planner_items ORDER BY sort_order ASC, CASE WHEN start_at IS NULL THEN 1 ELSE 0 END ASC, start_at ASC, created_at ASC"
        ))?;
        let rows = stmt.query_map([], row_to_item)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub(crate) fn get_planner_item(&self, id: &str) -> Result<Option<PlannerItem>, AppError> {
        self.db
            .query_row(
                &format!("SELECT {COLUMNS} FROM planner_items WHERE id = ?1"),
                params![id],
                row_to_item,
            )
            .optional()
            .map_err(Into::into)
    }

    pub(crate) fn create_planner_item(
        &mut self,
        request: &CreatePlannerItemRequest,
    ) -> Result<PlannerItem, AppError> {
        validate_new(request)?;
        let count: i64 = self
            .db
            .query_row("SELECT COUNT(*) FROM planner_items", [], |row| row.get(0))?;
        if is_too_many(count as usize) {
            return Err(AppError::new(ErrorCode::Conflict));
        }

        let id = Uuid::new_v4().hyphenated().to_string();
        let timestamp = now();
        let title = request.title.trim().to_owned();
        let start_at = clean_optional(request.start_at.clone(), "startAt")?;
        let end_at = clean_optional(request.end_at.clone(), "endAt")?;
        let remind_at = clean_optional(request.remind_at.clone(), "remindAt")?;
        let location = clean_optional(request.location.clone(), "location")?;
        let url = clean_optional(request.url.clone(), "url")?;
        let notes = clean_notes(request.notes.clone())?;
        let matched_text = clean_optional(request.matched_text.clone(), "matchedText")?;
        let email_id = clean_optional(request.email_id.clone(), "emailId")?;
        let account_id = clean_optional(request.account_id.clone(), "accountId")?;

        self.db.execute(
            "INSERT INTO planner_items (id, kind, title, start_at, end_at, all_day, remind_at, location, url, notes, matched_text, email_id, account_id, done, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14, ?15, ?16)",
            params![
                id,
                request.kind.as_str(),
                title,
                start_at,
                end_at,
                if request.all_day { 1 } else { 0 },
                remind_at,
                location,
                url,
                notes,
                matched_text,
                email_id,
                account_id,
                count,
                timestamp,
                timestamp,
            ],
        )?;
        self.get_planner_item(&id)?.ok_or_else(not_found)
    }

    pub(crate) fn update_planner_item(
        &mut self,
        request: &UpdatePlannerItemRequest,
    ) -> Result<PlannerItem, AppError> {
        validate_update(request)?;
        let existing = self.get_planner_item(&request.id)?.ok_or_else(not_found)?;
        let title = match request.title.as_ref() {
            Some(value) => value.trim().to_owned(),
            None => existing.title,
        };
        let start_at = match request.start_at.as_ref() {
            Some(value) => clean_optional(value.clone(), "startAt")?,
            None => existing.start_at,
        };
        let end_at = match request.end_at.as_ref() {
            Some(value) => clean_optional(value.clone(), "endAt")?,
            None => existing.end_at,
        };
        let all_day = request.all_day.unwrap_or(existing.all_day);
        let remind_at = match request.remind_at.as_ref() {
            Some(value) => clean_optional(value.clone(), "remindAt")?,
            None => existing.remind_at,
        };
        let location = match request.location.as_ref() {
            Some(value) => clean_optional(value.clone(), "location")?,
            None => existing.location,
        };
        let url = match request.url.as_ref() {
            Some(value) => clean_optional(value.clone(), "url")?,
            None => existing.url,
        };
        let notes = match request.notes.as_ref() {
            Some(value) => clean_notes(value.clone())?,
            None => existing.notes,
        };
        let done = request.done.unwrap_or(existing.done);
        self.db.execute(
            "UPDATE planner_items SET title = ?2, start_at = ?3, end_at = ?4, all_day = ?5, remind_at = ?6, location = ?7, url = ?8, notes = ?9, done = ?10, updated_at = ?11 WHERE id = ?1",
            params![
                request.id,
                title,
                start_at,
                end_at,
                if all_day { 1 } else { 0 },
                remind_at,
                location,
                url,
                notes,
                if done { 1 } else { 0 },
                now(),
            ],
        )?;
        self.get_planner_item(&request.id)?.ok_or_else(not_found)
    }

    pub(crate) fn delete_planner_item(&mut self, id: &str) -> Result<(), AppError> {
        let deleted = self
            .db
            .execute("DELETE FROM planner_items WHERE id = ?1", params![id])?;
        if deleted == 0 {
            return Err(not_found());
        }
        Ok(())
    }

    /// Full item listing used as the encrypted payload for both E2EE cloud
    /// sync and offline `.mailxbak` archives.
    pub(crate) fn export_synced_planner_items(&self) -> Result<Vec<PlannerItem>, AppError> {
        self.list_planner_items()
    }

    /// Upserts one item decrypted from a sync document or backup archive.
    /// Remote payloads are validated like local input before touching the DB.
    pub(crate) fn apply_synced_planner_item(
        &mut self,
        item: &PlannerItem,
        now: &str,
    ) -> Result<(), AppError> {
        if Uuid::parse_str(&item.id).is_err()
            || item.id.len() != 36
            || PlannerKind::from_db(item.kind.as_str()).is_none()
        {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        let title = item.title.trim();
        if title.is_empty() || title.chars().count() > MAX_PLANNER_TITLE_CHARS {
            return Err(AppError::new(ErrorCode::SyncCorruptData));
        }
        let start_at = clean_optional(item.start_at.clone(), "startAt")?;
        let end_at = clean_optional(item.end_at.clone(), "endAt")?;
        let remind_at = clean_optional(item.remind_at.clone(), "remindAt")?;
        let location = clean_optional(item.location.clone(), "location")?;
        let url = clean_optional(item.url.clone(), "url")?;
        let notes = clean_notes(item.notes.clone())?;
        let matched_text = clean_optional(item.matched_text.clone(), "matchedText")?;
        let email_id = clean_optional(item.email_id.clone(), "emailId")?;
        let account_id = clean_optional(item.account_id.clone(), "accountId")?;
        let created_at = if item.created_at.trim().is_empty() {
            now
        } else {
            &item.created_at
        };

        self.db.execute(
            "INSERT INTO planner_items (id, kind, title, start_at, end_at, all_day, remind_at, location, url, notes, matched_text, email_id, account_id, done, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind,
                 title = excluded.title,
                 start_at = excluded.start_at,
                 end_at = excluded.end_at,
                 all_day = excluded.all_day,
                 remind_at = excluded.remind_at,
                 location = excluded.location,
                 url = excluded.url,
                 notes = excluded.notes,
                 matched_text = excluded.matched_text,
                 email_id = excluded.email_id,
                 account_id = excluded.account_id,
                 done = excluded.done,
                 sort_order = excluded.sort_order,
                 updated_at = excluded.updated_at",
            params![
                item.id,
                item.kind.as_str(),
                title,
                start_at,
                end_at,
                if item.all_day { 1 } else { 0 },
                remind_at,
                location,
                url,
                notes,
                matched_text,
                email_id,
                account_id,
                if item.done { 1 } else { 0 },
                item.sort_order,
                created_at,
                now,
            ],
        )?;
        Ok(())
    }

    /// Idempotent remote deletion; a tombstone may arrive for an item that was
    /// already removed locally.
    pub(crate) fn delete_synced_planner_item(&self, id: &str) -> Result<(), AppError> {
        self.db
            .execute("DELETE FROM planner_items WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::planner::MAX_PLANNER_TEXT_CHARS;

    fn storage() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().unwrap();
        let db = Storage::open(dir.path()).unwrap();
        (dir, db)
    }

    fn new_request(title: &str) -> CreatePlannerItemRequest {
        CreatePlannerItemRequest {
            kind: PlannerKind::Task,
            title: title.to_owned(),
            start_at: None,
            end_at: None,
            all_day: false,
            remind_at: None,
            location: None,
            url: None,
            notes: None,
            matched_text: None,
            email_id: None,
            account_id: None,
        }
    }

    #[test]
    fn planner_items_roundtrip_with_source_email() {
        let (_dir, mut db) = storage();
        let mut request = new_request("Prepare report");
        request.start_at = Some("2026-12-20T09:00:00Z".to_owned());
        request.email_id = Some("mail-1".to_owned());
        request.account_id = Some("account-1".to_owned());
        request.notes = Some("from email".to_owned());
        let created = db.create_planner_item(&request).unwrap();
        assert_eq!(created.title, "Prepare report");
        assert_eq!(created.kind, PlannerKind::Task);
        assert!(!created.done);
        assert_eq!(created.email_id.as_deref(), Some("mail-1"));
        assert_eq!(created.account_id.as_deref(), Some("account-1"));
        assert_eq!(created.notes.as_deref(), Some("from email"));

        let listed = db.list_planner_items().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);

        let updated = db
            .update_planner_item(&UpdatePlannerItemRequest {
                id: created.id.clone(),
                title: None,
                start_at: None,
                end_at: None,
                all_day: None,
                remind_at: None,
                location: None,
                url: None,
                notes: None,
                done: Some(true),
            })
            .unwrap();
        assert!(updated.done);
        db.delete_planner_item(&created.id).unwrap();
        assert!(db.list_planner_items().unwrap().is_empty());
    }

    #[test]
    fn planner_items_reject_empty_title_and_missing_update() {
        let (_dir, mut db) = storage();
        assert!(db.create_planner_item(&new_request("   ")).is_err());
        let request = UpdatePlannerItemRequest {
            id: "missing".to_owned(),
            title: None,
            start_at: None,
            end_at: None,
            all_day: None,
            remind_at: None,
            location: None,
            url: None,
            notes: None,
            done: None,
        };
        assert!(db.update_planner_item(&request).is_err());
        assert!(db.delete_planner_item("missing").is_err());
    }

    #[test]
    fn planner_items_clean_oversized_control_text() {
        let (_dir, mut db) = storage();
        let mut request = new_request("Long notes");
        request.notes = Some(format!(
            "ok\u{0007}{}",
            "x".repeat(MAX_PLANNER_TEXT_CHARS + 50)
        ));
        let created = db.create_planner_item(&request).unwrap();
        assert!(created.notes.unwrap().starts_with("ok"));
    }
}
