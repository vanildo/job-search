//! Which reminders should fire now, and the background loop that shows them as desktop notifications.
use crate::db::{Reminder, Store};
use chrono::{DateTime, Utc};

/// Reminders that are due, not finished, and not yet announced.
pub fn due(reminders: &[Reminder], now: DateTime<Utc>) -> Vec<&Reminder> {
    reminders
        .iter()
        .filter(|r| !r.done && !r.notified)
        .filter(|r| DateTime::parse_from_rfc3339(&r.due_at).is_ok_and(|d| d.with_timezone(&Utc) <= now))
        .collect()
}

pub fn notification_text(r: &Reminder) -> (String, String) {
    let title = format!("Follow up: {} at {}", r.position, r.company);
    let body = if r.note.trim().is_empty() { "Time to check in on this application.".to_string() } else { r.note.clone() };
    (title, body)
}

/// Check every 30 seconds. `show` returns true when the notification was displayed; only then is the
/// reminder marked as notified, so a failed attempt is retried.
pub fn spawn_notifier(store: Store, show: impl Fn(&str, &str) -> bool + Send + 'static) {
    std::thread::spawn(move || loop {
        if let Ok(list) = store.list_reminders(true) {
            for r in due(&list, Utc::now()) {
                let (title, body) = notification_text(r);
                if show(&title, &body) {
                    let _ = store.mark_reminder_notified(r.id);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rem(id: i64, due_at: &str, done: bool, notified: bool) -> Reminder {
        Reminder { id, application_id: 1, company: "Acme".into(), position: "Dev".into(), due_at: due_at.into(), note: String::new(), done, notified }
    }

    #[test]
    fn only_overdue_open_unannounced_reminders_are_due() {
        let now = DateTime::parse_from_rfc3339("2026-12-23T12:00:00Z").unwrap().with_timezone(&Utc);
        let list = vec![
            rem(1, "2026-12-23T11:59:59Z", false, false), // due
            rem(2, "2026-12-23T12:00:00Z", false, false), // due exactly now
            rem(3, "2026-12-23T12:00:01Z", false, false), // future
            rem(4, "2026-12-01T00:00:00Z", true, false),  // done
            rem(5, "2026-12-01T00:00:00Z", false, true),  // already announced
            rem(6, "garbage", false, false),              // unparseable is skipped, not fatal
        ];
        let ids: Vec<i64> = due(&list, now).iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![1, 2]);
    }

    #[test]
    fn text_uses_the_note_when_present() {
        let mut r = rem(1, "2026-12-23T12:00:00Z", false, false);
        assert_eq!(notification_text(&r).0, "Follow up: Dev at Acme");
        assert!(notification_text(&r).1.contains("check in"));
        r.note = "Email Ana".into();
        assert_eq!(notification_text(&r).1, "Email Ana");
    }
}
