//! Builds what the user is asked to confirm. Everything shown comes from the
//! core's current data (the draft, the queue item, the emails), looked up
//! under the run's grant; the model's arguments only say which records. This
//! blocks on storage, so it runs on a blocking thread.
use std::{collections::HashSet, path::Path};

use serde_json::Value;

use super::types::{
    ConfirmAction, ConfirmAttachment, ConfirmDraftChange, ConfirmWarning, ConfirmationDetails,
    ConfirmationRequest, OrganizeChange, PlannerChange, RulesChange,
};
use crate::{AppError, DraftOrigin, ErrorCode, MailxCore, mail::PlannerKind, tools::Grant};

/// Characters of the body shown on a send confirmation.
pub(crate) const BODY_PREVIEW_CHARS: usize = 300;
/// Subjects listed for an organize confirmation.
const MAX_SUBJECTS: usize = 5;
const MAX_SUBJECT_CHARS: usize = 200;

fn not_found() -> AppError {
    AppError::new(ErrorCode::NotFound)
}

fn str_arg<'a>(arguments: &'a Value, field: &str) -> Option<&'a str> {
    arguments.get(field).and_then(Value::as_str)
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The draft the call names, if it is in the grant's scope.
fn scoped_draft(
    core: &MailxCore,
    grant: &Grant,
    arguments: &Value,
) -> Result<crate::Draft, AppError> {
    let id = str_arg(arguments, "draftId").ok_or_else(|| AppError::validation("draftId"))?;
    let draft = core.get_draft(id)?;
    if grant.accounts.permits(&draft.account_id) {
        Ok(draft)
    } else {
        Err(not_found())
    }
}

fn scoped_outbox(
    core: &MailxCore,
    grant: &Grant,
    arguments: &Value,
) -> Result<crate::OutboxItem, AppError> {
    let id = str_arg(arguments, "outboxId").ok_or_else(|| AppError::validation("outboxId"))?;
    let item = core.outbox_read(id)?;
    if grant.accounts.permits(&item.account_id) {
        Ok(item)
    } else {
        Err(not_found())
    }
}

/// `seen` holds the lowercased addresses of the mail the assistant read or
/// searched in this run.
pub(crate) fn build(
    core: &MailxCore,
    grant: &Grant,
    tool: &str,
    arguments: &Value,
    seen: &HashSet<String>,
) -> Result<ConfirmationRequest, AppError> {
    let (action, details) = match tool {
        "outbox_send" => {
            if str_arg(arguments, "action") == Some("retry") {
                let item = scoped_outbox(core, grant, arguments)?;
                (ConfirmAction::Send, outbox_details(item, true))
            } else {
                (
                    ConfirmAction::Send,
                    send_details(core, grant, arguments, seen)?,
                )
            }
        }
        "outbox_cancel" => {
            let item = scoped_outbox(core, grant, arguments)?;
            (ConfirmAction::CancelSend, outbox_details(item, false))
        }
        "mail_flags"
        | "mail_archive"
        | "mail_tags"
        | "accounts_refresh_sync"
        | "contacts_create"
        | "contacts_update"
        | "contacts_delete"
        | "tags_create"
        | "tags_update"
        | "tags_delete"
        | "appearance_set" => (
            ConfirmAction::Organize,
            organize_details(core, grant, tool, arguments)?,
        ),
        "planner_create" | "planner_update" | "planner_delete" => (
            ConfirmAction::Planner,
            planner_details(core, grant, tool, arguments)?,
        ),
        "rules_create" | "rules_update" | "rules_delete" | "rules_apply_history" => (
            ConfirmAction::Rules,
            rules_details(core, grant, tool, arguments)?,
        ),
        "draft_create" => (
            ConfirmAction::AiDraft,
            ConfirmationDetails::Draft {
                subject: clip(
                    str_arg(arguments, "subject").unwrap_or_default(),
                    MAX_SUBJECT_CHARS,
                ),
                origin: DraftOrigin::Ai,
                change: ConfirmDraftChange::Create,
            },
        ),
        "draft_reply" => {
            let id =
                str_arg(arguments, "emailId").ok_or_else(|| AppError::validation("emailId"))?;
            let mail = core.get_email(id)?;
            if !grant.accounts.permits(&mail.summary.account_id) {
                return Err(not_found());
            }
            (
                ConfirmAction::AiDraft,
                ConfirmationDetails::Draft {
                    subject: clip(&mail.summary.subject, MAX_SUBJECT_CHARS),
                    origin: DraftOrigin::Ai,
                    change: ConfirmDraftChange::Create,
                },
            )
        }
        "draft_update" | "draft_delete" | "draft_attachments" => {
            let draft = scoped_draft(core, grant, arguments)?;
            let adding = str_arg(arguments, "action") != Some("remove");
            let change = match tool {
                "draft_attachments" if !adding => ConfirmDraftChange::AttachmentRemoved {
                    file_name: clip(
                        &draft
                            .attachments
                            .iter()
                            .find(|attachment| {
                                str_arg(arguments, "attachmentId") == Some(attachment.id.as_str())
                            })
                            .ok_or_else(not_found)?
                            .file_name,
                        MAX_SUBJECT_CHARS,
                    ),
                },
                "draft_update" => ConfirmDraftChange::Update {
                    fields: ["to", "cc", "bcc", "subject", "bodyHtml"]
                        .into_iter()
                        .filter(|field| arguments.get(*field).is_some_and(|v| !v.is_null()))
                        .map(|field| if field == "bodyHtml" { "body" } else { field })
                        .map(str::to_owned)
                        .collect(),
                },
                "draft_delete" => ConfirmDraftChange::Delete,
                "draft_attachments" => ConfirmDraftChange::AttachmentAdded {
                    file_name: clip(&added_file_name(arguments), MAX_SUBJECT_CHARS),
                },
                _ => return Err(AppError::validation("tool")),
            };
            let action = match draft.origin {
                DraftOrigin::Ai => ConfirmAction::AiDraft,
                DraftOrigin::User | DraftOrigin::Mcp => ConfirmAction::UserDraft,
            };
            (
                action,
                ConfirmationDetails::Draft {
                    subject: clip(&draft.subject, MAX_SUBJECT_CHARS),
                    origin: draft.origin,
                    change,
                },
            )
        }
        _ => return Err(AppError::new(ErrorCode::Internal)),
    };
    Ok(ConfirmationRequest {
        action,
        tool: tool.to_owned(),
        details,
    })
}

