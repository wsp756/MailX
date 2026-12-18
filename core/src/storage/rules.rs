//! Persistence for per-account automatic mail rules. Rules, their conditions
//! and their actions live only in the local database. Execution is driven by
//! the app layer so tag/move/flag writes keep their undo and event semantics.
use std::collections::HashSet;

use chrono::{SecondsFormat, Utc};
use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::Storage;
use crate::error::{AppError, ErrorCode};
use crate::mail::{
    CreateMailRuleRequest, MAX_RULE_PARTS, MAX_RULES_PER_ACCOUNT, MailRule,
    ReorderMailRulesRequest, RuleAction, RuleActionKind, RuleCondition, RuleConditionField,
    RuleConditionInput, RuleConditionOperator, RuleDirection, RuleMatchMode, RuleMessageFields,
    UpdateMailRuleRequest,
};

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn canonical_uuid(raw: &str, field: &'static str) -> Result<String, AppError> {
    let parsed = Uuid::parse_str(raw).map_err(|_| AppError::validation(field))?;
    if parsed.hyphenated().to_string() != raw {
        return Err(AppError::validation(field));
    }
    Ok(raw.to_owned())
}

fn validate_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 || trimmed.chars().any(char::is_control) {
        return Err(AppError::validation("name"));
    }
    Ok(trimmed.to_owned())
}

