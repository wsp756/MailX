use super::*;
use mailx_core::mail::verification_code::{Detection, detect};
use mailx_core::{MailAddress, NewMailMessage, NotificationSound};

fn mail() -> NewMail {
    NewMail {
        account_id: "account".into(),
        account_name: "Personal".into(),
        count: 5,
        messages: (1..=5)
            .map(|i| NewMailMessage {
                email_id: format!("mail-{i}"),
                from: MailAddress {
                    name: Some(format!("Sender {i}")),
                    address: format!("s{i}@example.test"),
                },
                subject: if i == 5 {
                    "Your verification code".into()
                } else {
                    format!("Message {i}")
                },
                received_at: "2026-11-13T10:00:00Z".into(),
                is_priority: false,
                in_main_list: true,
            })
            .collect(),
    }
}

fn found() -> HashMap<String, Candidate> {
    let Detection::Found { candidate } = detect("", "Verification code: 001234").unwrap() else {
        panic!("fixture");
    };
    HashMap::from([("mail-5".into(), candidate)])
}

fn arrival(email_id: &str, sender: &str, subject: &str) -> NewMailMessage {
    NewMailMessage {
        email_id: email_id.into(),
        from: MailAddress {
            name: Some(sender.into()),
            address: format!("{email_id}@example.test"),
        },
        subject: subject.into(),
        received_at: "2026-11-13T10:00:00Z".into(),
        is_priority: false,
        in_main_list: true,
    }
}

#[test]
fn arrivals_from_separate_events_merge_without_duplicates_newest_first() {
    let mut target = NewMail {
        account_id: "account".into(),
        account_name: "Personal".into(),
        count: 2,
        messages: vec![
            arrival("mail-2", "Sender 2", "Message 2"),
            arrival("mail-1", "Sender 1", "Message 1"),
        ],
    };
    // A later event re-announces mail-2 and adds mail-3 (newest message first).
    let incoming = NewMail {
        count: 2,
        messages: vec![
            arrival("mail-3", "Sender 3", "Message 3"),
            arrival("mail-2", "Sender 2", "Message 2"),
        ],
        ..target.clone()
    };
    merge_arrival(&mut target, incoming);
    let ids: Vec<_> = target
        .messages
        .iter()
        .map(|m| m.email_id.as_str())
        .collect();
    // Fresh arrivals lead; the duplicate mail-2 is not added again.
    assert_eq!(ids, ["mail-3", "mail-2", "mail-1"]);
    // Three unique arrivals, each counted once (not the raw 2 + 2 = 4).
    assert_eq!(target.count, 3);
}

#[test]
fn new_mail_digest_titles_with_account_and_folds_remaining() {
    let (title, body) = super::super::new_mail_digest(&mail(), SupportedLocale::En);
    assert_eq!(title, "Personal");
    assert_eq!(body, "Sender 1: Message 1\nSender 2: Message 2\nand 3 more");
    let (title, body) = super::super::new_mail_digest(&mail(), SupportedLocale::ZhCn);
    assert_eq!(title, "Personal");
    assert!(body.contains("还有 3 封"));
}

#[test]
fn code_beyond_the_old_three_message_limit_has_its_own_notice() {
    let deliveries = plan_batch(
        &mail(),
        &NotificationSettings::default(),
        false,
        SupportedLocale::En,
        &found(),
    );
    assert_eq!(deliveries.len(), 2);
    assert_eq!(deliveries[0].shown.email_id.as_deref(), Some("mail-5"));
    assert!(
        deliveries[0]
            .shown
            .body
            .starts_with("Verification code: 001234\n")
    );
    assert!(deliveries[0].shown.title.contains("Personal"));
    assert_eq!(deliveries[0].code.as_ref().unwrap().code, "001234");
    // Ordinary arrivals fold into a two-line digest under the account title.
    assert_eq!(deliveries[1].shown.title, "Personal");
    assert!(
        deliveries[1]
            .shown
            .body
            .starts_with("Sender 1: Message 1\nSender 2: Message 2")
    );
    assert!(deliveries[1].shown.body.contains("and 2 more"));
    assert!(!deliveries[1].shown.body.contains("Sender 5"));
    assert!(deliveries[1].code.is_none());
}

