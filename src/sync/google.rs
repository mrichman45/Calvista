//! Google Calendar API v3.

use super::oauth::{self, GOOGLE};
use super::{apply_my_status, dirty_groups, http, window};
use crate::ics::{parse_dt_value, parse_prop};
use crate::model::{utc_midnight, Account, Attendee, Dirty, Event, PartStat};
use crate::store::Store;
use anyhow::{bail, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{json, Value};

const API: &str = "https://www.googleapis.com/calendar/v3";

const EVENT_COLORS: [u32; 11] = [
    0x7986cb, 0x33b679, 0x8e24aa, 0xe67c73, 0xf6bf26, 0xf4511e, 0x039be5, 0x616161, 0x3f51b5, 0x0b8043, 0xd50000,
];

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub async fn access_token(store: &Store, account: &Account) -> Result<String> {
    let rt = crate::secrets::get(store, account.id).unwrap_or_default();
    if rt.is_empty() {
        bail!("not signed in; press Sign in again in Settings → Accounts");
    }
    let t = oauth::refresh(&GOOGLE, &account.client_id, &account.client_secret, &rt).await?;
    if let Some(new_rt) = t.refresh_token {
        crate::secrets::set(store, account.id, &new_rt);
    }
    Ok(t.access_token)
}

async fn get(token: &str, url: &str) -> Result<Value> {
    let r = http().get(url).bearer_auth(token).send().await?;
    let s = r.status();
    let body = r.text().await?;
    if !s.is_success() {
        bail!("Google API error {s}: {}", body.chars().take(300).collect::<String>());
    }
    Ok(serde_json::from_str(&body)?)
}

/// After sign-in: returns the account's e-mail (the primary calendar id).
pub async fn account_email(token: &str) -> Result<String> {
    let v = get(token, &format!("{API}/calendars/primary")).await?;
    Ok(v["id"].as_str().unwrap_or("Google").to_string())
}

fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
}

fn parse_time(v: &Value) -> Option<(DateTime<Utc>, bool, String)> {
    if let Some(d) = v["date"].as_str() {
        let d = NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()?;
        return Some((utc_midnight(d), true, String::new()));
    }
    let dt = DateTime::parse_from_rfc3339(v["dateTime"].as_str()?).ok()?;
    Some((dt.with_timezone(&Utc), false, v["timeZone"].as_str().unwrap_or("").to_string()))
}

fn status_from(s: &str) -> PartStat {
    match s {
        "accepted" => PartStat::Accepted,
        "declined" => PartStat::Declined,
        "tentative" => PartStat::Tentative,
        _ => PartStat::NeedsAction,
    }
}
fn status_to(s: PartStat) -> &'static str {
    match s {
        PartStat::Accepted => "accepted",
        PartStat::Declined => "declined",
        PartStat::Tentative => "tentative",
        PartStat::NeedsAction => "needsAction",
    }
}

