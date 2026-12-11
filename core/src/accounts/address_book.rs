//! Account-service commands for the local address book.
use super::AccountService;
use crate::{
    AppError,
    mail::address_book::{validate_account_id, validate_contact_fields},
    mail::{
        CreateMailContactRequest, MailContact, UpdateMailContactRequest, UpsertMailContactRequest,
    },
};

impl AccountService {
    pub fn list_mail_contacts(&self, account_id: &str) -> Result<Vec<MailContact>, AppError> {
        let account_id = validate_account_id(account_id)?;
        self.storage.list_mail_contacts(&account_id)
    }

    pub fn create_mail_contact(
        &mut self,
        request: &CreateMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let account_id = validate_account_id(&request.account_id)?;
        let fields = validate_contact_fields(&request.fields)?;
        self.storage.insert_mail_contact(&account_id, &fields)
    }

    pub fn update_mail_contact(
        &mut self,
        request: &UpdateMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let fields = validate_contact_fields(&request.fields)?;
        self.storage.update_mail_contact(&request.id, &fields)
    }

    pub fn delete_mail_contact(&mut self, id: &str) -> Result<(), AppError> {
        self.storage.delete_mail_contact(id)
    }

    /// Used by "add to address book" on a mail address card.
    pub fn upsert_mail_contact(
        &mut self,
        request: &UpsertMailContactRequest,
    ) -> Result<MailContact, AppError> {
        self.storage.upsert_mail_contact(request)
    }
}
