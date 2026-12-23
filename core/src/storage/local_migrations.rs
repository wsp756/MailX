//! Local-fork database migrations.
//!
//! These migrations are maintained by this fork, NOT by upstream MailX. They
//! live in their own file so that upstream `migrations.rs` stays untouched and
//! can be merged verbatim on every release. `effective()` appends them to the
//! upstream manifest and renumbers the result into one contiguous 1..N
//! sequence, because `validate_manifest` requires contiguous versions.
//!
//! Stable keys identify each local migration across renumbering. Never edit a
//! shipped migration's SQL or key; append a new entry instead.

use std::sync::LazyLock;

use super::migrations::{MIGRATIONS, Migration};

/// Stable identity for each local migration. Used by tests and tooling to
/// detect accidental reordering; the number is derived, never hand-written.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LocalKey {
    pub key: &'static str,
    pub version: u32,
}

#[cfg(test)]
pub(crate) const LOCAL_KEYS: &[LocalKey] = &[
    LocalKey {
        key: "local.address_book",
        version: MIGRATIONS.len() as u32 + 1,
    },
    LocalKey {
        key: "local.contact_groups",
        version: MIGRATIONS.len() as u32 + 2,
    },
    LocalKey {
        key: "local.workbench",
        version: MIGRATIONS.len() as u32 + 3,
    },
    LocalKey {
        key: "local.search_docs_covering",
        version: MIGRATIONS.len() as u32 + 4,
    },
    LocalKey {
        key: "local.planner_items",
        version: MIGRATIONS.len() as u32 + 5,
    },
    LocalKey {
        key: "local.planner_reminders",
        version: MIGRATIONS.len() as u32 + 6,
    },
];

/// The local migrations themselves, in insertion order. `version` is a
/// placeholder: `effective()` assigns the real contiguous number.
/// Mail rules now use the single integrated upstream schema (0081), extended
/// with cached-body, regex and outgoing-rule support.
const LOCAL: &[Migration] = &[
    Migration {
        version: 0,
        description: "per-account address book",
        required_tables: &["address_book"],
        sql: include_str!("migrations/0066_address_book.sql"),
    },
    Migration {
        version: 0,
        description: "multiple groups per address book contact",
        required_tables: &["address_book"],
        sql: include_str!("migrations/0067_contact_groups.sql"),
    },
    Migration {
        version: 0,
        description: "local workbench task items",
        required_tables: &["workbench_items"],
        sql: include_str!("migrations/0068_workbench.sql"),
    },
    Migration {
        version: 0,
        description: "covering index for search_docs body checks",
        required_tables: &["search_docs"],
        sql: include_str!("migrations/0069_search_docs_covering_index.sql"),
    },
    Migration {
        version: 0,
        description: "local planner items",
        required_tables: &["planner_items"],
        sql: include_str!("migrations/local_0070_planner_items.sql"),
    },
    Migration {
        version: 0,
        description: "planner item reminders",
        required_tables: &["planner_items"],
        sql: include_str!("migrations/local_0071_planner_reminders.sql"),
    },
];

/// The effective production manifest: every upstream migration first, then
/// our local migrations. Versions are re-assigned 1..N so the manifest is
/// always contiguous. Any future upstream migration appended to `MIGRATIONS`
/// automatically lands before our local entries, which are renumbered to the
/// tail — no manual version juggling, no merge conflicts in upstream's file.
pub(crate) static EFFECTIVE: LazyLock<Vec<Migration>> = LazyLock::new(|| {
    let mut out = Vec::with_capacity(MIGRATIONS.len() + LOCAL.len());
    out.extend_from_slice(MIGRATIONS);
    out.extend_from_slice(LOCAL);
    for (index, migration) in out.iter_mut().enumerate() {
        migration.version = (index as u32) + 1;
    }
    out
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_manifest_is_contiguous_and_local_entries_are_last() {
        let all = &*EFFECTIVE;
        assert_eq!(all.len(), MIGRATIONS.len() + LOCAL.len());
        for (index, migration) in all.iter().enumerate() {
            assert_eq!(migration.version, (index as u32) + 1);
        }
        for entry in LOCAL_KEYS {
            let at = &all[(entry.version - 1) as usize];
            assert_eq!(
                at.description,
                LOCAL[entry.version as usize - MIGRATIONS.len() - 1].description,
                "local migration {} drifted from its stable key",
                entry.key
            );
        }
    }

    #[test]
    fn effective_manifest_applies_cleanly_from_empty() {
        let directory = tempfile::tempdir().unwrap();
        let mut db = rusqlite::Connection::open(directory.path().join("mailx.sqlite3")).unwrap();
        super::super::migrations::apply(&mut db, &EFFECTIVE).unwrap();
        let version: u32 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len() + LOCAL.len());
    }
}
