//! Public address-book commands shared by desktop, server and mobile hosts.
use super::MailxCore;
use crate::{
    AppError,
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
        let mut service = self.accounts()?;
        service.create_mail_contact(request)
    }

    pub fn update_mail_contact(
        &self,
        request: &UpdateMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let mut service = self.accounts()?;
        service.update_mail_contact(request)
    }

    pub fn delete_mail_contact(&self, id: &str) -> Result<(), AppError> {
        let mut service = self.accounts()?;
        service.delete_mail_contact(id)
    }

    pub fn upsert_mail_contact(
        &self,
        request: &UpsertMailContactRequest,
    ) -> Result<MailContact, AppError> {
        let mut service = self.accounts()?;
        service.upsert_mail_contact(request)
    }
}
