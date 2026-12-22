//! Microsoft Graph: Outlook.com, Microsoft 365 and Exchange Online.
//!
//! Events are fetched through `calendarView`, which returns each occurrence
//! of a series as its own item (with `seriesMasterId`).

use super::oauth::{self, MICROSOFT};
use super::{dirty_groups, http, window};
use crate::model::{utc_midnight, Account, Attendee, Dirty, Event, PartStat};
use crate::store::Store;
use anyhow::{bail, Result};
use chrono::{DateTime, Datelike, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Value};

const API: &str = "https://graph.microsoft.com/v1.0";

fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub async fn access_token(store: &Store, account: &Account) -> Result<String> {
    let rt = crate::secrets::get(store, account.id).unwrap_or_default();
    if rt.is_empty() {
        bail!("not signed in; press Sign in again in Settings → Accounts");
    }
    let t = oauth::refresh(&MICROSOFT, &account.client_id, "", &rt).await?;
    if let Some(new_rt) = t.refresh_token {
        crate::secrets::set(store, account.id, &new_rt);
    }
    Ok(t.access_token)
}

async fn call(token: &str, method: reqwest::Method, url: &str, body: Option<&Value>) -> Result<Option<Value>> {
    let mut req = http()
        .request(method, url)
        .bearer_auth(token)
        .header("Prefer", "outlook.timezone=\"UTC\", outlook.body-content-type=\"text\"");
    if let Some(b) = body {
        req = req.json(b);
    }
    let r = req.send().await?;
    let s = r.status();
    let text = r.text().await.unwrap_or_default();
    if s.as_u16() == 404 {
        return Ok(None);
    }
    if !s.is_success() {
        bail!("Microsoft API error {s}: {}", text.chars().take(300).collect::<String>());
    }
    Ok(serde_json::from_str(&text).ok())
}

pub async fn account_email(token: &str) -> Result<String> {
    let v = call(token, reqwest::Method::GET, &format!("{API}/me"), None)
        .await?
        .unwrap_or_default();
    Ok(v["mail"]
        .as_str()
        .or(v["userPrincipalName"].as_str())
        .unwrap_or("Microsoft")
        .to_string())
}

fn named_color(c: &str) -> u32 {
    match c {
        "lightBlue" => 0x4FC3F7,
        "lightGreen" => 0x81C784,
        "lightOrange" => 0xFFB74D,
        "lightGray" => 0xBDBDBD,
        "lightYellow" => 0xFFF176,
        "lightTeal" => 0x4DB6AC,
        "lightPink" => 0xF06292,
        "lightBrown" => 0xA1887F,
        "lightRed" => 0xE57373,
        _ => 0x0078D4,
    }
}

fn parse_dt(v: &Value) -> Option<DateTime<Utc>> {
    let s = v["dateTime"].as_str()?;
    let s = s.trim_end_matches('Z');
    let ndt = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    Some(Utc.from_utc_datetime(&ndt))
}

fn status_from(s: &str) -> Option<PartStat> {
    match s {
        "accepted" => Some(PartStat::Accepted),
        "declined" => Some(PartStat::Declined),
        "tentativelyAccepted" => Some(PartStat::Tentative),
        "notResponded" | "none" => Some(PartStat::NeedsAction),
        _ => None,
    }
}

