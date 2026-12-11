-- Per-account automatic mail rules: conditions plus actions, applied to new
-- incoming/outgoing mail and on demand to already-cached history. Rule
-- definitions are local-only; actions reuse the existing tag, move and flag
-- machinery instead of opening a separate server connection.
CREATE TABLE mail_rules (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 64),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    direction TEXT NOT NULL CHECK (direction IN ('incoming', 'outgoing')),
    match_mode TEXT NOT NULL DEFAULT 'any' CHECK (match_mode IN ('any', 'all')),
    sort_order INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX mail_rules_order ON mail_rules (account_id, direction, sort_order ASC, created_at ASC, id ASC);

CREATE TABLE mail_rule_conditions (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    rule_id TEXT NOT NULL REFERENCES mail_rules(id) ON DELETE CASCADE,
    field TEXT NOT NULL CHECK (field IN ('subject', 'from', 'body')),
    operator TEXT NOT NULL CHECK (operator IN ('contains', 'equals', 'notEquals', 'regex')),
    value TEXT NOT NULL CHECK (length(value) BETWEEN 1 AND 512),
    sort_order INTEGER NOT NULL
) STRICT;

CREATE INDEX mail_rule_conditions_order ON mail_rule_conditions (rule_id, sort_order ASC, id ASC);

CREATE TABLE mail_rule_actions (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    rule_id TEXT NOT NULL REFERENCES mail_rules(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('tag', 'move', 'star')),
    target TEXT NOT NULL DEFAULT '' CHECK (length(target) <= 512),
    sort_order INTEGER NOT NULL
) STRICT;

CREATE INDEX mail_rule_actions_order ON mail_rule_actions (rule_id, sort_order ASC, id ASC);