fn from_google(v: &Value) -> Option<Event> {
    let (start, all_day, tz) = match parse_time(&v["start"]) {
        Some(t) => t,
        None => {
            // Cancelled instance of a series: only originalStartTime is present.
            let (o, ad, tz) = parse_time(&v["originalStartTime"])?;
            (o, ad, tz)
        }
    };
    let end = parse_time(&v["end"]).map(|t| t.0).unwrap_or(start);
    let mut ev = Event::new(0, start, end);
    ev.all_day = all_day;
    ev.tzid = tz;
    ev.remote_id = v["id"].as_str()?.to_string();
    ev.uid = v["iCalUID"].as_str().unwrap_or(&ev.remote_id).to_string();
    ev.etag = v["etag"].as_str().unwrap_or("").to_string();
    ev.summary = v["summary"].as_str().unwrap_or("").to_string();
    ev.location = v["location"].as_str().unwrap_or("").to_string();
    ev.description = v["description"].as_str().unwrap_or("").to_string();
    ev.cancelled = v["status"].as_str() == Some("cancelled");
    ev.series_id = v["recurringEventId"].as_str().unwrap_or("").to_string();
    if !ev.series_id.is_empty() {
        ev.recurrence_id = parse_time(&v["originalStartTime"]).map(|t| t.0);
    }
    if let Some(rec) = v["recurrence"].as_array() {
        for line in rec.iter().filter_map(|l| l.as_str()) {
            if let Some(r) = line.strip_prefix("RRULE:") {
                ev.rrule = r.to_string();
            } else if let Some(p) = parse_prop(line) {
                if p.name == "EXDATE" {
                    let is_date = p.param("VALUE") == Some("DATE");
                    for x in p.value.split(',') {
                        if let Some((d, _, _)) = parse_dt_value(x, p.param("TZID"), is_date) {
                            ev.exdates.push(d);
                        }
                    }
                }
            }
        }
    }
    ev.organizer = v["organizer"]["email"].as_str().unwrap_or("").to_string();
    if let Some(atts) = v["attendees"].as_array() {
        for a in atts {
            let st = status_from(a["responseStatus"].as_str().unwrap_or(""));
            if a["self"].as_bool() == Some(true) && a["organizer"].as_bool() != Some(true) {
                ev.my_status = Some(st);
            }
            ev.attendees.push(Attendee {
                email: a["email"].as_str().unwrap_or("").to_string(),
                name: a["displayName"].as_str().unwrap_or("").to_string(),
                status: st,
            });
        }
    }
    if let Some(ov) = v["reminders"]["overrides"].as_array() {
        ev.reminders = ov.iter().filter_map(|o| o["minutes"].as_i64()).collect();
    }
    ev.meeting_url = v["hangoutLink"]
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| {
            v["conferenceData"]["entryPoints"].as_array().and_then(|eps| {
                eps.iter()
                    .find(|e| e["entryPointType"].as_str() == Some("video"))
                    .and_then(|e| e["uri"].as_str())
                    .map(|s| s.to_string())
            })
        })
        .unwrap_or_default();
    if let Some(c) = v["colorId"].as_str().and_then(|c| c.parse::<usize>().ok()) {
        ev.color = EVENT_COLORS.get(c.wrapping_sub(1)).copied();
    }
    Some(ev)
}

fn time_json(dt: DateTime<Utc>, all_day: bool, tzid: &str) -> Value {
    if all_day {
        json!({ "date": dt.format("%Y-%m-%d").to_string() })
    } else {
        let tz = if tzid.is_empty() { crate::model::local_tz_name() } else { tzid.to_string() };
        json!({ "dateTime": dt.to_rfc3339(), "timeZone": tz })
    }
}

fn to_google(ev: &Event) -> Value {
    let mut v = json!({
        "summary": ev.summary,
        "location": ev.location,
        "description": ev.description,
        "start": time_json(ev.start, ev.all_day, &ev.tzid),
        "end": time_json(ev.end, ev.all_day, &ev.tzid),
        "reminders": {
            "useDefault": false,
            "overrides": ev.reminders.iter().map(|m| json!({"method": "popup", "minutes": m})).collect::<Vec<_>>()
        },
        "attendees": ev.attendees.iter().map(|a| {
            let mut o = json!({"email": a.email, "responseStatus": status_to(a.status)});
            if !a.name.is_empty() { o["displayName"] = json!(a.name); }
            o
        }).collect::<Vec<_>>(),
    });
    if ev.recurrence_id.is_none() && !ev.rrule.is_empty() {
        let mut rec = vec![format!("RRULE:{}", ev.rrule.trim_start_matches("RRULE:"))];
        for x in &ev.exdates {
            rec.push(crate::ics::fmt_dt("EXDATE", *x, ev.all_day, &ev.tzid));
        }
        v["recurrence"] = json!(rec);
    }
    if ev.cancelled {
        v["status"] = json!("cancelled");
    }
    if let Some(c) = ev.color {
        v["colorId"] = json!(nearest_color(c).to_string());
    }
    if ev.add_meeting && ev.meeting_url.is_empty() {
        v["conferenceData"] = json!({
            "createRequest": {
                "requestId": uuid::Uuid::new_v4().to_string(),
                "conferenceSolutionKey": { "type": "hangoutsMeet" }
            }
        });
    }
    v
}

