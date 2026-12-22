//! Desktop notifications with action buttons.

#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use crate::app::{Ext, Message};
use crate::bus;
use crate::model::PartStat;

pub enum Kind {
    Reminder { event_id: i64, orig_ts: i64 },
    Invite { event_id: i64 },
    Plain,
}

pub fn show(kind: Kind, summary: String, body: String) {
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.appname("Calvista").summary(&summary).body(&body).icon("calvista");
        match &kind {
            Kind::Reminder { .. } => {
                n.action("default", tr("Open"));
                n.action("open", tr("Open"));
                n.action("snooze5", tr("Snooze 5 min"));
                n.action("snooze15", tr("Snooze 15 min"));
                n.urgency(notify_rust::Urgency::Critical);
            }
            Kind::Invite { .. } => {
                n.action("default", tr("Open"));
                n.action("accept", tr("Accept"));
                n.action("tentative", tr("Maybe"));
                n.action("decline", tr("Decline"));
                n.timeout(notify_rust::Timeout::Never);
            }
            Kind::Plain => {}
        }
        let Ok(handle) = n.show() else { return };
        if matches!(kind, Kind::Plain) {
            return;
        }
        handle.wait_for_action(|action| {
            let msg = match (&kind, action) {
                (Kind::Reminder { event_id, .. } | Kind::Invite { event_id }, "default" | "open") => {
                    Some(Ext::OpenEvent(*event_id))
                }
                (Kind::Reminder { event_id, orig_ts }, "snooze5") => Some(Ext::Snooze(*event_id, *orig_ts, 5)),
                (Kind::Reminder { event_id, orig_ts }, "snooze15") => Some(Ext::Snooze(*event_id, *orig_ts, 15)),
                (Kind::Invite { event_id }, "accept") => Some(Ext::Rsvp(*event_id, PartStat::Accepted)),
                (Kind::Invite { event_id }, "tentative") => Some(Ext::Rsvp(*event_id, PartStat::Tentative)),
                (Kind::Invite { event_id }, "decline") => Some(Ext::Rsvp(*event_id, PartStat::Declined)),
                _ => None,
            };
            if let Some(m) = msg {
                bus::send(Message::Ext(m));
            }
        });
    });
}