fn from_graph(v: &Value) -> Option<Event> {
    let mut start = parse_dt(&v["start"])?;
    let mut end = parse_dt(&v["end"]).unwrap_or(start);
    let all_day = v["isAllDay"].as_bool().unwrap_or(false);
    if all_day {
        start = utc_midnight(start.date_naive());
        end = utc_midnight(end.date_naive());
    }
    let mut ev = Event::new(0, start, end);
    ev.all_day = all_day;
    ev.remote_id = v["id"].as_str()?.to_string();
    ev.uid = v["iCalUId"].as_str().unwrap_or(&ev.remote_id).to_string();
    // Each instance is its own row; keep uids distinct so they never collide.
    ev.uid = format!("{}#{}", ev.uid, ev.remote_id);
    ev.etag = v["changeKey"].as_str().unwrap_or("").to_string();
    ev.summary = v["subject"].as_str().unwrap_or("").to_string();
    ev.location = v["location"]["displayName"].as_str().unwrap_or("").to_string();
    ev.description = v["body"]["content"].as_str().unwrap_or("").trim().to_string();
    ev.cancelled = v["isCancelled"].as_bool().unwrap_or(false);
    ev.series_id = v["seriesMasterId"].as_str().unwrap_or("").to_string();
    ev.organizer = v["organizer"]["emailAddress"]["address"].as_str().unwrap_or("").to_string();
    if let Some(atts) = v["attendees"].as_array() {
        for a in atts {
            ev.attendees.push(Attendee {
                email: a["emailAddress"]["address"].as_str().unwrap_or("").to_string(),
                name: a["emailAddress"]["name"].as_str().unwrap_or("").to_string(),
                status: status_from(a["status"]["response"].as_str().unwrap_or("")).unwrap_or(PartStat::NeedsAction),
            });
        }
    }
    if v["isOrganizer"].as_bool() == Some(false) {
        ev.my_status = status_from(v["responseStatus"]["response"].as_str().unwrap_or(""));
    }
    ev.meeting_url = v["onlineMeeting"]["joinUrl"]
        .as_str()
        .or(v["onlineMeetingUrl"].as_str())
        .unwrap_or("")
        .to_string();
    if v["isReminderOn"].as_bool() == Some(true) {
        if let Some(m) = v["reminderMinutesBeforeStart"].as_i64() {
            ev.reminders = vec![m];
        }
    }
    Some(ev)
}

/// Converts the RRULE subset produced by the editor to a Graph recurrence.
fn recurrence(ev: &Event) -> Option<Value> {
    if ev.rrule.is_empty() {
        return None;
    }
    let mut freq = "";
    let mut interval = 1i64;
    let mut byday: Vec<String> = vec![];
    let mut count: Option<i64> = None;
    let mut until: Option<String> = None;
    for part in ev.rrule.trim_start_matches("RRULE:").split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "FREQ" => freq = match v {
                "DAILY" => "daily",
                "WEEKLY" => "weekly",
                "MONTHLY" => "absoluteMonthly",
                "YEARLY" => "absoluteYearly",
                _ => "",
            },
            "INTERVAL" => interval = v.parse().unwrap_or(1),
            "BYDAY" => byday = v.split(',').map(|s| s.to_string()).collect(),
            "COUNT" => count = v.parse().ok(),
            "UNTIL" => until = Some(v[..8.min(v.len())].to_string()),
            _ => {}
        }
    }
    if freq.is_empty() {
        return None;
    }
    let day_name = |d: &str| -> &'static str {
        match &d[d.len().saturating_sub(2)..] {
            "MO" => "monday",
            "TU" => "tuesday",
            "WE" => "wednesday",
            "TH" => "thursday",
            "FR" => "friday",
            "SA" => "saturday",
            _ => "sunday",
        }
    };
    let local = ev.start.with_timezone(&chrono::Local);
    let mut pattern = json!({ "type": freq, "interval": interval });
    if freq == "weekly" || (freq == "daily" && !byday.is_empty()) {
        pattern["type"] = json!("weekly");
        let days: Vec<&str> = if byday.is_empty() {
            vec![day_name(&local.format("%a").to_string().to_uppercase()[..2])]
        } else {
            byday.iter().map(|d| day_name(d)).collect()
        };
        pattern["daysOfWeek"] = json!(days);
    }
    if freq == "absoluteMonthly" || freq == "absoluteYearly" {
        pattern["dayOfMonth"] = json!(local.day());
    }
    if freq == "absoluteYearly" {
        pattern["month"] = json!(local.month());
    }
    let start_date = local.format("%Y-%m-%d").to_string();
    let range = if let Some(c) = count {
        json!({"type": "numbered", "startDate": start_date, "numberOfOccurrences": c})
    } else if let Some(u) = until {
        let d = format!("{}-{}-{}", &u[0..4], &u[4..6], &u[6..8]);
        json!({"type": "endDate", "startDate": start_date, "endDate": d})
    } else {
        json!({"type": "noEnd", "startDate": start_date})
    };
    Some(json!({ "pattern": pattern, "range": range }))
}

