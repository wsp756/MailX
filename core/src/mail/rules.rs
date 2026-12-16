//! Per-account automatic mail rules. A rule matches incoming or outgoing mail
//! by a set of conditions and performs one or more local actions. Rules never
//! modify the mail server directly; actions reuse the existing local tag, move
//! and flag machinery so they stay undoable and respect the reading-first
//! contract.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Maximum number of rules one account may keep.
pub const MAX_RULES_PER_ACCOUNT: usize = 30;
/// Maximum conditions or actions attached to one rule.
pub const MAX_RULE_PARTS: usize = 20;

/// Which mail flow a rule applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleDirection {
    Incoming,
    Outgoing,
}

impl RuleDirection {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Incoming => "incoming",
            Self::Outgoing => "outgoing",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "incoming" => Some(Self::Incoming),
            "outgoing" => Some(Self::Outgoing),
            _ => None,
        }
    }
}

/// How the conditions of a rule are combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleMatchMode {
    Any,
    All,
}

impl RuleMatchMode {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::All => "all",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "any" => Some(Self::Any),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// The message field a condition inspects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleConditionField {
    Subject,
    From,
    Body,
}

impl RuleConditionField {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Subject => "subject",
            Self::From => "from",
            Self::Body => "body",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "subject" => Some(Self::Subject),
            "from" => Some(Self::From),
            "body" => Some(Self::Body),
            _ => None,
        }
    }
}

/// Comparison used by a condition. Values are compared case-insensitively
/// except for `regex`, whose pattern is compiled with case-insensitivity on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleConditionOperator {
    Contains,
    Equals,
    NotEquals,
    Regex,
}

impl RuleConditionOperator {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Equals => "equals",
            Self::NotEquals => "notEquals",
            Self::Regex => "regex",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "contains" => Some(Self::Contains),
            "equals" => Some(Self::Equals),
            "notEquals" => Some(Self::NotEquals),
            "regex" => Some(Self::Regex),
            _ => None,
        }
    }
}

/// Local action a matching rule performs. `target` holds a tag id for `tag`,
/// a folder id for `move`, and is empty for `star` (which always stars).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleActionKind {
    Tag,
    Move,
    Star,
}

