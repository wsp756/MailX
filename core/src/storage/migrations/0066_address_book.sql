-- Per-account address book. These rows are created explicitly by the user;
-- recipient suggestions continue to come from cached mail and need no table.
CREATE TABLE address_book (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) = 36),
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 80),
    email TEXT NOT NULL CHECK (length(email) BETWEEN 3 AND 320 AND instr(email, '@') > 0 AND email = lower(email)),
    phone TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    group_name TEXT NOT NULL DEFAULT '',
    company TEXT NOT NULL DEFAULT '',
    department TEXT NOT NULL DEFAULT '',
    position TEXT NOT NULL DEFAULT '',
    role TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (account_id, email)
) STRICT;

CREATE INDEX address_book_account_name ON address_book(account_id, name COLLATE NOCASE, email);
CREATE INDEX address_book_account_group ON address_book(account_id, group_name COLLATE NOCASE);