/// Planner confirmations show the item title and change read from local data,
/// never the model's description of what it intended to do.
fn planner_details(
    core: &MailxCore,
    grant: &Grant,
    tool: &str,
    arguments: &Value,
) -> Result<ConfirmationDetails, AppError> {
    let change = match tool {
        "planner_create" => {
            let kind = match str_arg(arguments, "kind") {
                Some("event") => PlannerKind::Event,
                Some("task") => PlannerKind::Task,
                _ => return Err(AppError::validation("kind")),
            };
            let title = clip(
                str_arg(arguments, "title").unwrap_or_default(),
                MAX_SUBJECT_CHARS,
            );
            if title.trim().is_empty() {
                return Err(AppError::validation("title"));
            }
            let when = str_arg(arguments, "startAt").map(|value| clip(value, 40));
            PlannerChange::Create { kind, title, when }
        }
        "planner_update" | "planner_delete" => {
            let id = str_arg(arguments, "id").ok_or_else(|| AppError::validation("id"))?;
            let item = core
                .list_planner_items()?
                .into_iter()
                .find(|item| item.id == id)
                .ok_or_else(not_found)?;
            if let Some(account_id) = &item.account_id {
                if !grant.accounts.permits(account_id) {
                    return Err(not_found());
                }
            }
            let title = clip(&item.title, MAX_SUBJECT_CHARS);
            if tool == "planner_delete" {
                PlannerChange::Delete { title }
            } else {
                PlannerChange::Update {
                    title,
                    done: arguments.get("done").and_then(Value::as_bool),
                }
            }
        }
        _ => return Err(AppError::validation("tool")),
    };
    Ok(ConfirmationDetails::Planner { change })
}