fn validate_value(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 512
        || trimmed.chars().any(|c| c == '\n' || c == '\r')
    {
        return Err(AppError::validation("value"));
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn load_rules(
    storage: &Storage,
    account_id: Option<&str>,
) -> Result<Vec<MailRule>, AppError> {
    let mut stmt = storage.db.prepare_cached(
        "SELECT id, account_id, name, enabled, direction, match_mode, sort_order, created_at, updated_at
         FROM mail_rules
         WHERE (?1 IS NULL OR account_id = ?1)
         ORDER BY sort_order ASC, created_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map(params![account_id], |row| {
            Ok(MailRule {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                enabled: row.get::<_, i64>(3)? != 0,
                direction: RuleDirection::from_db_str(&row.get::<_, String>(4)?)
                    .unwrap_or(RuleDirection::Incoming),
                match_mode: RuleMatchMode::from_db_str(&row.get::<_, String>(5)?)
                    .unwrap_or(RuleMatchMode::Any),
                sort_order: row.get(6)?,
                conditions: Vec::new(),
                actions: Vec::new(),
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut rules = rows;
    let mut cond_stmt = storage.db.prepare_cached(
        "SELECT id, field, operator, value, sort_order FROM mail_rule_conditions
         WHERE rule_id = ?1 ORDER BY sort_order ASC, id ASC",
    )?;
    let mut action_stmt = storage.db.prepare_cached(
        "SELECT id, kind, target, sort_order FROM mail_rule_actions
         WHERE rule_id = ?1 ORDER BY sort_order ASC, id ASC",
    )?;
    for rule in &mut rules {
        rule.conditions = cond_stmt
            .query_map(params![rule.id], |row| {
                Ok(RuleCondition {
                    id: row.get(0)?,
                    field: RuleConditionField::from_db_str(&row.get::<_, String>(1)?)
                        .unwrap_or(RuleConditionField::Subject),
                    operator: RuleConditionOperator::from_db_str(&row.get::<_, String>(2)?)
                        .unwrap_or(RuleConditionOperator::Contains),
                    value: row.get(3)?,
                    sort_order: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rule.actions = action_stmt
            .query_map(params![rule.id], |row| {
                Ok(RuleAction {
                    id: row.get(0)?,
                    kind: RuleActionKind::from_db_str(&row.get::<_, String>(1)?)
                        .unwrap_or(RuleActionKind::Tag),
                    target: row.get(2)?,
                    sort_order: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    Ok(rules)
}

fn account_exists(storage: &Storage, account_id: &str) -> Result<bool, AppError> {
    storage
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1)",
            [account_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)
}

fn validate_conditions(
    conditions: &[RuleConditionInput],
) -> Result<Vec<(String, String, String)>, AppError> {
    // An empty condition list is allowed: a restored legacy backup seeds inert
    // draft rules (one per tag) for the user to finish. `rule_matches` returns
    // false for an empty set, so such a rule can never act on mail by itself.
    if conditions.len() > MAX_RULE_PARTS {
        return Err(AppError::validation("conditions"));
    }
    let mut out = Vec::with_capacity(conditions.len());
    for condition in conditions {
        let value = validate_value(&condition.value)?;
        if matches!(condition.operator, RuleConditionOperator::Regex)
            && regex::RegexBuilder::new(&value).build().is_err()
        {
            return Err(AppError::validation("conditions"));
        }
        out.push((
            condition.field.as_db_str().to_owned(),
            condition.operator.as_db_str().to_owned(),
            value,
        ));
    }
    Ok(out)
}

fn validate_actions(
    actions: &[crate::mail::RuleActionInput],
) -> Result<Vec<(String, String)>, AppError> {
    if actions.is_empty() || actions.len() > MAX_RULE_PARTS {
        return Err(AppError::validation("actions"));
    }
    let mut out = Vec::with_capacity(actions.len());
    let mut seen = HashSet::new();
    for action in actions {
        let target = match action.kind {
            RuleActionKind::Tag => canonical_uuid(action.target.trim(), "target")?,
            RuleActionKind::Move => {
                if action.target.trim().is_empty() || action.target.len() > 512 {
                    return Err(AppError::validation("target"));
                }
                action.target.trim().to_owned()
            }
            RuleActionKind::Star => String::new(),
        };
        let kind = action.kind.as_db_str();
        if seen.insert((kind.to_owned(), target.clone())) {
            out.push((kind.to_owned(), target));
        }
    }
    Ok(out)
}

fn insert_conditions(
    tx: &rusqlite::Transaction<'_>,
    rule_id: &str,
    conditions: &[(String, String, String)],
) -> Result<(), AppError> {
    for (index, (field, operator, value)) in conditions.iter().enumerate() {
        tx.execute(
            "INSERT INTO mail_rule_conditions (id, rule_id, field, operator, value, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                Uuid::new_v4().to_string(),
                rule_id,
                field,
                operator,
                value,
                index as i32,
            ],
        )?;
    }
    Ok(())
}

fn insert_actions(
    tx: &rusqlite::Transaction<'_>,
    rule_id: &str,
    actions: &[(String, String)],
) -> Result<(), AppError> {
    for (index, (kind, target)) in actions.iter().enumerate() {
        tx.execute(
            "INSERT INTO mail_rule_actions (id, rule_id, kind, target, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                Uuid::new_v4().to_string(),
                rule_id,
                kind,
                target,
                index as i32
            ],
        )?;
    }
    Ok(())
}

fn insert_parts(
    tx: &rusqlite::Transaction<'_>,
    rule_id: &str,
    conditions: &[(String, String, String)],
    actions: &[(String, String)],
) -> Result<(), AppError> {
    insert_conditions(tx, rule_id, conditions)?;
    insert_actions(tx, rule_id, actions)?;
    Ok(())
}

impl Storage {
    pub(crate) fn list_mail_rules(&self, account_id: &str) -> Result<Vec<MailRule>, AppError> {
        load_rules(self, Some(account_id))
    }

    pub(crate) fn create_mail_rule(
        &mut self,
        request: &CreateMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        let account_id = request.account_id.trim();
        if account_id.is_empty() || !account_exists(self, account_id)? {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        let name = validate_name(&request.name)?;
        let conditions = validate_conditions(&request.conditions)?;
        let actions = validate_actions(&request.actions)?;

        let tx = self.db.transaction()?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM mail_rules WHERE account_id = ?1",
            [account_id],
            |row| row.get(0),
        )?;
        if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_RULES_PER_ACCOUNT {
            return Err(AppError::validation("rules"));
        }
        let sort_order: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM mail_rules
             WHERE account_id = ?1 AND direction = ?2",
            params![account_id, request.direction.as_db_str()],
            |row| row.get(0),
        )?;
        let id = Uuid::new_v4().to_string();
        let timestamp = now();
        tx.execute(
            "INSERT INTO mail_rules
             (id, account_id, name, enabled, direction, match_mode, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?7)",
            params![
                id,
                account_id,
                name,
                request.direction.as_db_str(),
                request.match_mode.as_db_str(),
                sort_order,
                timestamp,
            ],
        )?;
        insert_parts(&tx, &id, &conditions, &actions)?;
        tx.commit()?;

        let rules = load_rules(self, Some(account_id))?;
        rules
            .into_iter()
            .find(|rule| rule.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::Internal))
    }

    pub(crate) fn update_mail_rule(
        &mut self,
        request: &UpdateMailRuleRequest,
    ) -> Result<MailRule, AppError> {
        let id = canonical_uuid(&request.id, "id")?;
        let name = request.name.as_deref().map(validate_name).transpose()?;
        let conditions = request
            .conditions
            .as_deref()
            .map(validate_conditions)
            .transpose()?;
        let actions = request
            .actions
            .as_deref()
            .map(validate_actions)
            .transpose()?;

        let tx = self.db.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM mail_rules WHERE id = ?1)",
            [&id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        if let Some(name) = name.as_ref() {
            tx.execute(
                "UPDATE mail_rules SET name = ?2, updated_at = ?3 WHERE id = ?1",
                params![&id, name, now()],
            )?;
        }
        if let Some(direction) = request.direction {
            tx.execute(
                "UPDATE mail_rules SET direction = ?2, updated_at = ?3 WHERE id = ?1",
                params![&id, direction.as_db_str(), now()],
            )?;
        }
        if let Some(match_mode) = request.match_mode {
            tx.execute(
                "UPDATE mail_rules SET match_mode = ?2, updated_at = ?3 WHERE id = ?1",
                params![&id, match_mode.as_db_str(), now()],
            )?;
        }
        if let Some(conditions) = conditions.as_ref() {
            tx.execute("DELETE FROM mail_rule_conditions WHERE rule_id = ?1", [&id])?;
            insert_conditions(&tx, &id, conditions)?;
        }
        if let Some(actions) = actions.as_ref() {
            tx.execute("DELETE FROM mail_rule_actions WHERE rule_id = ?1", [&id])?;
            insert_actions(&tx, &id, actions)?;
        }
        tx.commit()?;

        let rules = load_rules(self, None)?;
        rules
            .into_iter()
            .find(|rule| rule.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::Internal))
    }

    pub(crate) fn delete_mail_rule(&mut self, id: &str) -> Result<(), AppError> {
        let id = canonical_uuid(id, "id")?;
        let deleted = self
            .db
            .execute("DELETE FROM mail_rules WHERE id = ?1", [&id])?;
        if deleted == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn set_mail_rule_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<(), AppError> {
        let id = canonical_uuid(id, "id")?;
        let updated = self.db.execute(
            "UPDATE mail_rules SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![&id, if enabled { 1 } else { 0 }, now()],
        )?;
        if updated == 0 {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        Ok(())
    }

    pub(crate) fn reorder_mail_rules(
        &mut self,
        request: &ReorderMailRulesRequest,
    ) -> Result<Vec<MailRule>, AppError> {
        if !account_exists(self, &request.account_id)? {
            return Err(AppError::new(ErrorCode::NotFound));
        }
        let tx = self.db.transaction()?;
        let mut seen = HashSet::new();
        for (index, raw) in request.rule_ids.iter().enumerate() {
            let id = canonical_uuid(raw, "ruleIds")?;
            if !seen.insert(id.clone()) {
                return Err(AppError::validation("ruleIds"));
            }
            let updated = tx.execute(
                "UPDATE mail_rules SET sort_order = ?2, updated_at = ?3
                 WHERE id = ?1 AND account_id = ?4 AND direction = ?5",
                params![
                    &id,
                    index as i32,
                    now(),
                    request.account_id,
                    request.direction.as_db_str(),
                ],
            )?;
            if updated == 0 {
                return Err(AppError::new(ErrorCode::NotFound));
            }
        }
        tx.commit()?;
        self.list_mail_rules(&request.account_id)
    }

    /// Loads enabled rules for one account and flow, in execution order.
    pub(crate) fn enabled_mail_rules(
        &self,
        account_id: &str,
        direction: RuleDirection,
    ) -> Result<Vec<MailRule>, AppError> {
        let rules = load_rules(self, Some(account_id))?;
        Ok(rules
            .into_iter()
            .filter(|rule| rule.enabled && rule.direction == direction)
            .collect())
    }

    /// Locally cached message fields for history application. Only visible,
    /// non-deleted, non-blocked messages of the account are considered.
    pub(crate) fn rule_candidates(
        &self,
        account_id: &str,
    ) -> Result<Vec<crate::mail::RuleCandidate>, AppError> {
        let sql = format!(
            "SELECT m.id, m.subject, m.from_address, COALESCE(b.plain_text, m.preview)
             FROM messages m
             LEFT JOIN message_bodies b ON b.message_id = m.id
             JOIN accounts a ON a.id = m.account_id AND a.mailbox_source_id = m.mailbox_source_id
             JOIN folders f ON f.id = COALESCE(
                 (SELECT v.target_folder_id FROM message_moves v WHERE v.message_id = m.id), m.folder_id)
                 AND f.account_id = m.account_id AND f.mailbox_source_id = m.mailbox_source_id
             WHERE m.account_id = ?1
               AND m.remote_state = 'present'
               AND f.selectable = 1
               AND f.role NOT IN ('junk', 'trash')
               AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
               AND NOT {}",
            super::messages::blocked_sql!()
        );
        let mut stmt = self.db.prepare_cached(&sql)?;
        let rows = stmt
            .query_map(params![account_id], |row| {
                Ok(crate::mail::RuleCandidate {
                    email_id: row.get(0)?,
                    subject: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    from_address: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    body: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Cached fields of one message for a post-arrival rule pass, with its
    /// account id. Used after a body is cached so body conditions can finally
    /// be evaluated. The visibility filter matches `rule_candidates`; an
    /// unknown, moved-away, deleted or blocked message yields `None`.
    pub(crate) fn rule_candidate_for_message(
        &self,
        email_id: &str,
    ) -> Result<Option<(String, crate::mail::RuleCandidate)>, AppError> {
        let sql = format!(
            "SELECT m.account_id, m.id, m.subject, m.from_address,
                    COALESCE(b.plain_text, m.preview)
             FROM messages m
             LEFT JOIN message_bodies b ON b.message_id = m.id
             JOIN accounts a ON a.id = m.account_id AND a.mailbox_source_id = m.mailbox_source_id
             JOIN folders f ON f.id = COALESCE(
                 (SELECT v.target_folder_id FROM message_moves v WHERE v.message_id = m.id), m.folder_id)
                 AND f.account_id = m.account_id AND f.mailbox_source_id = m.mailbox_source_id
             WHERE m.id = ?1
               AND m.remote_state = 'present'
               AND f.selectable = 1
               AND f.role NOT IN ('junk', 'trash')
               AND NOT EXISTS (SELECT 1 FROM message_deletions d WHERE d.message_id = m.id)
               AND NOT {}",
            super::messages::blocked_sql!()
        );
        let mut stmt = self.db.prepare_cached(&sql)?;
        let row = stmt
            .query_row(params![email_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    crate::mail::RuleCandidate {
                        email_id: row.get(1)?,
                        subject: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        from_address: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        body: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    },
                ))
            })
            .optional()?;
        Ok(row)
    }

    /// Whether a rule's actions reference only valid local targets.
    pub(crate) fn rule_targets_valid(&self, rule: &MailRule) -> Result<bool, AppError> {
        for action in &rule.actions {
            match action.kind {
                RuleActionKind::Tag => {
                    let exists: bool = self.db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM mail_tags WHERE id = ?1)",
                        [action.target.as_str()],
                        |row| row.get(0),
                    )?;
                    if !exists {
                        return Ok(false);
                    }
                }
                RuleActionKind::Move => {
                    let exists: bool = self.db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM folders WHERE id = ?1 AND account_id = ?2)",
                        params![action.target, rule.account_id],
                        |row| row.get(0),
                    )?;
                    if !exists {
                        return Ok(false);
                    }
                }
                RuleActionKind::Star => {}
            }
        }
        Ok(true)
    }

    /// Evaluate the given rule against cached fields.
    pub(crate) fn rule_matches_fields(
        &self,
        rule: &MailRule,
        fields: &RuleMessageFields<'_>,
    ) -> bool {
        crate::mail::rules::rule_matches(rule, fields)
    }
}