#[test]
fn final_settings_and_focus_can_suppress_completed_detection() {
    let base = NotificationSettings::default();
    for settings in [
        NotificationSettings {
            enabled: false,
            ..base.clone()
        },
        NotificationSettings {
            muted_accounts: vec!["account".into()],
            ..base.clone()
        },
        NotificationSettings {
            muted_senders: vec!["s5@example.test".into()],
            ..base.clone()
        },
    ] {
        if settings.muted_senders.is_empty() {
            assert!(
                plan_batch(&mail(), &settings, false, SupportedLocale::En, &found()).is_empty()
            );
        } else {
            // Only the muted sender's code mail is omitted; the remaining 4 arrivals stay.
            let deliveries = plan_batch(&mail(), &settings, false, SupportedLocale::En, &found());
            assert_eq!(deliveries.len(), 1);
            assert!(deliveries[0].code.is_none());
            assert!(deliveries[0].shown.body.contains("and 2 more"));
        }
    }
    let all_muted = NotificationSettings {
        muted_senders: (1..=5).map(|i| format!("s{i}@example.test")).collect(),
        ..base.clone()
    };
    assert!(plan_batch(&mail(), &all_muted, false, SupportedLocale::En, &found()).is_empty());
    assert!(plan_batch(&mail(), &base, true, SupportedLocale::En, &found()).is_empty());
    let private = NotificationSettings {
        show_preview: false,
        ..base
    };
    let deliveries = plan_batch(&mail(), &private, false, SupportedLocale::En, &found());
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].shown.body, "5 new messages");
    assert!(deliveries[0].code.is_none());
    assert!(deliveries[0].shown.email_id.is_none());
}

#[test]
fn failures_and_ambiguous_results_use_one_ordinary_notification() {
    let deliveries = plan_batch(
        &mail(),
        &NotificationSettings::default(),
        false,
        SupportedLocale::En,
        &HashMap::new(),
    );
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].shown.title, "Personal");
    assert!(
        deliveries[0]
            .shown
            .body
            .starts_with("Sender 1: Message 1\nSender 2: Message 2")
    );
    assert!(deliveries[0].shown.body.contains("and 3 more"));
    assert!(deliveries[0].code.is_none());
}

#[test]
fn a_late_settings_read_cannot_restore_revoked_notification_content() {
    let mut policy = None;
    let private = NotificationSettings {
        show_preview: false,
        ..NotificationSettings::default()
    };
    apply_policy(&mut policy, 2, &private, SupportedLocale::ZhCn, false);
    apply_policy(
        &mut policy,
        1,
        &NotificationSettings::default(),
        SupportedLocale::En,
        false,
    );
    let policy = policy.unwrap();
    let deliveries = plan_batch(&mail(), &policy.settings, false, policy.locale, &found());
    assert_eq!(deliveries.len(), 1);
    assert_eq!(deliveries[0].shown.body, "5 封新邮件");
    assert!(deliveries[0].code.is_none());
}

#[test]
fn ordinary_mail_goes_native_only_when_the_window_is_hidden() {
    let settings = NotificationSettings::default();
    // Ordinary mail: bubble it while in front, announce it natively once hidden.
    let ordinary = plan_batch(
        &mail(),
        &settings,
        false,
        SupportedLocale::En,
        &HashMap::new(),
    );
    let summary = ordinary
        .iter()
        .find(|delivery| delivery.code.is_none())
        .unwrap();
    assert!(bubble_only(summary, true));
    assert!(!bubble_only(summary, false));
    // A verification code always takes the native path, in either window state.
    let mixed = plan_batch(&mail(), &settings, false, SupportedLocale::En, &found());
    let code = mixed
        .iter()
        .find(|delivery| delivery.code.is_some())
        .unwrap();
    assert!(!bubble_only(code, true));
    assert!(!bubble_only(code, false));
}

