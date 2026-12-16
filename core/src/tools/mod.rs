//! The transport-agnostic tool layer shared by the local MCP adapter and the
//! built-in agent (ADR 0004, `docs/architecture/agent-tools.md`).
//!
//! Hosts build a [`RequestContext`] from what they know (who is connected and
//! what the user granted) and call [`Tools::call`]; tool input can never
//! widen that context. Calls block on storage like [`crate::MailxCore`], so
//! async hosts must run them in `spawn_blocking`. Nothing here depends on
//! Tauri, Axum, a UI or an MCP crate.
mod accounts;
mod appearance;
mod attachments;
mod audit;
mod context;
mod discovery;
mod drafts;
mod error;
mod help;
mod local_data;
mod mail;
mod organize;
mod paging;
mod planner;
mod rules;
mod sending;
mod spec;
#[cfg(test)]
mod tests;
mod trusted;
mod ui;

pub use accounts::{AccountInfo, ListAccountsInput, ListAccountsOutput, SyncStatus};
pub use appearance::{AppearanceSetInput, AppearanceSetOutput};
pub use attachments::{
    AddDraftAttachmentInput, AddDraftAttachmentOutput, ReadAttachmentEncoding,
    ReadAttachmentFormat, ReadEmailAttachmentInput, ReadEmailAttachmentOutput,
    RemoveDraftAttachmentInput, RemoveDraftAttachmentOutput, SaveEmailAttachmentInput,
    SaveEmailAttachmentOutput,
};
pub use audit::{NoAudit, ToolAudit, ToolCallRecord};
pub use context::{AccountScope, Action, Audience, Grant, Principal, RequestContext};
pub use discovery::{ContactsInput, ContactsOutput, ConversationInput, ConversationOutput};
pub use drafts::{
    CreateDraftInput, CreateDraftOutput, DeleteDraftInput, DeleteDraftOutput, DraftIdInput,
    ListDraftsInput, ListDraftsOutput, ReadDraftOutput, UpdateDraftInput, UpdateDraftOutput,
};
pub use error::{ToolError, ToolErrorCode};
pub use help::{HelpEntry, HelpInput, HelpOutput};
pub use local_data::{
    ContactsCreateInput, ContactsDeleteInput, ContactsDeleteOutput, ContactsMutationOutput,
    ContactsUpdateInput, TagsCreateInput, TagsDeleteInput, TagsDeleteOutput, TagsMutationOutput,
    TagsUpdateInput,
};
pub use mail::{
    Address, AttachmentInfo, EmailHit, EmailTagInfo, HitSegment, ReadEmailInput, ReadEmailOutput,
    Recipients, SearchEmailsInput, SearchEmailsOutput,
};
pub use organize::{
    ArchiveEmailsInput, ArchiveEmailsOutput, ListTagsInput, ListTagsOutput, SetEmailFlagsInput,
    SetEmailFlagsOutput, SetMailTagsInput, SetMailTagsOutput, TagSummary,
};
pub use planner::{
    PlannerCreateInput, PlannerDeleteInput, PlannerDeleteOutput, PlannerListInput,
    PlannerListOutput, PlannerMutationOutput, PlannerUpdateInput,
};
pub use rules::{
    RulesApplyHistoryInput, RulesDeleteInput, RulesDeleteOutput, RulesListInput, RulesListOutput,
    RulesMutationOutput,
};
pub use sending::{
    ListOutboxInput, ListOutboxOutput, OutboxFailure, OutboxIdInput, OutboxInfo, SendAction,
    SendEmailInput,
};
pub use spec::{Annotations, AudiencePolicy, ToolCall, ToolDescriptor, ToolSpec, Tools};
pub use trusted::{PreviousEmailTags, PreviousFlags, TrustedOutput};
pub use ui::{ShowEmailInput, ShowEmailOutput};
