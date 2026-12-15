//! Local persistence for workbench task items.
//!
//! Items are stored as rows in `workbench_items`; the checklist is a JSON
//! array column. All operations are local-only — no sync, no account binding.

use rusqlite::params;

use super::Storage;
use crate::AppError;

/// One workbench item as stored in SQLite.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkbenchItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub important: bool,
    pub urgent: bool,
    pub date: String,
    pub notes: String,
    pub checklist: Vec<WorkbenchChecklistEntry>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct WorkbenchChecklistEntry {
    pub text: String,
    pub done: bool,
}

impl WorkbenchItem {
    /// Validate and normalize a workbench item coming from the frontend.
    pub(crate) fn validate(&mut self) -> Result<(), AppError> {
        if self.title.trim().is_empty() {
            return Err(AppError::validation("title"));
        }
        if self.title.chars().count() > 500 {
            return Err(AppError::validation("title"));
        }
        if !matches!(self.status.as_str(), "todo" | "doing" | "done") {
            return Err(AppError::validation("status"));
        }
        if !matches!(self.priority.as_str(), "low" | "normal" | "high") {
            return Err(AppError::validation("priority"));
        }
        if self.checklist.len() > 100 {
            return Err(AppError::validation("checklist"));
        }
        for entry in &mut self.checklist {
            if entry.text.chars().count() > 200 {
                return Err(AppError::validation("checklist"));
            }
        }
        Ok(())
    }
}

fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkbenchItem> {
    let checklist_json: String = row.get("checklist")?;
    let checklist: Vec<WorkbenchChecklistEntry> =
        serde_json::from_str(&checklist_json).unwrap_or_default();
    Ok(WorkbenchItem {
        id: row.get("id")?,
        title: row.get("title")?,
        status: row.get("status")?,
        priority: row.get("priority")?,
        important: row.get::<_, i64>("important")? != 0,
        urgent: row.get::<_, i64>("urgent")? != 0,
        date: row.get("date")?,
        notes: row.get("notes")?,
        checklist,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

impl Storage {
    /// List all workbench items, ordered by date then creation time.
    pub(crate) fn workbench_list(&self) -> Result<Vec<WorkbenchItem>, AppError> {
        let mut stmt = self
            .db
            .prepare("SELECT id, title, status, priority, important, urgent, date, notes, checklist, created_at, updated_at FROM workbench_items ORDER BY date, created_at")?;
        let items = stmt
            .query_map([], row_to_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    /// Insert or replace one workbench item.
    pub(crate) fn workbench_upsert(&mut self, item: &mut WorkbenchItem) -> Result<(), AppError> {
        item.validate()?;
        let checklist_json = serde_json::to_string(&item.checklist)
            .map_err(|_| AppError::new(crate::ErrorCode::Internal))?;
        let now = now_ts();
        let updated_at = if item.created_at == 0 { now } else { now };
        if item.created_at == 0 {
            item.created_at = now;
        }
        item.updated_at = updated_at;
        self.db.execute(
            "INSERT OR REPLACE INTO workbench_items
                (id, title, status, priority, important, urgent, date, notes, checklist, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                item.id,
                item.title,
                item.status,
                item.priority,
                item.important as i64,
                item.urgent as i64,
                item.date,
                item.notes,
                checklist_json,
                item.created_at,
                item.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Delete one workbench item by id.
    pub(crate) fn workbench_delete(&self, id: &str) -> Result<(), AppError> {
        self.db
            .execute("DELETE FROM workbench_items WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_storage() -> Storage {
        let dir = std::env::temp_dir().join(format!(
            "mailx-workbench-test-{}.db",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let storage = Storage::open(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        storage
    }

    #[test]
    fn workbench_round_trip() {
        let mut storage = test_storage();

        let mut item = WorkbenchItem {
            id: "test-1".into(),
            title: "Write report".into(),
            status: "todo".into(),
            priority: "high".into(),
            important: true,
            urgent: false,
            date: "2026-12-15".into(),
            notes: "Due Friday".into(),
            checklist: vec![
                WorkbenchChecklistEntry {
                    text: "Draft".into(),
                    done: true,
                },
                WorkbenchChecklistEntry {
                    text: "Review".into(),
                    done: false,
                },
            ],
            created_at: 0,
            updated_at: 0,
        };
        storage.workbench_upsert(&mut item).unwrap();
        assert!(item.created_at > 0);

        let items = storage.workbench_list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Write report");
        assert_eq!(items[0].important, true);
        assert_eq!(items[0].checklist.len(), 2);
        assert_eq!(items[0].checklist[0].done, true);

        storage.workbench_delete("test-1").unwrap();
        assert!(storage.workbench_list().unwrap().is_empty());
    }

    #[test]
    fn workbench_rejects_empty_title() {
        let mut storage = test_storage();
        let mut item = WorkbenchItem {
            id: "x".into(),
            title: "  ".into(),
            status: "todo".into(),
            priority: "normal".into(),
            important: false,
            urgent: false,
            date: "2026-12-15".into(),
            notes: "".into(),
            checklist: vec![],
            created_at: 0,
            updated_at: 0,
        };
        assert!(storage.workbench_upsert(&mut item).is_err());
    }
}