impl RuleActionKind {
    pub const fn as_db_str(self) -> &'static str {
        match self {
            Self::Tag => "tag",
            Self::Move => "move",
            Self::Star => "star",
        }
    }

    pub fn from_db_str(value: &str) -> Option<Self> {
        match value {
            "tag" => Some(Self::Tag),
            "move" => Some(Self::Move),
            "star" => Some(Self::Star),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleCondition {
    pub id: String,
    pub field: RuleConditionField,
    pub operator: RuleConditionOperator,
    pub value: String,
    #[ts(type = "number")]
    pub sort_order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleAction {
    pub id: String,
    pub kind: RuleActionKind,
    /// Tag id for `tag`, folder id for `move`, empty for `star`.
    pub target: String,
    #[ts(type = "number")]
    pub sort_order: i32,
}

/// A rule together with its full condition and action list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub enabled: bool,
    pub direction: RuleDirection,
    pub match_mode: RuleMatchMode,
    #[ts(type = "number")]
    pub sort_order: i32,
    pub conditions: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
    pub created_at: String,
    pub updated_at: String,
}

/// Condition input for create/update; ids are assigned by the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleConditionInput {
    pub field: RuleConditionField,
    pub operator: RuleConditionOperator,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleActionInput {
    pub kind: RuleActionKind,
    /// Required for `tag` and `move`, ignored for `star`.
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateMailRuleRequest {
    pub account_id: String,
    pub name: String,
    pub direction: RuleDirection,
    pub match_mode: RuleMatchMode,
    pub conditions: Vec<RuleConditionInput>,
    pub actions: Vec<RuleActionInput>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateMailRuleRequest {
    pub id: String,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub direction: Option<RuleDirection>,
    #[serde(default)]
    #[ts(optional)]
    pub match_mode: Option<RuleMatchMode>,
    #[serde(default)]
    #[ts(optional)]
    pub conditions: Option<Vec<RuleConditionInput>>,
    #[serde(default)]
    #[ts(optional)]
    pub actions: Option<Vec<RuleActionInput>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReorderMailRulesRequest {
    pub account_id: String,
    pub direction: RuleDirection,
    pub rule_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetMailRuleEnabledRequest {
    pub id: String,
    pub enabled: bool,
}

/// Which cached messages a history application processes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyRulesToHistoryRequest {
    pub account_id: String,
    pub direction: RuleDirection,
}

/// Result of applying rules to cached history or to a single delivery.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRulesOutcome {
    /// Messages the rules were evaluated against.
    #[ts(type = "number")]
    pub scanned: u32,
    /// Messages at least one rule acted on.
    #[ts(type = "number")]
    pub matched: u32,
    /// Individual action executions that changed state.
    #[ts(type = "number")]
    pub applied: u32,
    /// Rules skipped because their pattern was invalid; safe to keep using others.
    #[ts(type = "number")]
    pub invalid_rules: u32,
}

/// The text fields a rule condition can inspect on one message. The body is
/// the locally cached plain text (empty until a body is available), so a body
/// condition simply does not match while the body is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleMessageFields<'a> {
    pub subject: &'a str,
    pub from_address: &'a str,
    pub body: &'a str,
}

impl RuleCondition {
    /// Evaluates one condition against a message. An invalid regular expression
    /// never matches and is reported by the caller through `regex_is_valid`.
    pub fn matches(&self, fields: &RuleMessageFields<'_>) -> bool {
        let haystack = match self.field {
            RuleConditionField::Subject => fields.subject,
            RuleConditionField::From => fields.from_address,
            RuleConditionField::Body => fields.body,
        };
        match self.operator {
            RuleConditionOperator::Contains => {
                haystack.to_lowercase().contains(&self.value.to_lowercase())
            }
            RuleConditionOperator::Equals => {
                haystack.trim().eq_ignore_ascii_case(self.value.trim())
            }
            RuleConditionOperator::NotEquals => {
                !haystack.trim().eq_ignore_ascii_case(self.value.trim())
            }
            RuleConditionOperator::Regex => regex::RegexBuilder::new(&self.value)
                .case_insensitive(true)
                .build()
                .is_ok_and(|re| re.is_match(haystack)),
        }
    }

    /// Whether this condition's pattern is well-formed (regex compilation).
    pub fn is_valid(&self) -> bool {
        match self.operator {
            RuleConditionOperator::Regex => regex::RegexBuilder::new(&self.value).build().is_ok(),
            _ => true,
        }
    }
}

/// Evaluates the full condition set using the rule's match mode. An empty
/// condition set never matches, so a half-saved rule cannot act on mail.
pub fn rule_matches(rule: &MailRule, fields: &RuleMessageFields<'_>) -> bool {
    if rule.conditions.is_empty() {
        return false;
    }
    let matched = match rule.match_mode {
        RuleMatchMode::Any => rule.conditions.iter().any(|c| c.matches(fields)),
        RuleMatchMode::All => rule.conditions.iter().all(|c| c.matches(fields)),
    };
    matched
}

/// Minimal locally-cached fields of one message, used to evaluate rules.
/// The body is the cached plain text (empty when unavailable).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleCandidate {
    pub email_id: String,
    pub subject: String,
    pub from_address: String,
    pub body: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(
        field: RuleConditionField,
        operator: RuleConditionOperator,
        value: &str,
    ) -> RuleCondition {
        RuleCondition {
            id: "cond-1".to_owned(),
            field,
            operator,
            value: value.to_owned(),
            sort_order: 0,
        }
    }

    fn rule(match_mode: RuleMatchMode, conditions: Vec<RuleCondition>) -> MailRule {
        MailRule {
            id: "rule-1".to_owned(),
            account_id: "acc-1".to_owned(),
            name: "test".to_owned(),
            enabled: true,
            direction: RuleDirection::Incoming,
            match_mode,
            sort_order: 0,
            conditions,
            actions: Vec::new(),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            updated_at: "2026-01-01T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn contains_is_case_insensitive_on_subject() {
        let rule = rule(
            RuleMatchMode::Any,
            vec![cond(
                RuleConditionField::Subject,
                RuleConditionOperator::Contains,
                "release",
            )],
        );
        let fields = RuleMessageFields {
            subject: "Release Notes v2",
            from_address: "a@b.test",
            body: "",
        };
        assert!(rule_matches(&rule, &fields));
        let miss = RuleMessageFields {
            subject: "Weekly digest",
            from_address: "a@b.test",
            body: "",
        };
        assert!(!rule_matches(&rule, &miss));
    }

    #[test]
    fn equals_and_not_equal_ignore_case_and_surrounding_space() {
        let eq = rule(
            RuleMatchMode::Any,
            vec![cond(
                RuleConditionField::From,
                RuleConditionOperator::Equals,
                " Alice@Example.com ",
            )],
        );
        let fields = RuleMessageFields {
            subject: "",
            from_address: "alice@example.COM",
            body: "",
        };
        assert!(rule_matches(&eq, &fields));

        let ne = rule(
            RuleMatchMode::Any,
            vec![cond(
                RuleConditionField::From,
                RuleConditionOperator::NotEquals,
                "bob@example.com",
            )],
        );
        assert!(rule_matches(&ne, &fields));
    }

    #[test]
    fn regex_matches_case_insensitively_and_reports_invalid() {
        let ok = cond(
            RuleConditionField::Body,
            RuleConditionOperator::Regex,
            "error: [0-9]+",
        );
        let fields = RuleMessageFields {
            subject: "",
            from_address: "",
            body: "ERROR: 42 occurred",
        };
        assert!(ok.matches(&fields));
        assert!(ok.is_valid());

        let bad = cond(
            RuleConditionField::Body,
            RuleConditionOperator::Regex,
            "[ invalid",
        );
        assert!(!bad.is_valid());
        assert!(!bad.matches(&fields));
    }

    #[test]
    fn all_mode_requires_every_condition() {
        let rule = rule(
            RuleMatchMode::All,
            vec![
                cond(
                    RuleConditionField::Subject,
                    RuleConditionOperator::Contains,
                    "invoice",
                ),
                cond(
                    RuleConditionField::From,
                    RuleConditionOperator::Contains,
                    "billing@",
                ),
            ],
        );
        let hit = RuleMessageFields {
            subject: "Your invoice",
            from_address: "billing@shop.test",
            body: "",
        };
        assert!(rule_matches(&rule, &hit));
        let partial = RuleMessageFields {
            subject: "Your invoice",
            from_address: "news@shop.test",
            body: "",
        };
        assert!(!rule_matches(&rule, &partial));
    }

    #[test]
    fn empty_conditions_never_match() {
        let rule = rule(RuleMatchMode::Any, Vec::new());
        let fields = RuleMessageFields {
            subject: "anything",
            from_address: "a@b.test",
            body: "",
        };
        assert!(!rule_matches(&rule, &fields));
    }

    #[test]
    fn body_condition_does_not_match_missing_body() {
        let rule = rule(
            RuleMatchMode::Any,
            vec![cond(
                RuleConditionField::Body,
                RuleConditionOperator::Contains,
                "secret",
            )],
        );
        let fields = RuleMessageFields {
            subject: "secret subject",
            from_address: "a@b.test",
            body: "",
        };
        assert!(!rule_matches(&rule, &fields));
    }
}