/// Google events only offer 11 colors; pick the closest one.
fn nearest_color(c: u32) -> usize {
    let ch = |x: u32, s: u32| ((x >> s) & 0xFF) as i64;
    let dist = |a: u32, b: u32| {
        let (dr, dg, db) = (ch(a, 16) - ch(b, 16), ch(a, 8) - ch(b, 8), ch(a, 0) - ch(b, 0));
        2 * dr * dr + 4 * dg * dg + 3 * db * db
    };
    EVENT_COLORS
        .iter()
        .enumerate()
        .min_by_key(|(_, g)| dist(c, **g))
        .map(|(i, _)| i + 1)
        .unwrap_or(1)
}

fn instance_id(master: &str, orig: DateTime<Utc>, all_day: bool) -> String {
    if all_day {
        format!("{master}_{}", orig.format("%Y%m%d"))
    } else {
        format!("{master}_{}", orig.format("%Y%m%dT%H%M%SZ"))
    }
}

async fn send(token: &str, method: reqwest::Method, url: &str, body: Option<&Value>) -> Result<Option<Value>> {
    let mut req = http().request(method, url).bearer_auth(token);
    if let Some(b) = body {
        req = req.json(b);
    }
    let r = req.send().await?;
    let s = r.status();
    let text = r.text().await.unwrap_or_default();
    if s.as_u16() == 404 || s.as_u16() == 410 {
        return Ok(None);
    }
    if !s.is_success() {
        bail!("Google API error {s}: {}", text.chars().take(300).collect::<String>());
    }
    Ok(serde_json::from_str(&text).ok())
}

pub async fn sync(store: &Store, account: &Account) -> Result<()> {
    let token = access_token(store, account).await?;
    let mut url = format!("{API}/users/me/calendarList?maxResults=250");
    let mut keep = Vec::new();
    loop {
        let v = get(&token, &url).await?;
        for c in v["items"].as_array().cloned().unwrap_or_default() {
            let id = c["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                continue;
            }
            let name = c["summaryOverride"].as_str().or(c["summary"].as_str()).unwrap_or(&id).to_string();
            let color = c["backgroundColor"].as_str().and_then(parse_hex).unwrap_or(0x039be5);
            let ro = !matches!(c["accessRole"].as_str(), Some("owner") | Some("writer"));
            store.upsert_calendar(account.id, &id, &name, color, ro);
            keep.push(id);
        }
        match v["nextPageToken"].as_str() {
            Some(t) => url = format!("{API}/users/me/calendarList?maxResults=250&pageToken={}", enc(t)),
            None => break,
        }
    }
    store.prune_calendars(account.id, &keep);

    for cal in store.calendars().into_iter().filter(|c| c.account_id == account.id) {
        let base = format!("{API}/calendars/{}/events", enc(&cal.remote_id));
        if !cal.read_only {
            push(store, &token, cal.id, &base).await?;
        }
        // Fast path: ask only for what changed since the last sync.
        if let Some(sync_token) = store.sync_token(cal.id) {
            match incremental(store, account, &token, cal.id, &base, &sync_token).await {
                Ok(()) => continue,
                Err(e) if e.to_string().contains("410") => store.set_sync_token(cal.id, None),
                Err(e) => return Err(e),
            }
        }
        full_fetch(store, account, &token, cal.id, &base).await?;
    }
    let r = sync_tasks(store, account, &token).await;
    super::record_task_result(store, account.id, r);
    Ok(())
}

const TASKS: &str = "https://tasks.googleapis.com/tasks/v1";

fn task_json(t: &crate::model::Task) -> Value {
    json!({
        "title": t.title,
        "notes": t.notes,
        "status": if t.done { "completed" } else { "needsAction" },
        "due": t.due.map(|d| format!("{}T00:00:00.000Z", d.format("%Y-%m-%d"))),
    })
}

