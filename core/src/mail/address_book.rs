//! Per-account address book entries kept only in the local database.
//! Unlike recipient suggestions derived from cached mail, these records are
//! explicitly created by the user and can carry arbitrary contact details.
use std::collections::HashSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AppError;

/// Longest display name accepted for one contact.
pub const MAX_CONTACT_NAME_CHARS: usize = 80;
/// Longest ordinary text field accepted for one contact.
pub const MAX_CONTACT_TEXT_CHARS: usize = 320;
/// Longest note accepted for one contact.
pub const MAX_CONTACT_NOTES_CHARS: usize = 2000;
/// Longest email address accepted for one contact.
pub const MAX_CONTACT_EMAIL_CHARS: usize = 320;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MailContact {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    /// Compatibility mirror of the first group in `group_names`.
    pub group_name: String,
    /// All groups this contact belongs to.
    pub group_names: Vec<String>,
    pub company: String,
    pub department: String,
    pub position: String,
    pub role: String,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Contact fields shared by create and update requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MailContactFields {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub group_names: Vec<String>,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub department: String,
    #[serde(default)]
    pub position: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateMailContactRequest {
    pub account_id: String,
    #[serde(flatten)]
    pub fields: MailContactFields,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateMailContactRequest {
    pub id: String,
    #[serde(flatten)]
    pub fields: MailContactFields,
}

/// How a contact is saved from a mail address card. An existing contact with
/// the same email is updated instead of duplicated.
pub type UpsertMailContactRequest = CreateMailContactRequest;

/// Validates and normalizes a contact email the same way sender rules do:
/// trimmed and ASCII-lowercased, with a single `@` and a dotted domain.
pub fn normalize_contact_email(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty()
        || value.chars().count() > MAX_CONTACT_EMAIL_CHARS
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(AppError::validation("email"));
    }
    let Some((local, domain)) = value.split_once('@') else {
        return Err(AppError::validation("email"));
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(AppError::validation("email"));
    }
    Ok(value.to_ascii_lowercase())
}

fn clean_text(raw: &str, field: &'static str, max: usize) -> Result<String, AppError> {
    let value = raw.trim();
    if value.chars().count() > max
        || value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(AppError::validation(field));
    }
    Ok(value.to_owned())
}

/// Validates the editable fields once, so create and update share the rules.
pub fn validate_contact_fields(fields: &MailContactFields) -> Result<MailContactFields, AppError> {
    let name = clean_text(&fields.name, "name", MAX_CONTACT_NAME_CHARS)?;
    let email = normalize_contact_email(&fields.email)?;
    let display_name = if name.is_empty() {
        email
            .split_once('@')
            .map_or(email.as_str(), |(local, _)| local)
            .to_owned()
    } else {
        name
    };
    let mut group_names = Vec::new();
    let mut seen = HashSet::new();
    for raw in fields
        .group_names
        .iter()
        .chain(std::iter::once(&fields.group_name))
    {
        let cleaned = clean_text(raw, "groupNames", MAX_CONTACT_TEXT_CHARS)?;
        if cleaned.is_empty() || !seen.insert(cleaned.clone()) {
            continue;
        }
        group_names.push(cleaned);
    }
    let group_name = group_names.first().cloned().unwrap_or_default();
    Ok(MailContactFields {
        name: display_name,
        email,
        phone: clean_text(&fields.phone, "phone", MAX_CONTACT_TEXT_CHARS)?,
        address: clean_text(&fields.address, "address", MAX_CONTACT_TEXT_CHARS)?,
        group_name,
        group_names,
        company: clean_text(&fields.company, "company", MAX_CONTACT_TEXT_CHARS)?,
        department: clean_text(&fields.department, "department", MAX_CONTACT_TEXT_CHARS)?,
        position: clean_text(&fields.position, "position", MAX_CONTACT_TEXT_CHARS)?,
        role: clean_text(&fields.role, "role", MAX_CONTACT_TEXT_CHARS)?,
        notes: clean_text(&fields.notes, "notes", MAX_CONTACT_NOTES_CHARS)?,
    })
}

/// Validates an account id before it is used as a foreign key.
pub fn validate_account_id(raw: &str) -> Result<String, AppError> {
    let value = raw.trim();
    if value.is_empty() || value.chars().count() > 256 {
        return Err(AppError::validation("accountId"));
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> MailContactFields {
        MailContactFields {
            name: String::new(),
            email: " Alice@Example.COM ".into(),
            phone: String::new(),
            address: String::new(),
            group_name: String::new(),
            group_names: Vec::new(),
            company: String::new(),
            department: String::new(),
            position: String::new(),
            role: String::new(),
            notes: String::new(),
        }
    }

    #[test]
    fn contact_email_is_trimmed_and_lowercased() {
        assert_eq!(
            normalize_contact_email("  Alice@Example.COM ").unwrap(),
            "alice@example.com"
        );
        for invalid in [
            "alice",
            "alice@bad",
            "a b@example.com",
            "@example.com",
            "a@.com",
        ] {
            assert!(normalize_contact_email(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn blank_name_falls_back_to_the_email_local_part() {
        let validated = validate_contact_fields(&fields()).unwrap();
        assert_eq!(validated.name, "alice");
        assert_eq!(validated.email, "alice@example.com");
    }
}
