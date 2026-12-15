-- Covering index for search_docs: lets refresh_message and search queries
-- satisfy SELECT rowid, has_body FROM search_docs WHERE email_id = ?1
-- entirely from the index without a table lookup. The existing UNIQUE
-- constraint on email_id already provides an index; this one adds has_body
-- so the common "does this doc have a body?" check is covered.
CREATE INDEX IF NOT EXISTS search_docs_email_covering ON search_docs (email_id, has_body);
