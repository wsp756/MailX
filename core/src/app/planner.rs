//! Public local-planner commands shared by desktop, server and mobile hosts.
use super::MailxCore;
use crate::{
    AppError,
    e2ee_sync::model::record_kinds,
    mail::{CreatePlannerItemRequest, PlannerItem, UpdatePlannerItemRequest},
};

impl MailxCore {
    pub fn list_planner_items(&self) -> Result<Vec<PlannerItem>, AppError> {
        self.accounts()?.storage().list_planner_items()
    }

    pub fn create_planner_item(
        &self,
        request: &CreatePlannerItemRequest,
    ) -> Result<PlannerItem, AppError> {
        let item = self
            .accounts()?
            .storage_mut()
            .create_planner_item(request)?;
        self.notify_e2ee_dirty(record_kinds::PLANNER_ITEM, &item.id, false);
        self.wake_planner_reminders();
        self.emit_planner_changed(&item.id);
        Ok(item)
    }

    pub fn update_planner_item(
        &self,
        request: &UpdatePlannerItemRequest,
    ) -> Result<PlannerItem, AppError> {
        let item = self
            .accounts()?
            .storage_mut()
            .update_planner_item(request)?;
        self.notify_e2ee_dirty(record_kinds::PLANNER_ITEM, &item.id, false);
        self.wake_planner_reminders();
        self.emit_planner_changed(&item.id);
        Ok(item)
    }

    pub fn delete_planner_item(&self, id: &str) -> Result<(), AppError> {
        self.accounts()?.storage_mut().delete_planner_item(id)?;
        self.notify_e2ee_dirty(record_kinds::PLANNER_ITEM, id, true);
        self.emit_planner_changed(id);
        Ok(())
    }
}

impl MailxCore {
    /// Tell every open planner view to refetch after a local write, so agent
    /// and MCP changes are visible without a restart. The source is the user
    /// here because these public commands are the UI/RPC path; the agent path
    /// calls the same store methods through `crate::tools`.
    fn emit_planner_changed(&self, item_id: &str) {
        self.events.emit(&crate::events::CoreEvent::PlannerChanged(
            crate::events::PlannerChanged {
                item_id: item_id.to_owned(),
                source: crate::events::MailChangeSource::User,
            },
        ));
    }
}
