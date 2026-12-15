-- Workbench task items: local-only to-do records with status, priority,
-- importance/urgent flags, a checklist, and notes. Stored as JSON columns
-- for the checklist to keep the schema simple; the item itself is flat.
CREATE TABLE workbench_items (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'doing', 'done')),
    priority TEXT NOT NULL DEFAULT 'normal' CHECK (priority IN ('low', 'normal', 'high')),
    important INTEGER NOT NULL DEFAULT 0 CHECK (important IN (0, 1)),
    urgent INTEGER NOT NULL DEFAULT 0 CHECK (urgent IN (0, 1)),
    date TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    checklist TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX idx_workbench_items_date ON workbench_items(date);
CREATE INDEX idx_workbench_items_status ON workbench_items(status);