async fn sync_tasks(store: &Store, account: &Account, token: &str) -> Result<()> {
    use reqwest::Method;
    let lists = match get(token, &format!("{TASKS}/users/@me/lists?maxResults=100")).await {
        Ok(v) => v,
        Err(e) => {
            let m = e.to_string();
            if m.contains("insufficient") || m.contains("PERMISSION_DENIED") || m.contains("403") {
                bail!("To use Google Tasks: enable the Google Tasks API in your Google Cloud project, then press Sign in again in Settings → Accounts.");
            }
            return Err(e);
        }
    };
    let mut keep = Vec::new();
    for l in lists["items"].as_array().cloned().unwrap_or_default() {
        let Some(lid) = l["id"].as_str() else { continue };
        keep.push(lid.to_string());
        let list_id = store.upsert_task_list(account.id, lid, l["title"].as_str().unwrap_or("Tasks"));
        let base = format!("{TASKS}/lists/{}/tasks", enc(lid));
        for t in store.tasks().into_iter().filter(|t| t.list_id == list_id && t.dirty != Dirty::Clean) {
            if t.dirty == Dirty::Deleted {
                if !t.remote_id.is_empty() {
                    send(token, Method::DELETE, &format!("{base}/{}", enc(&t.remote_id)), None).await?;
                }
                store.delete_task_row(t.id);
                continue;
            }
            let res = if t.remote_id.is_empty() {
                send(token, Method::POST, &base, Some(&task_json(&t))).await?
            } else {
                send(token, Method::PATCH, &format!("{base}/{}", enc(&t.remote_id)), Some(&task_json(&t))).await?
            };
            let mut done = t.clone();
            if let Some(v) = res {
                done.remote_id = v["id"].as_str().unwrap_or(&t.remote_id).to_string();
            }
            done.dirty = Dirty::Clean;
            store.save_task(&done);
        }
        let mut fresh = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut u = format!("{base}?showCompleted=true&showHidden=true&maxResults=100");
            if let Some(p) = &page {
                u.push_str(&format!("&pageToken={}", enc(p)));
            }
            let v = get(token, &u).await?;
            for it in v["items"].as_array().cloned().unwrap_or_default() {
                if it["deleted"].as_bool() == Some(true) {
                    continue;
                }
                let mut t = crate::model::Task::new(list_id, it["title"].as_str().unwrap_or(""));
                t.remote_id = it["id"].as_str().unwrap_or("").to_string();
                t.etag = it["etag"].as_str().unwrap_or("").to_string();
                t.notes = it["notes"].as_str().unwrap_or("").to_string();
                t.done = it["status"].as_str() == Some("completed");
                t.due = it["due"].as_str().and_then(|d| NaiveDate::parse_from_str(&d[..10.min(d.len())], "%Y-%m-%d").ok());
                t.completed = it["completed"]
                    .as_str()
                    .and_then(|c| DateTime::parse_from_rfc3339(c).ok())
                    .map(|c| c.with_timezone(&Utc));
                fresh.push(t);
            }
            match v["nextPageToken"].as_str() {
                Some(p) => page = Some(p.to_string()),
                None => break,
            }
        }
        store.replace_tasks(list_id, fresh);
    }
    store.prune_task_lists(account.id, &keep);
    Ok(())
}

async fn full_fetch(store: &Store, account: &Account, token: &str, cal_id: i64, base: &str) -> Result<()> {
    let (from, _to) = window();
    let mut fresh = Vec::new();
    let mut page: Option<String> = None;
    let mut next_sync: Option<String> = None;
    loop {
        // No timeMax, so Google hands back a sync token for later quick checks.
        let mut u = format!("{base}?maxResults=2500&showDeleted=true&timeMin={}", enc(&from.to_rfc3339()));
        if let Some(p) = &page {
            u.push_str(&format!("&pageToken={}", enc(p)));
        }
        let v = get(token, &u).await?;
        for item in v["items"].as_array().cloned().unwrap_or_default() {
            if let Some(mut e) = from_google(&item) {
                if e.cancelled && e.series_id.is_empty() {
                    continue;
                }
                apply_my_status(&mut e, &account.name);
                fresh.push(e);
            }
        }
        if let Some(t) = v["nextSyncToken"].as_str() {
            next_sync = Some(t.to_string());
        }
        match v["nextPageToken"].as_str() {
            Some(p) => page = Some(p.to_string()),
            None => break,
        }
    }
    store.replace_remote_events(cal_id, fresh);
    store.set_sync_token(cal_id, next_sync.as_deref());
    Ok(())
}