fn to_graph(ev: &Event, include_times: bool) -> Value {
    let mut v = json!({
        "subject": ev.summary,
        "body": { "contentType": "text", "content": ev.description },
        "location": { "displayName": ev.location },
        "isReminderOn": !ev.reminders.is_empty(),
        "reminderMinutesBeforeStart": ev.reminders.first().copied().unwrap_or(15),
        "attendees": ev.attendees.iter().map(|a| json!({
            "emailAddress": {"address": a.email, "name": if a.name.is_empty() { &a.email } else { &a.name }},
            "type": "required"
        })).collect::<Vec<_>>(),
    });
    if ev.add_meeting && ev.meeting_url.is_empty() {
        v["isOnlineMeeting"] = json!(true);
    }
    if include_times {
        let fmt = |d: DateTime<Utc>| {
            if ev.all_day {
                d.format("%Y-%m-%dT00:00:00").to_string()
            } else {
                d.format("%Y-%m-%dT%H:%M:%S").to_string()
            }
        };
        let tz = if ev.all_day { crate::model::local_tz_name() } else { "UTC".to_string() };
        v["isAllDay"] = json!(ev.all_day);
        v["start"] = json!({ "dateTime": fmt(ev.start), "timeZone": tz });
        v["end"] = json!({ "dateTime": fmt(ev.end), "timeZone": tz });
    }
    v
}

pub async fn sync(store: &Store, account: &Account) -> Result<()> {
    use reqwest::Method;
    let token = access_token(store, account).await?;
    let v = call(&token, Method::GET, &format!("{API}/me/calendars?$top=100"), None)
        .await?
        .unwrap_or_default();
    let mut keep = Vec::new();
    for c in v["value"].as_array().cloned().unwrap_or_default() {
        let id = c["id"].as_str().unwrap_or("").to_string();
        let name = c["name"].as_str().unwrap_or("Calendar").to_string();
        let color = c["hexColor"]
            .as_str()
            .filter(|s| !s.is_empty())
            .and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok())
            .unwrap_or_else(|| named_color(c["color"].as_str().unwrap_or("")));
        let ro = !c["canEdit"].as_bool().unwrap_or(true);
        store.upsert_calendar(account.id, &id, &name, color, ro);
        keep.push(id);
    }
    store.prune_calendars(account.id, &keep);

    for cal in store.calendars().into_iter().filter(|c| c.account_id == account.id) {
        if !cal.read_only {
            push(store, &token, cal.id, &cal.remote_id).await?;
        }
        // Fast path: Outlook's delta link returns only what changed. The
        // window is fixed when the link is made, so start over once a day.
        if let Some(saved) = store.sync_token(cal.id) {
            if let Some((made, link)) = saved.split_once('|') {
                let fresh_enough = made.parse::<i64>().map(|t| Utc::now().timestamp() - t < 86400).unwrap_or(false);
                if fresh_enough {
                    match delta(store, &token, cal.id, link, false).await {
                        Ok(Some(next)) => {
                            store.set_sync_token(cal.id, Some(&format!("{made}|{next}")));
                            continue;
                        }
                        Ok(None) => {}
                        Err(e) if e.to_string().contains("410") || e.to_string().contains("syncState") => {}
                        Err(e) => return Err(e),
                    }
                }
            }
        }
        let (from, to) = window();
        let first = format!(
            "{API}/me/calendars/{}/calendarView/delta?startDateTime={}&endDateTime={}",
            enc(&cal.remote_id),
            enc(&from.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            enc(&to.format("%Y-%m-%dT%H:%M:%SZ").to_string())
        );
        let next = delta(store, &token, cal.id, &first, true).await?;
        store.set_sync_token(cal.id, next.map(|n| format!("{}|{}", Utc::now().timestamp(), n)).as_deref());
    }
    let r = sync_tasks(store, account).await;
    super::record_task_result(store, account.id, r);
    Ok(())
}

