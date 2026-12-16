-- Optional alarm time for calendar events and to-dos. An RFC 3339 timestamp
-- with offset; NULL means no reminder. The planner reminder worker fires a
-- desktop notification once when the time arrives while MailX is running.
ALTER TABLE planner_items ADD COLUMN remind_at TEXT;

CREATE INDEX planner_items_reminder ON planner_items (remind_at) WHERE remind_at IS NOT NULL;
