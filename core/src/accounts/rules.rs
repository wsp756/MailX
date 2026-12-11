//! Account-scoped rule catalog and action execution. Keeping execution here
//! lets the sync workers apply rules while holding the service lock. Actions
//! reuse the same storage writes as the user-facing commands; callers emit
//! the appropriate state-change event afterwards.
use std::collections::HashSet;

use crate::error::AppError;
use crate::mail::{
    ApplyRulesOutcome, CreateMailRuleRequest, MailRule, ReorderMailRulesRequest, RuleActionKind,
    RuleCandidate, RuleDirection, RuleMessageFields, SetEmailTagsRequest, UpdateMailRuleRequest,
};

use super::AccountService;

/// A queued outgoing copy has no remote mailbox identity, so only local tag
/// writes can be applied to it. Star and move actions are skipped for that
/// target instead of being recorded as successful changes.
fn action_supported_for_target(email_id: &str, kind: RuleActionKind) -> bool {
    if email_id.starts_with(crate::mail::LOCAL_SENT_PREFIX) {
        matches!(kind, RuleActionKind::Tag)
    } else {
        true
    }
}

impl AccountService {
    pub(crate) fn list_mail_rules(&self, account_id: &str) -> Result<Vec<MailRule>, AppError> {
        self.storage.list_mail_rules(account_id)
    }

    pub(crate) fn create_mail_rule(
        &mut self,
        request: &CreateMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        self.storage.create_mail_rule(request)
    }

    pub(crate) fn update_mail_rule(
        &mut self,
        request: &UpdateMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        self.storage.update_mail_rule(request)
    }

    pub(crate) fn delete_mail_rule(&mut self, id: &str) -> Result<(), AppError> {
        self.storage.delete_mail_rule(id)
    }

    pub(crate) fn set_mail_rule_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<(), AppError> {
        self.storage.set_mail_rule_enabled(id, enabled)
    }

    pub(crate) fn reorder_mail_rules(
        &mut self,
        request: &ReorderMailRulesRequest,
    ) -> Result<Vec<MailRule>, AppError> {
        self.storage.reorder_mail_rules(request)
    }

    pub(crate) fn enabled_mail_rules(
        &self,
        account_id: &str,
        direction: RuleDirection,
    ) -> Result<Vec<MailRule>, AppError> {
        self.storage.enabled_mail_rules(account_id, direction)
    }

    pub(crate) fn rule_candidates(&self, account_id: &str) -> Result<Vec<RuleCandidate>, AppError> {
        self.storage.rule_candidates(account_id)
    }