async fn incremental(store: &Store, account: &Account, token: &str, cal_id: i64, base: &str, sync_token: &str) -> Result<()> {
    let mut page: Option<String> = None;
    let mut next_sync: Option<String> = None;
    let mut changes = Vec::new();
    loop {
        let mut u = format!("{base}?maxResults=2500&showDeleted=true&syncToken={}", enc(sync_token));
        if let Some(p) = &page {
            u.push_str(&format!("&pageToken={}", enc(p)));
        }
        let v = get(token, &u).await?;
        changes.extend(v["items"].as_array().cloned().unwrap_or_default());
        if let Some(t) = v["nextSyncToken"].as_str() {
            next_sync = Some(t.to_string());
        }
        match v["nextPageToken"].as_str() {
            Some(p) => page = Some(p.to_string()),
            None => break,
        }
    }
    for item in changes {
        let id = item["id"].as_str().unwrap_or("").to_string();
        let cancelled = item["status"].as_str() == Some("cancelled");
        if cancelled && item["recurringEventId"].as_str().is_none() {
            store.delete_remote_event(cal_id, &id);
            continue;
        }
        if let Some(mut e) = from_google(&item) {
            apply_my_status(&mut e, &account.name);
            store.upsert_remote_event(cal_id, e);
        }
    }
    store.set_sync_token(cal_id, next_sync.as_deref());
    Ok(())
}

async fn push(store: &Store, token: &str, cal_id: i64, base: &str) -> Result<()> {
    use reqwest::Method;
    for (_uid, rows) in dirty_groups(store, cal_id) {
        let master_remote = rows
            .iter()
            .find(|e| e.recurrence_id.is_none())
            .map(|e| e.remote_id.clone())
            .unwrap_or_default();
        for e in rows.iter().filter(|e| e.dirty != Dirty::Clean) {
            let target = if e.recurrence_id.is_some() && e.remote_id.is_empty() {
                let series = if e.series_id.is_empty() { &master_remote } else { &e.series_id };
                if series.is_empty() {
                    continue; // master not uploaded yet; next sync
                }
                instance_id(series, e.recurrence_id.unwrap(), e.all_day)
            } else {
                e.remote_id.clone()
            };
            match e.dirty {
                Dirty::Deleted => {
                    if !target.is_empty() {
                        send(token, Method::DELETE, &format!("{base}/{}?sendUpdates=all", enc(&target)), None).await?;
                    }
                    store.delete_event_row(e.id);
                }
                Dirty::Modified => {
                    let body = to_google(e);
                    let conf = if e.add_meeting { "&conferenceDataVersion=1" } else { "" };
                    let res = if target.is_empty() {
                        send(token, Method::POST, &format!("{base}?sendUpdates=all{conf}"), Some(&body)).await?
                    } else {
                        send(token, Method::PUT, &format!("{base}/{}?sendUpdates=all{conf}", enc(&target)), Some(&body)).await?
                    };
                    let (rid, etag) = res
                        .map(|v| {
                            (
                                v["id"].as_str().unwrap_or(&target).to_string(),
                                v["etag"].as_str().unwrap_or("").to_string(),
                            )
                        })
                        .unwrap_or((target.clone(), String::new()));
                    store.mark_clean(e.id, &rid, &etag);
                }
                Dirty::Clean => {}
            }
        }
    }
    Ok(())
}