#[test]
fn mixed_and_code_only_batches_sound_once_and_use_current_language() {
    let settings = NotificationSettings {
        sound: NotificationSound::Chime,
        ..NotificationSettings::default()
    };
    let deliveries = plan_batch(&mail(), &settings, false, SupportedLocale::ZhCn, &found());
    assert!(deliveries[0].shown.body.starts_with("验证码：001234\n"));
    assert_eq!(
        deliveries[0].shown.own_sound,
        Some(NotificationSound::Chime)
    );
    assert_eq!(deliveries[1].shown.own_sound, None);
    assert_eq!(deliveries[1].shown.system_sound, None);
    let mut one = mail();
    one.messages.retain(|message| message.email_id == "mail-5");
    one.count = 1;
    assert_eq!(
        plan_batch(&one, &settings, false, SupportedLocale::En, &found()).len(),
        1
    );
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn tokens_are_opaque_bounded_expiring_and_not_recreated_after_restart() {
    let now = std::time::Instant::now();
    let mut store = ActionStore::default();
    let token = store.insert(
        "account".into(),
        "mail".into(),
        "001234".into(),
        "sender@example.test".into(),
        false,
        now,
    );
    assert!(uuid::Uuid::parse_str(&token).is_ok());
    assert!(!token.contains("001234"));
    assert_eq!(store.get(&token, now).unwrap().recognition_id, "001234");
    assert!(
        store
            .get(&token, now + super::super::CODE_ACTION_TTL)
            .is_none()
    );
    for _ in 0..130 {
        store.insert(
            "account".into(),
            "mail".into(),
            "001234".into(),
            "sender@example.test".into(),
            false,
            now,
        );
    }
    assert_eq!(store.entries.len(), 128);
    assert!(ActionStore::default().get(&token, now).is_none());
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn disabling_preview_or_muting_revokes_copy_and_consumption_is_explicit() {
    let now = std::time::Instant::now();
    for settings in [
        NotificationSettings {
            enabled: false,
            ..NotificationSettings::default()
        },
        NotificationSettings {
            show_preview: false,
            ..NotificationSettings::default()
        },
        NotificationSettings {
            muted_accounts: vec!["account".into()],
            ..NotificationSettings::default()
        },
        NotificationSettings {
            muted_senders: vec!["sender@example.test".into()],
            ..NotificationSettings::default()
        },
        NotificationSettings {
            priority_only: true,
            ..NotificationSettings::default()
        },
    ] {
        let mut store = ActionStore::default();
        let token = store.insert(
            "account".into(),
            "mail".into(),
            "001234".into(),
            "Sender@Example.test".into(),
            false,
            now,
        );
        store.retain_allowed(&settings);
        assert!(store.get(&token, now).is_none());
    }
    let mut store = ActionStore::default();
    let priority_only = NotificationSettings {
        priority_only: true,
        ..NotificationSettings::default()
    };
    let priority_token = store.insert(
        "account".into(),
        "mail".into(),
        "001234".into(),
        "vip@example.test".into(),
        true,
        now,
    );
    store.retain_allowed(&priority_only);
    assert!(store.get(&priority_token, now).is_some());
    store.retain_unblocked("VIP@Example.test");
    assert!(store.get(&priority_token, now).is_none());

    let token = store.insert(
        "account".into(),
        "mail".into(),
        "001234".into(),
        "sender@example.test".into(),
        false,
        now,
    );
    store.retain_allowed(&NotificationSettings::default());
    assert!(store.get(&token, now).is_some());
    store.remove(&token);
    assert!(store.get(&token, now).is_none());
}