/// Rule facts come from the local store; the model's arguments only name ids.
fn rules_details(
    core: &MailxCore,
    grant: &Grant,
    tool: &str,
    arguments: &Value,
) -> Result<ConfirmationDetails, AppError> {
    let change = match tool {
        "rules_create" => {
            let name = clip(
                str_arg(arguments, "name").unwrap_or_default(),
                MAX_SUBJECT_CHARS,
            );
            if name.trim().is_empty() {
                return Err(AppError::validation("name"));
            }
            let account_id =
                str_arg(arguments, "accountId").ok_or_else(|| AppError::validation("accountId"))?;
            if !grant.accounts.permits(account_id) {
                return Err(not_found());
            }
            RulesChange::Create { name }
        }
        "rules_update" | "rules_delete" => {
            let id = str_arg(arguments, "id").ok_or_else(|| AppError::validation("id"))?;
            let accounts = core.account_identities()?;
            let mut found = None;
            for account in &accounts {
                if let Ok(rules) = core.list_mail_rules(&account.id) {
                    if let Some(rule) = rules.into_iter().find(|rule| rule.id == id) {
                        found = Some(rule);
                        break;
                    }
                }
            }
            let rule = found.ok_or_else(not_found)?;
            if !grant.accounts.permits(&rule.account_id) {
                return Err(not_found());
            }
            let name = clip(&rule.name, MAX_SUBJECT_CHARS);
            if tool == "rules_delete" {
                RulesChange::Delete { name }
            } else {
                RulesChange::Update { name }
            }
        }
        "rules_apply_history" => {
            let account_id =
                str_arg(arguments, "accountId").ok_or_else(|| AppError::validation("accountId"))?;
            if !grant.accounts.permits(account_id) {
                return Err(not_found());
            }
            RulesChange::ApplyHistory {
                account_id: account_id.to_owned(),
            }
        }
        _ => return Err(AppError::validation("tool")),
    };
    Ok(ConfirmationDetails::Rules { change })
}

/// The name the file will carry: `fileName`, else the path's last part.
fn added_file_name(arguments: &Value) -> String {
    str_arg(arguments, "fileName")
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            str_arg(arguments, "filePath")
                .and_then(|path| Path::new(path).file_name())
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default()
}

fn outbox_details(item: crate::OutboxItem, retry: bool) -> ConfirmationDetails {
    ConfirmationDetails::Outbox {
        retry,
        sender_address: item.sender_email_address,
        subject: clip(&item.subject, MAX_SUBJECT_CHARS),
        recipients: item.recipients,
        recipient_count: item.recipient_count,
    }
}

fn send_details(
    core: &MailxCore,
    grant: &Grant,
    arguments: &Value,
    seen: &HashSet<String>,
) -> Result<ConfirmationDetails, AppError> {
    let draft = scoped_draft(core, grant, arguments)?;
    let identity = core
        .account_identities()?
        .into_iter()
        .find(|account| account.id == draft.account_id)
        .ok_or_else(not_found)?;
    let addresses: Vec<String> = {
        let mut all: Vec<String> = draft
            .to
            .iter()
            .chain(&draft.cc)
            .chain(&draft.bcc)
            .map(|recipient| recipient.address.trim().to_lowercase())
            .collect();
        all.sort();
        all.dedup();
        all
    };
    let known: HashSet<String> = core
        .known_correspondents(&draft.account_id, &addresses)?
        .into_iter()
        .collect();
    let mut warnings = Vec::new();
    if addresses.iter().any(|address| !known.contains(address)) {
        warnings.push(ConfirmWarning::NewRecipient);
    }
    if addresses.iter().any(|address| !seen.contains(address)) {
        warnings.push(ConfirmWarning::NotInConversation);
    }
    let attachments: Vec<ConfirmAttachment> = draft
        .attachments
        .iter()
        .filter(|attachment| !attachment.inline)
        .map(|attachment| ConfirmAttachment {
            file_name: clip(&attachment.file_name, MAX_SUBJECT_CHARS),
            size: attachment.size,
        })
        .collect();
    if !attachments.is_empty() {
        warnings.push(ConfirmWarning::HasAttachments);
    }
    let scheduled_at = match str_arg(arguments, "scheduledAt")
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => Some(crate::accounts::outbox::validate_scheduled_at(
            value,
            chrono::Utc::now(),
        )?),
        None => None,
    };
    Ok(ConfirmationDetails::Send {
        account_name: identity.display_name,
        account_address: identity.email_address,
        to: draft.to,
        cc: draft.cc,
        bcc: draft.bcc,
        subject: clip(&draft.subject, MAX_SUBJECT_CHARS),
        body_preview: clip(draft.body_text.trim(), BODY_PREVIEW_CHARS),
        attachments,
        warnings,
        scheduled_at,
    })
}

