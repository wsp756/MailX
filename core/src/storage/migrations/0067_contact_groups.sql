-- Contacts can belong to several groups. The original single group stays for
-- older builds and search indexing; group_names is the authoritative list.
ALTER TABLE address_book ADD COLUMN group_names TEXT NOT NULL DEFAULT '[]';

UPDATE address_book
SET group_names = json_array(group_name)
WHERE group_name <> '' AND group_names = '[]';
