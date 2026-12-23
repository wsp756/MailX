//! Background worker that fires optional planner alarms while MailX is running.
//! It polls local items on a short interval, emits one event per due item, and
//! keeps an in-memory set of alarms already fired this session so a single
//! alarm is not shown repeatedly. Overdue alarms that were missed while the
//! app was closed fire once on the next launch, which is the point of an
//! alarm. Nothing here writes to the store or contacts a mail server.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::runtime::Handle;
use tokio::sync::Notify;

use super::MailxCore;
use crate::accounts::AccountService;
use crate::events::{CoreEvent, Events, PlannerReminderDue};

/// How often the worker re-scans for due alarms.
const POLL: Duration = Duration::from_secs(30);

pub(super) struct PlannerReminderManager {
    notify: Arc<Notify>,
    stop: Arc<AtomicBool>,
    task: tokio::task::AbortHandle,
}

impl PlannerReminderManager {
    pub(super) fn new(
        service: &Arc<Mutex<AccountService>>,
        runtime: Handle,
        events: Events,
    ) -> Self {
        let weak: Weak<Mutex<AccountService>> = Arc::downgrade(service);
        let notify = Arc::new(Notify::new());
        let stop = Arc::new(AtomicBool::new(false));
        let fired: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let loop_notify = notify.clone();
        let loop_stop = stop.clone();
        let task = runtime
            .spawn(async move {
                loop {
                    if loop_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(service) = weak.upgrade() else {
                        return;
                    };
                    let due = fire_due(&service, &fired);
                    for item in due {
                        events.emit(&CoreEvent::PlannerReminder(item));
                    }
                    if loop_stop.load(Ordering::Relaxed) {
                        return;
                    }
                    tokio::select! {
                        _ = loop_notify.notified() => {}
                        _ = tokio::time::sleep(POLL) => {}
                    }
                }
            })
            .abort_handle();
        Self { notify, stop, task }
    }

    /// Re-scan now after an item was created or edited.
    pub(super) fn wake(&self) {
        self.notify.notify_one();
    }

    pub(super) fn shutdown(&self) -> Vec<tokio::task::AbortHandle> {
        self.stop.store(true, Ordering::Relaxed);
        self.notify.notify_waiters();
        self.task.abort();
        vec![self.task.clone()]
    }
}

fn fire_due(
    service: &Arc<Mutex<AccountService>>,
    fired: &Arc<Mutex<HashSet<String>>>,
) -> Vec<PlannerReminderDue> {
    let guard = match service.lock() {
        Ok(guard) => guard,
        Err(_) => return Vec::new(),
    };
    let items = match guard.storage().list_planner_items() {
        Ok(items) => items,
        Err(_) => return Vec::new(),
    };
    let now = Utc::now();
    drop(guard);

    let mut seen = match fired.lock() {
        Ok(seen) => seen,
        Err(_) => return Vec::new(),
    };
    let mut due = Vec::new();
    for item in items {
        // Both events and to-dos can carry an alarm. Completed items and
        // items without a reminder time are ignored.
        if item.done {
            continue;
        }
        let Some(raw) = item.remind_at.as_deref() else {
            continue;
        };
        let Ok(moment) = DateTime::parse_from_rfc3339(raw) else {
            continue;
        };
        if moment.with_timezone(&Utc) > now {
            continue;
        }
        if !seen.insert(item.id.clone()) {
            continue;
        }
        due.push(PlannerReminderDue {
            id: item.id,
            title: item.title,
            kind: item.kind,
            remind_at: raw.to_owned(),
        });
    }
    due
}

impl MailxCore {
    /// Re-scan planner alarms now after an item's reminder time changed.
    pub(crate) fn wake_planner_reminders(&self) {
        self.planner_reminders.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::AccountService;
    use crate::mail::{CreatePlannerItemRequest, PlannerKind};
    use crate::secrets::test_support::MemorySecrets;

    fn service(dir: &std::path::Path) -> Arc<Mutex<AccountService>> {
        Arc::new(Mutex::new(
            AccountService::open(dir, Arc::new(MemorySecrets::default())).unwrap(),
        ))
    }

    fn item(
        svc: &Arc<Mutex<AccountService>>,
        title: &str,
        remind_at: Option<&str>,
        done: bool,
    ) -> String {
        let mut guard = svc.lock().unwrap();
        let created = guard
            .storage_mut()
            .create_planner_item(&CreatePlannerItemRequest {
                kind: PlannerKind::Event,
                title: title.to_owned(),
                start_at: None,
                end_at: None,
                all_day: false,
                remind_at: remind_at.map(str::to_owned),
                location: None,
                url: None,
                notes: None,
                matched_text: None,
                email_id: None,
                account_id: None,
            })
            .unwrap();
        if done {
            guard
                .storage_mut()
                .update_planner_item(&crate::mail::UpdatePlannerItemRequest {
                    id: created.id.clone(),
                    title: None,
                    start_at: None,
                    end_at: None,
                    all_day: None,
                    remind_at: None,
                    location: None,
                    url: None,
                    notes: None,
                    done: Some(true),
                })
                .unwrap();
        }
        created.id
    }

    #[test]
    fn fires_due_reminders_once_and_skips_future_and_done() {
        let dir = tempfile::tempdir().unwrap();
        let svc = service(dir.path());
        let past = (Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
        let future = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        let due_id = item(&svc, "Past alarm", Some(&past), false);
        item(&svc, "Future alarm", Some(&future), false);
        item(&svc, "Done alarm", Some(&past), true);
        item(&svc, "No alarm", None, false);

        let fired = Arc::new(Mutex::new(HashSet::new()));
        let first = fire_due(&svc, &fired);
        assert_eq!(first.len(), 1, "only the due, unfinished alarm should fire");
        assert_eq!(first[0].id, due_id);
        assert_eq!(first[0].title, "Past alarm");

        let second = fire_due(&svc, &fired);
        assert!(second.is_empty(), "the same alarm must not fire twice");
    }
}
