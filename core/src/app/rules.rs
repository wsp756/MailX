//! Public rule commands shared across hosts. The actual catalog and action
//! execution live in the account service so sync workers can apply rules too.
use super::MailxCore;
use crate::error::AppError;
use crate::mail::{
    ApplyRulesOutcome, CreateMailRuleRequest, MailRule, ReorderMailRulesRequest, RuleDirection,
    UpdateMailRuleRequest,
};

impl MailxCore {
    pub fn list_mail_rules(&self, account_id: &str) -> Result<Vec<MailRule>, AppError> {
        self.accounts()?.list_mail_rules(account_id)
    }

    pub fn create_mail_rule(&self, request: &CreateMailRuleRequest) -> Result<MailRule, AppError> {
        let mut service = self.accounts()?;
        service.create_mail_rule(request)
    }

    pub fn update_mail_rule(&self, request: &UpdateMailRuleRequest) -> Result<MailRule, AppError> {
        let mut service = self.accounts()?;
        service.update_mail_rule(request)
    }

    pub fn delete_mail_rule(&self, id: &str) -> Result<(), AppError> {
        let mut service = self.accounts()?;
        service.delete_mail_rule(id)
    }

    pub fn set_mail_rule_enabled(&self, id: &str, enabled: bool) -> Result<(), AppError> {
        let mut service = self.accounts()?;
        service.set_mail_rule_enabled(id, enabled)
    }

    pub fn reorder_mail_rules(
        &self,
        request: &ReorderMailRulesRequest,
    ) -> Result<Vec<MailRule>, AppError> {
        let mut service = self.accounts()?;
        service.reorder_mail_rules(request)
    }

    /// Explicit "apply to history" action from the settings UI.
    pub fn apply_rules_to_history(
        &self,
        account_id: &str,
        direction: RuleDirection,
    ) -> Result<ApplyRulesOutcome, AppError> {
        let mut service = self.accounts()?;
        let outcome = service.apply_rules_to_history(account_id, direction)?;
        // Tell connected hosts that mail state changed so lists refetch tags,
        // stars and folder placement after a batch application.
        self.emit_mail_state(
            crate::storage::archives::ArchiveEffects {
                account_ids: vec![account_id.to_owned()],
                email_ids: Vec::new(),
                changed_count: outcome.applied,
            },
            crate::events::MailChangeSource::User,
            crate::events::MailStateChangeKind::Tags,
            None,
        );
        Ok(outcome)
    }
}
