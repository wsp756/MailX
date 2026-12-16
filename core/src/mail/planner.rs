//! Local planner items: calendar events and to-dos, either added from an AI
//! action item or created by hand. Everything is stored locally; `email_id`
//! links an item back to the source message so the UI can jump to it.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::{AppError, ErrorCode};

pub const MAX_PLANNER_TITLE_CHARS: usize = 300;
pub const MAX_PLANNER_NOTES_CHARS: usize = 4000;
pub const MAX_PLANNER_TEXT_CHARS: usize = 500;
pub const MAX_PLANNER_ITEMS: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlannerKind {
    Event,
    Task,
}

impl PlannerKind {
    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "event" => Some(Self::Event),
            "task" => Some(Self::Task),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Event => "event",
            Self::Task => "task",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlannerItem {
    pub id: String,
    pub kind: PlannerKind,
    pub title: String,
    /// RFC 3339 timestamp with offset, or `YYYY-MM-DD` when `all_day` is true.
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub all_day: bool,
    /// RFC 3339 timestamp with offset for an optional alarm; NULL means none.
    pub remind_at: Option<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    /// Short excerpt from the source email for user verification.
    pub matched_text: Option<String>,
    /// Source message id; used to jump back to the email.
    pub email_id: Option<String>,
    pub account_id: Option<String>,
    /// Completed/archived flag for tasks; ignored by events.
    pub done: bool,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreatePlannerItemRequest {
    pub kind: PlannerKind,
    pub title: String,
    #[serde(default)]
    pub start_at: Option<String>,
    #[serde(default)]
    pub end_at: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub remind_at: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub matched_text: Option<String>,
    #[serde(default)]
    pub email_id: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdatePlannerItemRequest {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub start_at: Option<Option<String>>,
    #[serde(default)]
    pub end_at: Option<Option<String>>,
    #[serde(default)]
    pub all_day: Option<bool>,
    #[serde(default)]
    pub remind_at: Option<Option<String>>,
    #[serde(default)]
    pub location: Option<Option<String>>,
    #[serde(default)]
    pub url: Option<Option<String>>,
    #[serde(default)]
    pub notes: Option<Option<String>>,
    #[serde(default)]
    pub done: Option<bool>,
}

fn clean(
    value: Option<String>,
    max: usize,
    field: &'static str,
) -> Result<Option<String>, AppError> {
    let Some(raw) = value else { return Ok(None) };
    let trimmed: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max)
        .collect();
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max {
        return Err(AppError::validation(field));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Timestamps are either `YYYY-MM-DD` (all-day) or an RFC 3339 value. We only
/// validate the shape here; the UI owns display formatting.
fn validate_timestamp(
    value: Option<&str>,
    all_day: bool,
    field: &'static str,
) -> Result<(), AppError> {
    let Some(raw) = value else { return Ok(()) };
    if raw.is_empty() {
        return Ok(());
    }
    if all_day {
        if raw.len() == 10 && raw.chars().filter(|c| *c == '-').count() == 2 {
            return Ok(());
        }
        return Err(AppError::validation(field));
    }
    if chrono::DateTime::parse_from_rfc3339(raw).is_ok() {
        return Ok(());
    }
    Err(AppError::validation(field))
}

pub(crate) fn validate_new(request: &CreatePlannerItemRequest) -> Result<(), AppError> {
    let title = request.title.trim();
    if title.is_empty() || title.chars().count() > MAX_PLANNER_TITLE_CHARS {
        return Err(AppError::validation("title"));
    }
    validate_timestamp(request.start_at.as_deref(), request.all_day, "startAt")?;
    validate_timestamp(request.end_at.as_deref(), request.all_day, "endAt")?;
    validate_reminder(request.remind_at.as_deref())?;
    Ok(())
}

/// A reminder must be an exact moment, never an all-day `YYYY-MM-DD`.
fn validate_reminder(value: Option<&str>) -> Result<(), AppError> {
    let Some(raw) = value else { return Ok(()) };
    if raw.is_empty() {
        return Ok(());
    }
    if chrono::DateTime::parse_from_rfc3339(raw).is_ok() {
        return Ok(());
    }
    Err(AppError::validation("remindAt"))
}

pub(crate) fn validate_update(request: &UpdatePlannerItemRequest) -> Result<(), AppError> {
    if let Some(title) = request.title.as_ref() {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > MAX_PLANNER_TITLE_CHARS {
            return Err(AppError::validation("title"));
        }
    }
    if let Some(all_day) = request.all_day {
        if let Some(start) = request.start_at.as_ref().and_then(|v| v.as_deref()) {
            validate_timestamp(Some(start), all_day, "startAt")?;
        }
        if let Some(end) = request.end_at.as_ref().and_then(|v| v.as_deref()) {
            validate_timestamp(Some(end), all_day, "endAt")?;
        }
    }
    if let Some(reminder) = request.remind_at.as_ref().and_then(|v| v.as_deref()) {
        validate_reminder(Some(reminder))?;
    }
    Ok(())
}

pub(crate) fn clean_optional(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<String>, AppError> {
    clean(value, MAX_PLANNER_TEXT_CHARS, field)
}

pub(crate) fn clean_notes(value: Option<String>) -> Result<Option<String>, AppError> {
    clean(value, MAX_PLANNER_NOTES_CHARS, "notes")
}

pub fn is_too_many(count: usize) -> bool {
    count >= MAX_PLANNER_ITEMS
}

pub fn not_found() -> AppError {
    AppError::new(ErrorCode::NotFound)
}