fn todo_json(t: &crate::model::Task) -> Value {
    json!({
        "title": t.title,
        "body": { "content": t.notes, "contentType": "text" },
        "status": if t.done { "completed" } else { "notStarted" },
        "dueDateTime": t.due.map(|d| json!({"dateTime": format!("{}T00:00:00", d.format("%Y-%m-%d")), "timeZone": "UTC"})),
    })
}

/// Microsoft To Do. Needs the Tasks.ReadWrite permission (accounts added
/// before version 1.2 must be signed in again).
async fn sync_tasks(store: &Store, account: &Account) -> Result<()> {
    use reqwest::Method;
    let rt = crate::secrets::get(store, account.id).unwrap_or_default();
    let tok = oauth::refresh_with_scope(&MICROSOFT, &account.client_id, "", &rt, "offline_access Tasks.ReadWrite")
        .await
        .map_err(|_| anyhow::anyhow!("To use Microsoft To Do: add the Tasks.ReadWrite permission to your app registration, then press Sign in again in Settings → Accounts."))?;
    if let Some(new_rt) = tok.refresh_token {
        crate::secrets::set(store, account.id, &new_rt);
    }
    let token = tok.access_token;
    let lists = call(&token, Method::GET, &format!("{API}/me/todo/lists"), None).await?.unwrap_or_default();
    let mut keep = Vec::new();
    for l in lists["value"].as_array().cloned().unwrap_or_default() {
        let Some(lid) = l["id"].as_str() else { continue };
        keep.push(lid.to_string());
        let list_id = store.upsert_task_list(account.id, lid, l["displayName"].as_str().unwrap_or("Tasks"));
        let base = format!("{API}/me/todo/lists/{}/tasks", enc(lid));
        for t in store.tasks().into_iter().filter(|t| t.list_id == list_id && t.dirty != Dirty::Clean) {
            if t.dirty == Dirty::Deleted {
                if !t.remote_id.is_empty() {
                    call(&token, Method::DELETE, &format!("{base}/{}", enc(&t.remote_id)), None).await?;
                }
                store.delete_task_row(t.id);
                continue;
            }
            let res = if t.remote_id.is_empty() {
                call(&token, Method::POST, &base, Some(&todo_json(&t))).await?
            } else {
                call(&token, Method::PATCH, &format!("{base}/{}", enc(&t.remote_id)), Some(&todo_json(&t))).await?
            };
            let mut done = t.clone();
            if let Some(v) = res {
                done.remote_id = v["id"].as_str().unwrap_or(&t.remote_id).to_string();
            }
            done.dirty = Dirty::Clean;
            store.save_task(&done);
        }
        let mut fresh = Vec::new();
        let mut url = format!("{base}?$top=100");
        loop {
            let v = call(&token, Method::GET, &url, None).await?.unwrap_or_default();
            for it in v["value"].as_array().cloned().unwrap_or_default() {
                let mut t = crate::model::Task::new(list_id, it["title"].as_str().unwrap_or(""));
                t.remote_id = it["id"].as_str().unwrap_or("").to_string();
                t.notes = it["body"]["content"].as_str().unwrap_or("").trim().to_string();
                t.done = it["status"].as_str() == Some("completed");
                t.due = parse_dt(&it["dueDateTime"]).map(|d| d.date_naive());
                t.completed = parse_dt(&it["completedDateTime"]);
                fresh.push(t);
            }
            match v["@odata.nextLink"].as_str() {
                Some(n) => url = n.to_string(),
                None => break,
            }
        }
        store.replace_tasks(list_id, fresh);
    }
    store.prune_task_lists(account.id, &keep);
    Ok(())
}

