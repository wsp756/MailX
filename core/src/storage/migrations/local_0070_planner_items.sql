-- Local planner: calendar events and to-dos added from AI action items or
-- created by hand. Kept in one table so a single list can be sorted by due
-- time; `email_id` links an item back to the source message for jump-to-mail.
CREATE TABLE planner_items (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('event', 'task')),
    title TEXT NOT NULL,
    start_at TEXT,
    end_at TEXT,
    all_day INTEGER NOT NULL DEFAULT 0 CHECK (all_day IN (0, 1)),
    location TEXT,
    url TEXT,
    notes TEXT,
    matched_text TEXT,
    email_id TEXT,
    account_id TEXT,
    done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
) STRICT;

CREATE INDEX planner_items_kind_due ON planner_items (kind, done, start_at, sort_order);
CREATE INDEX planner_items_email ON planner_items (email_id);