/// Sends the user's reply to an invitation right away.
pub async fn rsvp(store: &Store, account: &Account, cal_remote: &str, ev: &Event, status: PartStat) -> Result<()> {
    let token = access_token(store, account).await?;
    let atts: Vec<Value> = ev
        .attendees
        .iter()
        .map(|a| {
            let st = if a.email.eq_ignore_ascii_case(&account.name) { status } else { a.status };
            json!({"email": a.email, "responseStatus": status_to(st)})
        })
        .collect();
    let target = if ev.remote_id.is_empty() {
        instance_id(&ev.series_id, ev.recurrence_id.unwrap_or(ev.start), ev.all_day)
    } else {
        ev.remote_id.clone()
    };
    send(
        &token,
        reqwest::Method::PATCH,
        &format!("{API}/calendars/{}/events/{}?sendUpdates=all", enc(cal_remote), enc(&target)),
        Some(&json!({ "attendees": atts })),
    )
    .await?;
    Ok(())
}


// ---------------------------------------------------------------- calendars

pub async fn create_calendar(store: &Store, account: &Account, name: &str) -> Result<()> {
    let token = access_token(store, account).await?;
    let tz = crate::model::local_tz_name();
    send(&token, reqwest::Method::POST, &format!("{API}/calendars"), Some(&json!({"summary": name, "timeZone": tz}))).await?;
    Ok(())
}

pub async fn rename_calendar(store: &Store, account: &Account, id: &str, name: &str) -> Result<()> {
    let token = access_token(store, account).await?;
    // Owned calendars are renamed for everyone; others just get a personal name.
    let r = send(&token, reqwest::Method::PATCH, &format!("{API}/calendars/{}", enc(id)), Some(&json!({"summary": name}))).await;
    if r.is_err() {
        send(
            &token,
            reqwest::Method::PATCH,
            &format!("{API}/users/me/calendarList/{}", enc(id)),
            Some(&json!({"summaryOverride": name})),
        )
        .await?;
    }
    Ok(())
}

pub async fn delete_calendar(store: &Store, account: &Account, id: &str, owned: bool) -> Result<()> {
    let token = access_token(store, account).await?;
    if id == account.name {
        bail!("Google doesn't allow deleting your main calendar");
    }
    if owned && send(&token, reqwest::Method::DELETE, &format!("{API}/calendars/{}", enc(id)), None).await.is_ok() {
        return Ok(());
    }
    // Not ours (shared or subscribed): just remove it from the list.
    send(&token, reqwest::Method::DELETE, &format!("{API}/users/me/calendarList/{}", enc(id)), None).await?;
    Ok(())
}

/// Busy periods for each address between `from` and `to`.
pub async fn free_busy(
    store: &Store,
    account: &Account,
    emails: &[String],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<(String, std::result::Result<Vec<(DateTime<Utc>, DateTime<Utc>)>, String>)>> {
    let token = access_token(store, account).await?;
    let body = json!({
        "timeMin": from.to_rfc3339(),
        "timeMax": to.to_rfc3339(),
        "items": emails.iter().map(|e| json!({"id": e})).collect::<Vec<_>>(),
    });
    let v = send(&token, reqwest::Method::POST, &format!("{API}/freeBusy"), Some(&body))
        .await?
        .unwrap_or_default();
    let mut out = Vec::new();
    for e in emails {
        let c = &v["calendars"][e];
        if let Some(errs) = c["errors"].as_array().filter(|a| !a.is_empty()) {
            let reason = errs[0]["reason"].as_str().unwrap_or("unavailable");
            let msg = if reason == "notFound" { "calendar not shared".to_string() } else { reason.to_string() };
            out.push((e.clone(), Err(msg)));
            continue;
        }
        let busy = c["busy"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| {
                        let s = DateTime::parse_from_rfc3339(b["start"].as_str()?).ok()?.with_timezone(&Utc);
                        let en = DateTime::parse_from_rfc3339(b["end"].as_str()?).ok()?.with_timezone(&Utc);
                        Some((s, en))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push((e.clone(), Ok(busy)));
    }
    Ok(out)
}