    /// Runs enabled rules of one flow against cached messages. Each matching
    /// rule executes all of its actions. A failing action is counted and
    /// skipped so one bad target cannot stop the rest of the batch.
    pub(crate) fn apply_rules(
        &mut self,
        account_id: &str,
        direction: RuleDirection,
        targets: &[(String, RuleMessageFields<'_>)],
    ) -> Result<ApplyRulesOutcome, AppError> {
        let mut outcome = ApplyRulesOutcome {
            scanned: 0,
            matched: 0,
            applied: 0,
            invalid_rules: 0,
        };
        if targets.is_empty() {
            return Ok(outcome);
        }
        outcome.scanned = targets.len() as u32;

        let rules = self.enabled_mail_rules(account_id, direction)?;
        if rules.is_empty() {
            return Ok(outcome);
        }

        // Cache target validity once per rule instead of once per message.
        let mut usable: Vec<(&MailRule, bool)> = Vec::with_capacity(rules.len());
        for rule in &rules {
            let valid = self.storage.rule_targets_valid(rule).unwrap_or(false);
            if !valid {
                outcome.invalid_rules += 1;
            }
            usable.push((rule, valid));
        }

        let mut tag_requests: Vec<(String, String)> = Vec::new();
        let mut star_ids: Vec<String> = Vec::new();
        let mut move_requests: Vec<(String, String)> = Vec::new();

        for (email_id, fields) in targets {
            for (rule, valid) in &usable {
                if !*valid || !self.storage.rule_matches_fields(rule, fields) {
                    continue;
                }
                outcome.matched += 1;
                for action in &rule.actions {
                    if !action_supported_for_target(email_id, action.kind) {
                        outcome.invalid_rules += 1;
                        continue;
                    }
                    match action.kind {
                        RuleActionKind::Tag => {
                            tag_requests.push((email_id.clone(), action.target.clone()));
                        }
                        RuleActionKind::Star => {
                            if !star_ids.contains(email_id) {
                                star_ids.push(email_id.clone());
                            }
                        }
                        RuleActionKind::Move => {
                            move_requests.push((email_id.clone(), action.target.clone()));
                        }
                    }
                }
            }
        }

        // Deduplicate identical (email, target) pairs before writing.
        let mut tag_seen = HashSet::new();
        for (email_id, tag_id) in tag_requests {
            if !tag_seen.insert((email_id.clone(), tag_id.clone())) {
                continue;
            }
            let request = SetEmailTagsRequest {
                email_ids: vec![email_id],
                add_tag_ids: vec![tag_id],
                remove_tag_ids: Vec::new(),
            };
            match self.set_email_tags(&request, true) {
                Ok(change) if change.outcome.changed_count > 0 => outcome.applied += 1,
                Ok(_) => {}
                Err(_) => outcome.invalid_rules += 1,
            }
        }

        if !star_ids.is_empty() {
            match self.set_messages_flags(&star_ids, None, Some(true)) {
                Ok(_) => outcome.applied += 1,
                Err(_) => outcome.invalid_rules += 1,
            }
        }

        let mut move_seen = HashSet::new();
        for (email_id, folder_id) in move_requests {
            if !move_seen.insert((email_id.clone(), folder_id.clone())) {
                continue;
            }
            let ids = [email_id];
            match self.storage.schedule_move(
                &ids,
                &folder_id,
                crate::storage::moves::MoveMode::Partial,
                chrono::Utc::now(),
                chrono::Duration::seconds(10),
            ) {
                Ok(_) => outcome.applied += 1,
                Err(_) => outcome.invalid_rules += 1,
            }
        }

        Ok(outcome)
    }

    /// Applies incoming rules to newly arrived messages. Blocked senders are
    /// skipped before evaluation so rules cannot act on mail that the arrival
    /// event will hide. Only fields known at arrival are used; the body is
    /// empty until it is cached on demand.
    pub(crate) fn apply_rules_to_arrivals(
        &mut self,
        account_id: &str,
        arrivals: &[crate::events::NewMailMessage],
    ) -> Result<ApplyRulesOutcome, AppError> {
        let addresses: Vec<String> = arrivals
            .iter()
            .map(|message| message.from.address.clone())
            .collect();
        let Ok(sender_rules) = self.sender_rules_for_addresses(&addresses) else {
            return Ok(ApplyRulesOutcome::default());
        };
        let targets: Vec<(String, RuleMessageFields<'_>)> = arrivals
            .iter()
            .filter(|message| {
                let key = message.from.address.trim().to_ascii_lowercase();
                !sender_rules
                    .get(&key)
                    .copied()
                    .unwrap_or_default()
                    .is_blocked
            })
            .map(|message| {
                (
                    message.email_id.clone(),
                    RuleMessageFields {
                        subject: &message.subject,
                        from_address: &message.from.address,
                        body: "",
                    },
                )
            })
            .collect();
        self.apply_rules(account_id, RuleDirection::Incoming, &targets)
    }

    /// Applies outgoing rules to a queued local Sent copy. Star and move are
    /// not meaningful for a `local-sent:` id, so only tag actions are used.
    pub(crate) fn apply_outgoing_rules(
        &mut self,
        account_id: &str,
        email_id: &str,
        subject: &str,
        from_address: &str,
        body: &str,
    ) -> Result<ApplyRulesOutcome, AppError> {
        let fields = RuleMessageFields {
            subject,
            from_address,
            body,
        };
        let targets = [(email_id.to_owned(), fields)];
        self.apply_rules(account_id, RuleDirection::Outgoing, &targets)
    }

    /// Applies rules to every locally cached message of an account.
    pub(crate) fn apply_rules_to_history(
        &mut self,
        account_id: &str,
        direction: RuleDirection,
    ) -> Result<ApplyRulesOutcome, AppError> {
        let candidates = self.rule_candidates(account_id)?;
        let targets: Vec<(String, RuleMessageFields<'_>)> = candidates
            .iter()
            .map(|c| {
                (
                    c.email_id.clone(),
                    RuleMessageFields {
                        subject: &c.subject,
                        from_address: &c.from_address,
                        body: &c.body,
                    },
                )
            })
            .collect();
        self.apply_rules(account_id, direction, &targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_sent_copies_only_support_tag_actions() {
        let local = format!("{}outbox-1", crate::mail::LOCAL_SENT_PREFIX);
        assert!(action_supported_for_target(&local, RuleActionKind::Tag));
        assert!(!action_supported_for_target(&local, RuleActionKind::Star));
        assert!(!action_supported_for_target(&local, RuleActionKind::Move));
    }

    #[test]
    fn ordinary_messages_support_every_action() {
        assert!(action_supported_for_target(
            "message-1",
            RuleActionKind::Tag
        ));
        assert!(action_supported_for_target(
            "message-1",
            RuleActionKind::Star
        ));
        assert!(action_supported_for_target(
            "message-1",
            RuleActionKind::Move
        ));
    }
}
