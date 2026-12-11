//! Persistence for the local per-account address book (migration 0066).
use chrono::{SecondsFormat, Utc};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Storage;
use crate::{
    AppError,
    mail::address_book::{validate_account_id, validate_contact_fields},
    mail::{MailContact, MailContactFields, UpsertMailContactRequest},
};

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn group_names(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Vec<String>> {
    let raw: String = row.get(index)?;
    serde_json::from_str(&raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}

fn row_to_contact(row: &rusqlite::Row<'_>) -> rusqlite::Result<MailContact> {
    Ok(MailContact {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        email: row.get(3)?,
        phone: row.get(4)?,
        address: row.get(5)?,
        group_name: row.get(6)?,
        group_names: group_names(row, 7)?,
        company: row.get(8)?,
        department: row.get(9)?,
        position: row.get(10)?,
        role: row.get(11)?,
        notes: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

const COLUMNS: &str = "id, account_id, name, email, phone, address, group_name, group_names, company, department, position, role, notes, created_at, updated_at";

impl Storage {
    /// All contacts of one account, ordered by display name then address.
    pub(crate) fn list_mail_contacts(
        &self,
        account_id: &str,
    ) -> Result<Vec<MailContact>, AppError> {
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM address_book WHERE account_id = ?1
             ORDER BY name COLLATE NOCASE ASC, email COLLATE NOCASE ASC, id ASC"
        ))?;
        let rows = statement
            .query_map(params![account_id], row_to_contact)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Finds one contact by its normalized email within an account.
    pub(crate) fn find_mail_contact(
        &self,
        account_id: &str,
        email: &str,
    ) -> Result<Option<MailContact>, AppError> {
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM address_book WHERE account_id = ?1 AND email = ?2"
        ))?;
        Ok(statement
            .query_row(params![account_id, email], row_to_contact)
            .optional()?)
    }

    /// Inserts a new contact. The caller validates all fields first.
    pub(crate) fn insert_mail_contact(
        &mut self,
        account_id: &str,
        fields: &MailContactFields,
    ) -> Result<MailContact, AppError> {
        let id = Uuid::new_v4().hyphenated().to_string();
        let timestamp = now();
        let group_names = serde_json::to_string(&fields.group_names)
            .map_err(|_| AppError::validation("groupNames"))?;
        self.db.execute(
            "INSERT INTO address_book(id, account_id, name, email, phone, address, group_name, group_names,
                                      company, department, position, role, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                id,
                account_id,
                fields.name,
                fields.email,
                fields.phone,
                fields.address,
                fields.group_name,
                group_names,
                fields.company,
                fields.department,
                fields.position,
                fields.role,
                fields.notes,
                timestamp,
                timestamp,
            ],
        )?;
        Ok(MailContact {
            id,
            account_id: account_id.to_owned(),
            name: fields.name.clone(),
            email: fields.email.clone(),
            phone: fields.phone.clone(),
            address: fields.address.clone(),
            group_name: fields.group_name.clone(),
            group_names: fields.group_names.clone(),
            company: fields.company.clone(),
            department: fields.department.clone(),
            position: fields.position.clone(),
            role: fields.role.clone(),
            notes: fields.notes.clone(),
            created_at: timestamp.clone(),
            updated_at: timestamp,
        })
    }

    /// Replaces every editable field of an existing contact.
    pub(crate) fn update_mail_contact(
        &mut self,
        id: &str,
        fields: &MailContactFields,
    ) -> Result<MailContact, AppError> {
        let timestamp = now();
        let group_names = serde_json::to_string(&fields.group_names)
            .map_err(|_| AppError::validation("groupNames"))?;
        self.db.execute(
            "UPDATE address_book SET name = ?2, email = ?3, phone = ?4, address = ?5,
                                     group_name = ?6, group_names = ?7, company = ?8, department = ?9,
                                     position = ?10, role = ?11, notes = ?12, updated_at = ?13
             WHERE id = ?1",
            params![
                id,
                fields.name,
                fields.email,
                fields.phone,
                fields.address,
                fields.group_name,
                group_names,
                fields.company,
                fields.department,
                fields.position,
                fields.role,
                fields.notes,
                timestamp,
            ],
        )?;
        let mut statement = self
            .db
            .prepare_cached(&format!("SELECT {COLUMNS} FROM address_book WHERE id = ?1"))?;
        Ok(statement.query_row(params![id], row_to_contact)?)
    }

    pub(crate) fn delete_mail_contact(&mut self, id: &str) -> Result<(), AppError> {
        self.db
            .execute("DELETE FROM address_book WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Saves a contact from a mail address card without creating duplicates.
    pub(crate) fn upsert_mail_contact(
        &mut self,
        request: &UpsertMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let account_id = validate_account_id(&request.account_id)?;
        let fields = validate_contact_fields(&request.fields)?;
        if let Some(existing) = self.find_mail_contact(&account_id, &fields.email)? {
            return self.update_mail_contact(&existing.id, &fields);
        }
        self.insert_mail_contact(&account_id, &fields)
    }
}