/// Follows a calendarView delta chain. With `full`, the result replaces the
/// cached calendar; otherwise only the changes are applied. Returns the next
/// delta link.
async fn delta(store: &Store, token: &str, cal_id: i64, start: &str, full: bool) -> Result<Option<String>> {
    let mut url = start.to_string();
    let mut items = Vec::new();
    let delta_link;
    loop {
        let r = http()
            .get(&url)
            .bearer_auth(token)
            .header("Prefer", "outlook.timezone=\"UTC\", outlook.body-content-type=\"text\", odata.maxpagesize=200")
            .send()
            .await?;
        let s = r.status();
        let text = r.text().await.unwrap_or_default();
        if !s.is_success() {
            bail!("Microsoft API error {s}: {}", text.chars().take(300).collect::<String>());
        }
        let v: Value = serde_json::from_str(&text)?;
        items.extend(v["value"].as_array().cloned().unwrap_or_default());
        if let Some(n) = v["@odata.nextLink"].as_str() {
            url = n.to_string();
            continue;
        }
        delta_link = v["@odata.deltaLink"].as_str().map(|s| s.to_string());
        break;
    }
    if full {
        let fresh: Vec<Event> = items
            .iter()
            .filter(|i| i.get("@removed").is_none())
            .filter_map(from_graph)
            .collect();
        store.replace_remote_events(cal_id, fresh);
    } else {
        for i in &items {
            let id = i["id"].as_str().unwrap_or("");
            if i.get("@removed").is_some() || i["isCancelled"].as_bool() == Some(true) {
                store.delete_remote_event(cal_id, id);
            } else if let Some(e) = from_graph(i) {
                store.upsert_remote_event(cal_id, e);
            } else if !id.is_empty() {
                // Delta items can be partial; fetch the full event.
                if let Some(full_item) = call(token, reqwest::Method::GET, &format!("{API}/me/events/{}", enc(id)), None).await? {
                    if let Some(e) = from_graph(&full_item) {
                        store.upsert_remote_event(cal_id, e);
                    }
                }
            }
        }
    }
    Ok(delta_link)
}

async fn push(store: &Store, token: &str, cal_id: i64, cal_remote: &str) -> Result<()> {
    use reqwest::Method;
    for (_uid, rows) in dirty_groups(store, cal_id) {
        for e in rows.iter().filter(|e| e.dirty != Dirty::Clean) {
            let series_edit = !e.push_target.is_empty();
            let target = if series_edit { e.push_target.clone() } else { e.remote_id.clone() };
            match e.dirty {
                Dirty::Deleted => {
                    if !target.is_empty() {
                        call(token, Method::DELETE, &format!("{API}/me/events/{}", enc(&target)), None).await?;
                    }
                    store.delete_event_row(e.id);
                }
                Dirty::Modified => {
                    let res = if target.is_empty() {
                        let mut body = to_graph(e, true);
                        if let Some(r) = recurrence(e) {
                            body["recurrence"] = r;
                        }
                        call(
                            token,
                            Method::POST,
                            &format!("{API}/me/calendars/{}/events", enc(cal_remote)),
                            Some(&body),
                        )
                        .await?
                    } else {
                        let mut body = to_graph(e, !series_edit);
                        if series_edit {
                            // New time of day for the whole series, on the series' own start date.
                            if let Some(master) = call(token, Method::GET, &format!("{API}/me/events/{}", enc(&target)), None).await? {
                                if let (Some(ms), false) = (parse_dt(&master["start"]), e.all_day) {
                                    let tz = crate::model::local_tz_name();
                                    let ctz: chrono_tz::Tz = tz.parse().unwrap_or(chrono_tz::UTC);
                                    let day = ms.with_timezone(&ctz).date_naive();
                                    let tod = e.start.with_timezone(&ctz).time();
                                    use chrono::TimeZone as _;
                                    if let Some(new_start) = ctz.from_local_datetime(&day.and_time(tod)).earliest() {
                                        let new_end = new_start + (e.end - e.start);
                                        let f = |d: chrono::DateTime<chrono_tz::Tz>| d.format("%Y-%m-%dT%H:%M:%S").to_string();
                                        body["start"] = json!({"dateTime": f(new_start), "timeZone": tz});
                                        body["end"] = json!({"dateTime": f(new_end), "timeZone": tz});
                                    }
                                }
                            }
                        }
                        match call(token, Method::PATCH, &format!("{API}/me/events/{}", enc(&target)), Some(&body)).await? {
                            Some(v) => Some(v),
                            None if !series_edit => {
                                // Gone on the server (e.g. restored by Undo): create it again.
                                let mut body = to_graph(e, true);
                                if let Some(r) = recurrence(e) {
                                    body["recurrence"] = r;
                                }
                                call(token, Method::POST, &format!("{API}/me/calendars/{}/events", enc(cal_remote)), Some(&body)).await?
                            }
                            None => None,
                        }
                    };
                    let rid = res
                        .as_ref()
                        .and_then(|v| v["id"].as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| e.remote_id.clone());
                    store.mark_clean(e.id, if series_edit { &e.remote_id } else { &rid }, "");
                }
                Dirty::Clean => {}
            }
        }
    }
    Ok(())
}