fn organize_details(
    core: &MailxCore,
    grant: &Grant,
    tool: &str,
    arguments: &Value,
) -> Result<ConfirmationDetails, AppError> {
    let local_write = |fallback: &str| {
        let raw = arguments
            .get("name")
            .or_else(|| arguments.get("themePalette"))
            .or_else(|| arguments.get("theme"))
            .or_else(|| arguments.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(fallback);
        OrganizeChange::LocalWrite {
            label: clip(raw, crate::MAX_TAG_NAME_CHARS),
        }
    };
    let change = match tool {
        // Local contact/tag/appearance writes: confirmation shows the target's
        // name from the tool arguments, never from mail content.
        "contacts_create" | "contacts_update" | "contacts_delete" | "tags_create"
        | "tags_update" | "tags_delete" | "appearance_set" => local_write(tool),
        // One tool now covers both directions.
        "mail_archive" => match arguments
            .get("archive")
            .and_then(serde_json::Value::as_bool)
        {
            Some(false) => OrganizeChange::Unarchive,
            _ => OrganizeChange::Archive,
        },
        "mail_tags" => {
            let resolve_labels = |key: &str| -> Vec<String> {
                arguments
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(20)
                    .map(|raw| {
                        core.find_mail_tag_by_id_or_name(raw)
                            .ok()
                            .flatten()
                            .map_or_else(|| clip(raw, crate::MAX_TAG_NAME_CHARS), |tag| tag.name)
                    })
                    .collect()
            };
            OrganizeChange::Tags {
                add: resolve_labels("addTags"),
                remove: resolve_labels("removeTags"),
            }
        }
        "accounts_refresh_sync" => OrganizeChange::Refresh,
        _ => OrganizeChange::Flags {
            is_read: arguments.get("isRead").and_then(Value::as_bool),
            is_starred: arguments.get("isStarred").and_then(Value::as_bool),
        },
    };
    let mut count = 0u32;
    let mut subjects = Vec::new();
    let no_email_ids = matches!(
        tool,
        "accounts_refresh_sync"
            | "contacts_create"
            | "contacts_update"
            | "contacts_delete"
            | "tags_create"
            | "tags_update"
            | "tags_delete"
            | "appearance_set"
    );
    if !no_email_ids {
        let ids = arguments
            .get("emailIds")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::validation("emailIds"))?;
        // The tools take at most 50 ids; anything longer fails there.
        for id in ids.iter().filter_map(Value::as_str).take(50) {
            let Ok(mail) = core.email_summary(id) else {
                continue;
            };
            if !grant.accounts.permits(&mail.account_id) {
                continue;
            }
            count += 1;
            if subjects.len() < MAX_SUBJECTS {
                subjects.push(clip(&mail.subject, MAX_SUBJECT_CHARS));
            }
        }
    }
    Ok(ConfirmationDetails::Organize {
        change,
        count,
        subjects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        MailxCore,
        secrets::test_support::MemorySecrets,
        tools::{AccountScope, Grant},
    };
    use serde_json::json;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn core() -> (TempDir, MailxCore) {
        let dir = TempDir::new().unwrap();
        let core = MailxCore::open(
            dir.path(),
            Arc::new(MemorySecrets::default()),
            tokio::runtime::Handle::current(),
            Arc::new(|_: &crate::CoreEvent| {}),
        )
        .unwrap();
        (dir, core)
    }

    #[tokio::test]
    async fn local_write_tools_build_a_confirmation_from_arguments() {
        let (_dir, core) = core();
        let grant = Grant::new(AccountScope::All, Grant::mcp_default().actions);
        let cases = [
            ("contacts_create", json!({ "name": "Alice" }), "Alice"),
            ("contacts_delete", json!({ "id": "contact-1" }), "contact-1"),
            ("tags_create", json!({ "name": "重要" }), "重要"),
            ("tags_delete", json!({ "id": "tag-1" }), "tag-1"),
            ("appearance_set", json!({ "themePalette": "nord" }), "nord"),
        ];
        for (tool, args, label) in cases {
            let request = build(&core, &grant, tool, &args, &HashSet::new()).unwrap();
            assert_eq!(request.action, ConfirmAction::Organize);
            match request.details {
                ConfirmationDetails::Organize { change, .. } => match change {
                    OrganizeChange::LocalWrite { label: shown } => {
                        assert_eq!(shown, label, "{tool}")
                    }
                    other => panic!("{tool}: unexpected change {other:?}"),
                },
                other => panic!("{tool}: unexpected details {other:?}"),
            }
        }
    }
}
