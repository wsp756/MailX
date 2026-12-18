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

    /// Re-runs incoming rules for one message after its body becomes cached.
    /// Arrival-time evaluation only has subject and sender, so rules with body
    /// conditions cannot match yet. All rule actions are idempotent (tags use
    /// INSERT OR IGNORE, star is set true, moves are guarded by message_moves),
    /// so a second pass is safe and also catches pure-subject rules missed for
    /// any reason. Returns the number of applied actions for UI refresh.
    pub(crate) fn reapply_incoming_rules_for_message(
        &mut self,
        email_id: &str,
    ) -> Result<u32, AppError> {
        let Some((account_id, candidate)) = self.storage.rule_candidate_for_message(email_id)?
        else {
            return Ok(0);
        };
        let fields = RuleMessageFields {
            subject: &candidate.subject,
            from_address: &candidate.from_address,
            body: &candidate.body,
        };
        let targets = [(candidate.email_id, fields)];
        let outcome = self.apply_rules(&account_id, RuleDirection::Incoming, &targets)?;
        Ok(outcome.applied)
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
    use std::sync::Arc;

    use serde_json::json;
    use tempfile::TempDir;
    use uuid::Uuid;

    use crate::accounts::AccountService;
    use crate::accounts::types::{
        AccountConfigInput, AuthenticationInput, ConnectionConfig, CreateAccountRequest,
        MailConnection, PasswordAuthenticationInput, RouteInput, SecretUpdate, TlsMode,
    };
    use crate::secrets::SecretValue;
    use crate::secrets::test_support::MemorySecrets;

    use super::*;

    fn mailbox_request(email: &str) -> CreateAccountRequest {
        let endpoint = |host: &str, port| ConnectionConfig {
            host: host.into(),
            port,
            tls: TlsMode::Implicit,
            username: email.into(),
            trusted_certificate: None,
        };
        CreateAccountRequest {
            request_id: Uuid::new_v4().to_string(),
            config: AccountConfigInput {
                display_name: "Rules mailbox".into(),
                color: None,
                sender_name: None,
                use_provider_icon: true,
                sync_window: None,
                email_address: email.into(),
                provider_id: None,
                connection: MailConnection::ImapSmtp {
                    imap: endpoint("imap.example.test", 993),
                    smtp: endpoint("smtp.example.test", 465),
                },
                authentication: AuthenticationInput::Password {
                    credentials: PasswordAuthenticationInput::Shared {
                        password: SecretUpdate::Replace {
                            value: SecretValue::new("fixture-password".into()),
                        },
                    },
                },
                route: RouteInput::Direct,
            },
        }
    }

    #[test]
    fn reapplying_incoming_rules_uses_the_cached_body_to_match() {
        let dir = TempDir::new().unwrap();
        let secrets = Arc::new(MemorySecrets::default());
        let mut service = AccountService::open(dir.path(), secrets).unwrap();
        let account = service
            .create(mailbox_request("rules@example.test"))
            .unwrap();

        let tag_id = Uuid::new_v4().to_string();
        let now = "2026-11-01T00:00:00.000Z";
        service
            .storage_mut()
            .db
            .execute(
                "INSERT INTO mail_tags (id, name, color, sort_order, created_at, updated_at)
                 VALUES (?1, '重点', '#ff0000', 0, ?2, ?2)",
                rusqlite::params![tag_id, now],
            )
            .unwrap();

        let request: crate::mail::rules::CreateMailRuleRequest = serde_json::from_value(json!({
            "accountId": account.id,
            "name": "正文命中",
            "direction": "incoming",
            "matchMode": "any",
            "conditions": [{"field":"body","operator":"contains","value":"吴生朴"}],
            "actions": [{"kind":"tag","target": tag_id}]
        }))
        .unwrap();
        service.create_mail_rule(&request).unwrap();

        // A visible cached message whose body was downloaded after arrival.
        let email_id = Uuid::new_v4().to_string();
        let folder_id = Uuid::new_v4().to_string();
        service
            .storage_mut()
            .db
            .execute(
                "INSERT INTO folders (id, account_id, mailbox_source_id, remote_name, name, role,
                     selectable, attributes, unread_count, total_count, synced_at, origin)
                 VALUES (?1, ?2, ?3, 'INBOX', 'Inbox', 'inbox', 1, '[]', 0, 0, ?4, 'remote')",
                rusqlite::params![folder_id, account.id, account.mailbox_source_id, now],
            )
            .unwrap();
        service
            .storage_mut()
            .db
            .execute(
                "INSERT INTO messages (id, account_id, mailbox_source_id, folder_id, uid_validity, uid,
                     subject, from_address, to_addresses, cc_addresses, reply_to_addresses, received_at,
                     is_read, is_flagged, flags, has_attachment, remote_state, updated_at,
                     sync_link_state, body_retention, body_state)
                 VALUES (?1, ?2, ?3, ?4, 1, 1, '项目需求', 'sender@example.test', '[]', '[]', '[]', ?5,
                     1, 0, '[]', 0, 'present', ?5, 'local_only', 'authoritative', 'ready')",
                rusqlite::params![email_id, account.id, account.mailbox_source_id, folder_id, now],
            )
            .unwrap();
        service
            .storage_mut()
            .db
            .execute(
                "INSERT INTO message_bodies (message_id, raw_sha256, raw_size, plain_text, sanitized_html,
                     sanitizer_version, links, remote_images_blocked, truncated, fetched_at)
                 VALUES (?1, ?2, 1, ?3, '', 1, '[]', 0, 0, ?4)",
                rusqlite::params![email_id, "0".repeat(64), "正文里有吴生朴", now],
            )
            .unwrap();

        // Before the body pass, the rule cannot fire.
        assert_eq!(
            service
                .reapply_incoming_rules_for_message(&email_id)
                .unwrap(),
            1
        );

        let tagged: bool = service
            .storage()
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM message_tags WHERE tag_id = ?1)",
                [&tag_id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            tagged,
            "body-condition rule must tag the message after body is cached"
        );

        // Re-running is idempotent: no new tag row and no reported change.
        assert_eq!(
            service
                .reapply_incoming_rules_for_message(&email_id)
                .unwrap(),
            0
        );
        let count: u32 = service
            .storage()
            .db
            .query_row(
                "SELECT COUNT(*) FROM message_tags WHERE tag_id = ?1",
                [&tag_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            count, 1,
            "tagging must be idempotent across repeated passes"
        );
    }

    #[test]
    fn reapplying_incoming_rules_ignores_unknown_messages() {
        let dir = TempDir::new().unwrap();
        let secrets = Arc::new(MemorySecrets::default());
        let mut service = AccountService::open(dir.path(), secrets).unwrap();
        assert_eq!(
            service
                .reapply_incoming_rules_for_message(&Uuid::new_v4().to_string())
                .unwrap(),
            0
        );
    }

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