pub async fn rsvp(store: &Store, account: &Account, ev: &Event, status: PartStat) -> Result<()> {
    let token = access_token(store, account).await?;
    let action = match status {
        PartStat::Accepted => "accept",
        PartStat::Declined => "decline",
        _ => "tentativelyAccept",
    };
    call(
        &token,
        reqwest::Method::POST,
        &format!("{API}/me/events/{}/{action}", enc(&ev.remote_id)),
        Some(&json!({ "sendResponse": true })),
    )
    .await?;
    Ok(())
}


// ---------------------------------------------------------------- calendars

pub async fn create_calendar(store: &Store, account: &Account, name: &str) -> Result<()> {
    let token = access_token(store, account).await?;
    call(&token, reqwest::Method::POST, &format!("{API}/me/calendars"), Some(&json!({"name": name}))).await?;
    Ok(())
}

pub async fn rename_calendar(store: &Store, account: &Account, id: &str, name: &str) -> Result<()> {
    let token = access_token(store, account).await?;
    call(&token, reqwest::Method::PATCH, &format!("{API}/me/calendars/{}", enc(id)), Some(&json!({"name": name}))).await?;
    Ok(())
}

pub async fn delete_calendar(store: &Store, account: &Account, id: &str) -> Result<()> {
    let token = access_token(store, account).await?;
    call(&token, reqwest::Method::DELETE, &format!("{API}/me/calendars/{}", enc(id)), None).await?;
    Ok(())
}

/// Busy periods for each address (work and school accounts).
pub async fn free_busy(
    store: &Store,
    account: &Account,
    emails: &[String],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<(String, std::result::Result<Vec<(DateTime<Utc>, DateTime<Utc>)>, String>)>> {
    let token = access_token(store, account).await?;
    let body = json!({
        "schedules": emails,
        "startTime": {"dateTime": from.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC"},
        "endTime": {"dateTime": to.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC"},
        "availabilityViewInterval": 30
    });
    let v = call(&token, reqwest::Method::POST, &format!("{API}/me/calendar/getSchedule"), Some(&body))
        .await?
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in v["value"].as_array().cloned().unwrap_or_default() {
        let who = item["scheduleId"].as_str().unwrap_or("").to_string();
        if let Some(err) = item["error"]["message"].as_str() {
            out.push((who, Err(err.to_string())));
            continue;
        }
        let busy = item["scheduleItems"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|s| s["status"].as_str() != Some("free"))
                    .filter_map(|s| Some((parse_dt(&s["start"])?, parse_dt(&s["end"])?)))
                    .collect()
            })
            .unwrap_or_default();
        out.push((who, Ok(busy)));
    }
    Ok(out)
}
