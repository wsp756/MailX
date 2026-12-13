//! Public address-book commands shared by desktop, server and mobile hosts.
use super::MailxCore;
use crate::{
    AppError,
    e2ee_sync::model::record_kinds,
    mail::{
        CreateMailContactRequest, MailContact, UpdateMailContactRequest, UpsertMailContactRequest,
    },
};

impl MailxCore {
    pub fn list_mail_contacts(&self, account_id: &str) -> Result<Vec<MailContact>, AppError> {
        self.accounts()?.list_mail_contacts(account_id)
    }

    pub fn create_mail_contact(
        &self,
        request: &CreateMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let contact = self.accounts()?.create_mail_contact(request)?;
        self.notify_e2ee_dirty(record_kinds::CONTACT, &contact.id, false);
        Ok(contact)
    }

    pub fn update_mail_contact(
        &self,
        request: &UpdateMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let contact = self.accounts()?.update_mail_contact(request)?;
        self.notify_e2ee_dirty(record_kinds::CONTACT, &contact.id, false);
        Ok(contact)
    }

    pub fn delete_mail_contact(&self, id: &str) -> Result<(), AppError> {
        self.accounts()?.delete_mail_contact(id)?;
        self.notify_e2ee_dirty(record_kinds::CONTACT, id, true);
        Ok(())
    }

    pub fn upsert_mail_contact(
        &self,
        request: &UpsertMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let contact = self.accounts()?.upsert_mail_contact(request)?;
        self.notify_e2ee_dirty(record_kinds::CONTACT, &contact.id, false);
        Ok(contact)
    }
}
