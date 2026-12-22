pub mod caldav;
pub mod ews;
pub mod google;
pub mod graph;
pub mod oauth;

use crate::model::{Account, AccountKind, Dirty, Event, PartStat};
use crate::store::Store;
use chrono::{DateTime, Duration, Utc};
use std::sync::OnceLock;

pub fn http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("Calvista/1.0")
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("http client")
    })
}

/// Range of events cached for offline use.
pub fn window() -> (DateTime<Utc>, DateTime<Utc>) {
    let now = Utc::now();
    (now - Duration::days(400), now + Duration::days(800))
}

/// Fills `my_status` from the attendee list when the account's address is invited.
pub fn apply_my_status(ev: &mut Event, my_addr: &str) {
    if my_addr.is_empty() || ev.organizer.eq_ignore_ascii_case(my_addr) {
        return;
    }
    if let Some(a) = ev.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(my_addr)) {
        ev.my_status = Some(a.status);
    }
}

pub fn set_my_status(ev: &mut Event, my_addr: &str, status: PartStat) {
    ev.my_status = Some(status);
    for a in ev.attendees.iter_mut() {
        if a.email.eq_ignore_ascii_case(my_addr) {
            a.status = status;
        }
    }
}

/// Push local edits and pull fresh data for one account.
pub async fn sync_account(store: Store, account: Account) -> Result<(), String> {
    let r = match account.kind {
        AccountKind::Local => Ok(()),
        AccountKind::CalDav => caldav::sync(&store, &account).await,
        AccountKind::Google => google::sync(&store, &account).await,
        AccountKind::Microsoft => graph::sync(&store, &account).await,
        AccountKind::Subscription => sync_subscription(&store, &account).await,
        AccountKind::Exchange => ews::sync(&store, &account).await,
    };
    match &r {
        Ok(()) => store.set_account_status(account.id, true, None),
        Err(e) => store.set_account_status(account.id, false, Some(&e.to_string())),
    }
    r.map_err(|e| format!("{}: {}", account.name, e))
}

pub async fn sync_all(store: Store) -> Vec<String> {
    let mut errors = Vec::new();
    for acct in store.accounts() {
        if let Err(e) = sync_account(store.clone(), acct).await {
            errors.push(e);
        }
    }
    errors
}

async fn sync_subscription(store: &Store, account: &Account) -> anyhow::Result<()> {
    let url = account.url.replacen("webcal://", "https://", 1);
    let resp = http().get(&url).send().await?.error_for_status()?;
    let text = resp.text().await?;
    let events = crate::ics::parse(&text);
    let cal = store
        .calendars()
        .into_iter()
        .find(|c| c.account_id == account.id)
        .map(|c| c.id)
        .unwrap_or_else(|| store.upsert_calendar(account.id, &url, &account.name, 0x8E24AA, true));
    store.replace_remote_events(cal, events);
    Ok(())
}

/// Groups dirty rows of a calendar by series uid.
pub fn dirty_groups(store: &Store, cal: i64) -> Vec<(String, Vec<Event>)> {
    let all = store.events_for_calendar(cal);
    let mut uids: Vec<String> = all
        .iter()
        .filter(|e| e.dirty != Dirty::Clean)
        .map(|e| e.uid.clone())
        .collect();
    uids.sort();
    uids.dedup();
    uids.into_iter()
        .map(|u| {
            let rows = all.iter().filter(|e| e.uid == u).cloned().collect();
            (u, rows)
        })
        .collect()
}

/// Task problems are reported separately so they never block calendar sync.
pub fn record_task_result(store: &Store, account_id: i64, r: anyhow::Result<()>) {
    let key = format!("tasks_error_{account_id}");
    match r {
        Ok(()) => store.set_setting(&key, ""),
        Err(e) => store.set_setting(&key, &e.to_string()),
    }
}
