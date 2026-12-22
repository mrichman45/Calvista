//! Exchange Web Services (EWS) for on-premises Exchange servers
//! (Exchange 2013 and later). Signs in with Basic or NTLM (Windows) auth.

use super::window;
use crate::model::{Account, Attendee, Dirty, Event, PartStat};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use chrono::{DateTime, Datelike, Duration, Local, Utc};

const NS_T: &str = "http://schemas.microsoft.com/exchange/services/2006/types";
const NS_M: &str = "http://schemas.microsoft.com/exchange/services/2006/messages";

pub fn normalize_url(input: &str) -> String {
    let mut u = input.trim().to_string();
    if !u.contains("://") {
        u = format!("https://{u}");
    }
    if !u.to_ascii_lowercase().contains("/ews/") {
        u = format!("{}/EWS/Exchange.asmx", u.trim_end_matches('/'));
    }
    u
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn envelope(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/" xmlns:t="{NS_T}" xmlns:m="{NS_M}">
<soap:Header><t:RequestServerVersion Version="Exchange2013"/></soap:Header>
<soap:Body>{body}</soap:Body>
</soap:Envelope>"#
    )
}

pub struct Ews {
    client: reqwest::Client,
    url: String,
    user: String,
    domain: String,
    pass: String,
    ntlm: bool,
}

impl Ews {
    pub async fn connect(url: &str, login: &str, pass: &str) -> Result<Ews> {
        let (domain, user) = match login.split_once('\\') {
            Some((d, u)) => (d.to_string(), u.to_string()),
            None => (String::new(), login.to_string()),
        };
        let client = reqwest::Client::builder()
            .user_agent("Calvista/1.2")
            .cookie_store(true)
            .pool_max_idle_per_host(1)
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        let mut ews = Ews { client, url: normalize_url(url), user, domain, pass: pass.to_string(), ntlm: false };
        // Probe with a small request to find out which sign-in the server wants.
        let probe = envelope(r#"<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds><t:DistinguishedFolderId Id="calendar"/></m:FolderIds></m:GetFolder>"#);
        let r = ews.post_basic(&probe).await?;
        match r.status().as_u16() {
            200 => return Ok(ews),
            401 => {
                let offers_ntlm = r
                    .headers()
                    .get_all("www-authenticate")
                    .iter()
                    .any(|h| h.to_str().map(|s| s.starts_with("NTLM") || s.starts_with("Negotiate")).unwrap_or(false));
                if !offers_ntlm {
                    bail!("the Exchange server rejected the user name or password");
                }
                ews.ntlm = true;
                ews.ntlm_handshake(&probe).await?;
                Ok(ews)
            }
            s => bail!("the Exchange server answered {s} at {}", ews.url),
        }
    }

    async fn post_basic(&self, body: &str) -> Result<reqwest::Response> {
        let login = if self.domain.is_empty() { self.user.clone() } else { format!("{}\\{}", self.domain, self.user) };
        Ok(self
            .client
            .post(&self.url)
            .basic_auth(login, Some(&self.pass))
            .header("Content-Type", "text/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?)
    }

    async fn ntlm_handshake(&self, body: &str) -> Result<String> {
        let b64 = base64::engine::general_purpose::STANDARD;
        let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "CALVISTA".into()).to_uppercase();
        let nego = ntlmclient::Message::Negotiate(ntlmclient::NegotiateMessage {
            flags: ntlmclient::Flags::NEGOTIATE_UNICODE
                | ntlmclient::Flags::REQUEST_TARGET
                | ntlmclient::Flags::NEGOTIATE_NTLM
                | ntlmclient::Flags::NEGOTIATE_WORKSTATION_SUPPLIED,
            supplied_domain: String::new(),
            supplied_workstation: host.clone(),
            os_version: Default::default(),
        });
        let nego_bytes = nego.to_bytes().map_err(|e| anyhow!("NTLM: {e:?}"))?;
        let r = self
            .client
            .post(&self.url)
            .header("Authorization", format!("NTLM {}", b64.encode(nego_bytes)))
            .header("Content-Type", "text/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?;
        let challenge_b64 = r
            .headers()
            .get_all("www-authenticate")
            .iter()
            .filter_map(|h| h.to_str().ok())
            .find_map(|h| h.strip_prefix("NTLM ").map(|s| s.trim().to_string()))
            .ok_or_else(|| anyhow!("the Exchange server did not continue the Windows sign-in"))?;
        let challenge_bytes = b64.decode(challenge_b64)?;
        let challenge = match ntlmclient::Message::try_from(challenge_bytes.as_slice()) {
            Ok(ntlmclient::Message::Challenge(c)) => c,
            _ => bail!("unexpected Windows sign-in reply from the server"),
        };
        let target: Vec<u8> = challenge.target_information.iter().flat_map(|ie| ie.to_bytes()).collect();
        let creds = ntlmclient::Credentials { username: self.user.clone(), password: self.pass.clone(), domain: self.domain.clone() };
        let resp = ntlmclient::respond_challenge_ntlm_v2(challenge.challenge, &target, ntlmclient::get_ntlm_time(), &creds);
        let auth = resp.to_message(&creds, &host, ntlmclient::Flags::NEGOTIATE_UNICODE | ntlmclient::Flags::NEGOTIATE_NTLM);
        let auth_bytes = auth.to_bytes().map_err(|e| anyhow!("NTLM: {e:?}"))?;
        let r = self
            .client
            .post(&self.url)
            .header("Authorization", format!("NTLM {}", b64.encode(auth_bytes)))
            .header("Content-Type", "text/xml; charset=utf-8")
            .body(body.to_string())
            .send()
            .await?;
        if r.status().as_u16() == 401 {
            bail!("the Exchange server rejected the user name or password");
        }
        Ok(r.text().await?)
    }

    /// Sends one EWS request and returns the response XML.
    pub async fn call(&self, body: &str) -> Result<String> {
        let text = self.call_raw(body).await?;
        check_errors(&text)?;
        Ok(text)
    }

    /// Like `call`, but leaves per-item errors for the caller (SOAP faults still fail).
    pub async fn call_raw(&self, body: &str) -> Result<String> {
        let xml = envelope(body);
        let text = if self.ntlm {
            let r = self
                .client
                .post(&self.url)
                .header("Content-Type", "text/xml; charset=utf-8")
                .body(xml.clone())
                .send()
                .await?;
            if r.status().as_u16() == 401 {
                self.ntlm_handshake(&xml).await?
            } else {
                r.text().await?
            }
        } else {
            let r = self.post_basic(&xml).await?;
            if r.status().as_u16() == 401 {
                bail!("the Exchange server rejected the user name or password");
            }
            r.text().await?
        };
        let doc = roxmltree::Document::parse(&text).map_err(|e| anyhow!("bad reply from Exchange: {e}"))?;
        if let Some(f) = doc.descendants().find(|n| n.tag_name().name() == "faultstring") {
            bail!("Exchange: {}", f.text().unwrap_or("request failed"));
        }
        Ok(text)
    }
}

fn check_errors(xml: &str) -> Result<()> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| anyhow!("bad reply from Exchange: {e}"))?;
    if let Some(f) = doc.descendants().find(|n| n.tag_name().name() == "faultstring") {
        bail!("Exchange: {}", f.text().unwrap_or("request failed"));
    }
    for n in doc.descendants().filter(|n| n.attribute("ResponseClass") == Some("Error")) {
        let msg = n
            .descendants()
            .find(|c| c.tag_name().name() == "MessageText")
            .and_then(|c| c.text())
            .unwrap_or("request failed");
        bail!("Exchange: {msg}");
    }
    Ok(())
}

fn child_text<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.descendants().find(|c| c.tag_name().name() == name).and_then(|c| c.text())
}

fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

fn parse_items(xml: &str) -> Result<Vec<Event>> {
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = Vec::new();
    for it in doc.descendants().filter(|n| n.tag_name().name() == "CalendarItem" && n.tag_name().namespace() == Some(NS_T)) {
        let Some(idn) = it.children().find(|c| c.tag_name().name() == "ItemId") else { continue };
        let (Some(s), Some(e)) = (child_text(it, "Start").and_then(parse_time), child_text(it, "End").and_then(parse_time)) else {
            continue;
        };
        let mut ev = Event::new(0, s, e);
        ev.remote_id = idn.attribute("Id").unwrap_or("").to_string();
        ev.etag = idn.attribute("ChangeKey").unwrap_or("").to_string();
        ev.uid = format!("{}#{}", child_text(it, "UID").unwrap_or(""), ev.remote_id);
        ev.summary = child_text(it, "Subject").unwrap_or("").to_string();
        ev.location = child_text(it, "Location").unwrap_or("").to_string();
        ev.all_day = child_text(it, "IsAllDayEvent") == Some("true");
        if ev.all_day {
            ev.start = crate::model::utc_midnight(s.with_timezone(&Local).date_naive());
            ev.end = crate::model::utc_midnight(e.with_timezone(&Local).date_naive());
        }
        ev.cancelled = child_text(it, "IsCancelled") == Some("true");
        if let Some(org) = it.descendants().find(|c| c.tag_name().name() == "Organizer") {
            ev.organizer = child_text(org, "EmailAddress").unwrap_or("").to_string();
        }
        ev.my_status = match child_text(it, "MyResponseType") {
            Some("Accept") => Some(PartStat::Accepted),
            Some("Tentative") => Some(PartStat::Tentative),
            Some("Decline") => Some(PartStat::Declined),
            Some("NoResponseReceived") => Some(PartStat::NeedsAction),
            _ => None,
        };
        if child_text(it, "ReminderIsSet") == Some("true") {
            if let Some(m) = child_text(it, "ReminderMinutesBeforeStart").and_then(|m| m.parse().ok()) {
                ev.reminders = vec![m];
            }
        }
        if matches!(child_text(it, "CalendarItemType"), Some("Occurrence") | Some("Exception")) {
            ev.series_id = "ews-series".into();
        }
        ev.meeting_url = crate::model::find_meeting_link(&ev.location).unwrap_or_default();
        out.push(ev);
    }
    Ok(out)
}

fn time_xml(d: DateTime<Utc>, all_day: bool) -> String {
    if all_day {
        // Midnight in the computer's own time zone.
        crate::model::local_midnight(d.date_naive()).to_rfc3339()
    } else {
        d.format("%Y-%m-%dT%H:%M:%SZ").to_string()
    }
}

fn recurrence_xml(ev: &Event) -> String {
    if ev.rrule.is_empty() {
        return String::new();
    }
    let (mut freq, mut interval, mut byday, mut count, mut until) = ("", 1, vec![], None, None);
    for part in ev.rrule.trim_start_matches("RRULE:").split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "FREQ" => freq = if v == "DAILY" { "d" } else if v == "WEEKLY" { "w" } else if v == "MONTHLY" { "m" } else if v == "YEARLY" { "y" } else { "" },
            "INTERVAL" => interval = v.parse().unwrap_or(1),
            "BYDAY" => byday = v.split(',').map(|d| d.to_string()).collect(),
            "COUNT" => count = v.parse::<u32>().ok(),
            "UNTIL" => until = Some(format!("{}-{}-{}", &v[0..4], &v[4..6], &v[6..8])),
            _ => {}
        }
    }
    let local = ev.start.with_timezone(&Local);
    let day = |c: &str| match &c[c.len().saturating_sub(2)..] {
        "MO" => "Monday", "TU" => "Tuesday", "WE" => "Wednesday", "TH" => "Thursday", "FR" => "Friday", "SA" => "Saturday", _ => "Sunday",
    };
    let pattern = match freq {
        "d" if byday.is_empty() => format!("<t:DailyRecurrence><t:Interval>{interval}</t:Interval></t:DailyRecurrence>"),
        "d" | "w" => {
            let days: Vec<&str> = if byday.is_empty() { vec![day(&local.format("%a").to_string().to_uppercase()[..2])] } else { byday.iter().map(|d| day(d)).collect() };
            format!("<t:WeeklyRecurrence><t:Interval>{interval}</t:Interval><t:DaysOfWeek>{}</t:DaysOfWeek></t:WeeklyRecurrence>", days.join(" "))
        }
        "m" => format!("<t:AbsoluteMonthlyRecurrence><t:Interval>{interval}</t:Interval><t:DayOfMonth>{}</t:DayOfMonth></t:AbsoluteMonthlyRecurrence>", local.day()),
        "y" => format!("<t:AbsoluteYearlyRecurrence><t:DayOfMonth>{}</t:DayOfMonth><t:Month>{}</t:Month></t:AbsoluteYearlyRecurrence>", local.day(), local.format("%B")),
        _ => return String::new(),
    };
    let start = local.format("%Y-%m-%d");
    let range = match (count, until) {
        (Some(n), _) => format!("<t:NumberedRecurrence><t:StartDate>{start}</t:StartDate><t:NumberOfOccurrences>{n}</t:NumberOfOccurrences></t:NumberedRecurrence>"),
        (None, Some(u)) => format!("<t:EndDateRecurrence><t:StartDate>{start}</t:StartDate><t:EndDate>{u}</t:EndDate></t:EndDateRecurrence>"),
        _ => format!("<t:NoEndRecurrence><t:StartDate>{start}</t:StartDate></t:NoEndRecurrence>"),
    };
    format!("<t:Recurrence>{pattern}{range}</t:Recurrence>")
}

fn create_xml(ev: &Event) -> String {
    let mut x = String::from("<t:CalendarItem>");
    x.push_str(&format!("<t:Subject>{}</t:Subject>", esc(&ev.summary)));
    if !ev.description.is_empty() {
        x.push_str(&format!("<t:Body BodyType=\"Text\">{}</t:Body>", esc(&ev.description)));
    }
    x.push_str(&format!("<t:ReminderIsSet>{}</t:ReminderIsSet>", !ev.reminders.is_empty()));
    if let Some(m) = ev.reminders.first() {
        x.push_str(&format!("<t:ReminderMinutesBeforeStart>{m}</t:ReminderMinutesBeforeStart>"));
    }
    x.push_str(&format!("<t:Start>{}</t:Start><t:End>{}</t:End>", time_xml(ev.start, ev.all_day), time_xml(ev.end, ev.all_day)));
    x.push_str(&format!("<t:IsAllDayEvent>{}</t:IsAllDayEvent>", ev.all_day));
    if !ev.location.is_empty() {
        x.push_str(&format!("<t:Location>{}</t:Location>", esc(&ev.location)));
    }
    if !ev.attendees.is_empty() {
        x.push_str("<t:RequiredAttendees>");
        for a in &ev.attendees {
            x.push_str(&format!("<t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee>", esc(&a.email)));
        }
        x.push_str("</t:RequiredAttendees>");
    }
    x.push_str(&recurrence_xml(ev));
    x.push_str("</t:CalendarItem>");
    x
}

fn set_field(uri: &str, inner: &str) -> String {
    format!(r#"<t:SetItemField><t:FieldURI FieldURI="{uri}"/><t:CalendarItem>{inner}</t:CalendarItem></t:SetItemField>"#)
}

fn update_xml(ev: &Event) -> String {
    let mut u = String::new();
    u.push_str(&set_field("item:Subject", &format!("<t:Subject>{}</t:Subject>", esc(&ev.summary))));
    if !ev.description.is_empty() {
        u.push_str(&set_field("item:Body", &format!("<t:Body BodyType=\"Text\">{}</t:Body>", esc(&ev.description))));
    }
    u.push_str(&set_field("item:ReminderIsSet", &format!("<t:ReminderIsSet>{}</t:ReminderIsSet>", !ev.reminders.is_empty())));
    if let Some(m) = ev.reminders.first() {
        u.push_str(&set_field("item:ReminderMinutesBeforeStart", &format!("<t:ReminderMinutesBeforeStart>{m}</t:ReminderMinutesBeforeStart>")));
    }
    u.push_str(&set_field("calendar:Start", &format!("<t:Start>{}</t:Start>", time_xml(ev.start, ev.all_day))));
    u.push_str(&set_field("calendar:End", &format!("<t:End>{}</t:End>", time_xml(ev.end, ev.all_day))));
    u.push_str(&set_field("calendar:IsAllDayEvent", &format!("<t:IsAllDayEvent>{}</t:IsAllDayEvent>", ev.all_day)));
    u.push_str(&set_field("calendar:Location", &format!("<t:Location>{}</t:Location>", esc(&ev.location))));
    format!(
        r#"<m:UpdateItem ConflictResolution="AlwaysOverwrite" SendMeetingInvitationsOrCancellations="SendToChangedAndSaveCopy"><m:ItemChanges><t:ItemChange><t:ItemId Id="{}"/><t:Updates>{u}</t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>"#,
        esc(&ev.remote_id)
    )
}

async fn session(store: &Store, account: &Account) -> Result<Ews> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    Ews::connect(&account.url, &account.username, &pass).await
}

/// The calendar folders in the mailbox: (remote id, name). The main
/// calendar keeps the remote id "calendar" so older caches stay valid.
pub fn parse_folders(xml: &str, main_id: &str) -> Result<Vec<(String, String)>> {
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = vec![("calendar".to_string(), "Calendar".to_string())];
    for f in doc.descendants().filter(|n| n.tag_name().name() == "CalendarFolder" || n.tag_name().name() == "Folder") {
        let class = child_text(f, "FolderClass").unwrap_or("IPF.Appointment");
        if f.tag_name().name() == "Folder" && !class.starts_with("IPF.Appointment") {
            continue;
        }
        let Some(id) = f.children().find(|c| c.tag_name().name() == "FolderId").and_then(|c| c.attribute("Id")) else { continue };
        let name = child_text(f, "DisplayName").unwrap_or("Calendar");
        if id == main_id {
            out[0].1 = name.to_string();
        } else {
            out.push((id.to_string(), name.to_string()));
        }
    }
    Ok(out)
}

fn folder_ref(remote_id: &str) -> String {
    if remote_id == "calendar" {
        r#"<t:DistinguishedFolderId Id="calendar"/>"#.to_string()
    } else {
        format!(r#"<t:FolderId Id="{}"/>"#, esc(remote_id))
    }
}

/// Fills in notes and invitees, which a calendar view can't return.
pub fn apply_details(xml: &str, events: &mut [Event]) -> Result<()> {
    let doc = roxmltree::Document::parse(xml)?;
    for it in doc.descendants().filter(|n| n.tag_name().name() == "CalendarItem" && n.tag_name().namespace() == Some(NS_T)) {
        let Some(id) = it.children().find(|c| c.tag_name().name() == "ItemId").and_then(|c| c.attribute("Id")) else { continue };
        let Some(ev) = events.iter_mut().find(|e| e.remote_id == id) else { continue };
        if let Some(b) = it.children().find(|c| c.tag_name().name() == "Body").and_then(|c| c.text()) {
            ev.description = b.trim().replace("\r\n", "\n");
        }
        for group in ["RequiredAttendees", "OptionalAttendees"] {
            let Some(g) = it.children().find(|c| c.tag_name().name() == group) else { continue };
            for a in g.children().filter(|c| c.tag_name().name() == "Attendee") {
                let email = child_text(a, "EmailAddress").unwrap_or("").to_string();
                if email.is_empty() || ev.attendees.iter().any(|x| x.email.eq_ignore_ascii_case(&email)) {
                    continue;
                }
                let status = match child_text(a, "ResponseType") {
                    Some("Accept") | Some("Organizer") => PartStat::Accepted,
                    Some("Tentative") => PartStat::Tentative,
                    Some("Decline") => PartStat::Declined,
                    _ => PartStat::NeedsAction,
                };
                ev.attendees.push(Attendee { email, name: child_text(a, "Name").unwrap_or("").to_string(), status });
            }
        }
    }
    Ok(())
}

pub async fn sync(store: &Store, account: &Account) -> Result<()> {
    let ews = session(store, account).await?;
    // Which calendars are in the mailbox?
    let main = ews
        .call(r#"<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds><t:DistinguishedFolderId Id="calendar"/></m:FolderIds></m:GetFolder>"#)
        .await?;
    let main_id = roxmltree::Document::parse(&main)?
        .descendants()
        .find(|n| n.tag_name().name() == "FolderId")
        .and_then(|n| n.attribute("Id"))
        .unwrap_or("")
        .to_string();
    let folders = match ews
        .call(r#"<m:FindFolder Traversal="Deep"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties><t:FieldURI FieldURI="folder:DisplayName"/><t:FieldURI FieldURI="folder:FolderClass"/></t:AdditionalProperties></m:FolderShape><m:ParentFolderIds><t:DistinguishedFolderId Id="msgfolderroot"/></m:ParentFolderIds></m:FindFolder>"#)
        .await
    {
        Ok(x) => parse_folders(&x, &main_id)?,
        Err(_) => vec![("calendar".to_string(), "Calendar".to_string())],
    };
    let palette = [0x0078D4u32, 0x107C10, 0xD83B01, 0x8764B8, 0x038387, 0xC239B3];
    let mut keep = Vec::new();
    for (i, (rid, name)) in folders.iter().enumerate() {
        let cal = store.upsert_calendar(account.id, rid, name, palette[i % palette.len()], false);
        keep.push(rid.clone());
        sync_folder(store, account, &ews, cal, rid).await?;
    }
    store.prune_calendars(account.id, &keep);
    let r = sync_tasks(store, account, &ews).await;
    super::record_task_result(store, account.id, r);
    Ok(())
}

async fn sync_folder(store: &Store, account: &Account, ews: &Ews, cal: i64, folder: &str) -> Result<()> {
    // Upload local changes.
    for e in store.events_for_calendar(cal).into_iter().filter(|e| e.dirty != Dirty::Clean) {
        match e.dirty {
            Dirty::Deleted => {
                if !e.remote_id.is_empty() {
                    let body = format!(
                        r#"<m:DeleteItem DeleteType="MoveToDeletedItems" SendMeetingCancellations="SendToAllAndSaveCopy"><m:ItemIds><t:ItemId Id="{}"/></m:ItemIds></m:DeleteItem>"#,
                        esc(&e.remote_id)
                    );
                    if let Err(err) = ews.call(&body).await {
                        if !err.to_string().contains("not found") {
                            return Err(err);
                        }
                    }
                }
                store.delete_event_row(e.id);
            }
            Dirty::Modified => {
                let xml = if e.remote_id.is_empty() {
                    let body = format!(
                        r#"<m:CreateItem SendMeetingInvitations="SendToAllAndSaveCopy"><m:SavedItemFolderId>{}</m:SavedItemFolderId><m:Items>{}</m:Items></m:CreateItem>"#,
                        folder_ref(folder),
                        create_xml(&e)
                    );
                    ews.call(&body).await?
                } else {
                    ews.call(&update_xml(&e)).await?
                };
                let doc = roxmltree::Document::parse(&xml)?;
                let id = doc
                    .descendants()
                    .find(|n| n.tag_name().name() == "ItemId")
                    .and_then(|n| n.attribute("Id"))
                    .unwrap_or(&e.remote_id)
                    .to_string();
                store.mark_clean(e.id, &id, "");
            }
            Dirty::Clean => {}
        }
    }
    // Download what is on the server. A calendar view returns every
    // occurrence of repeating meetings as its own item.
    let (_, to) = window();
    let from = Utc::now() - Duration::days(120);
    let to = to.min(Utc::now() + Duration::days(400));
    let body = format!(
        r#"<m:FindItem Traversal="Shallow"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>
<t:FieldURI FieldURI="item:Subject"/><t:FieldURI FieldURI="calendar:Start"/><t:FieldURI FieldURI="calendar:End"/>
<t:FieldURI FieldURI="calendar:Location"/><t:FieldURI FieldURI="calendar:IsAllDayEvent"/><t:FieldURI FieldURI="calendar:Organizer"/>
<t:FieldURI FieldURI="calendar:MyResponseType"/><t:FieldURI FieldURI="calendar:CalendarItemType"/><t:FieldURI FieldURI="calendar:UID"/>
<t:FieldURI FieldURI="calendar:IsCancelled"/><t:FieldURI FieldURI="item:ReminderIsSet"/><t:FieldURI FieldURI="item:ReminderMinutesBeforeStart"/>
</t:AdditionalProperties></m:ItemShape><m:CalendarView MaxEntriesReturned="5000" StartDate="{}" EndDate="{}"/>
<m:ParentFolderIds>{}</m:ParentFolderIds></m:FindItem>"#,
        from.format("%Y-%m-%dT%H:%M:%SZ"),
        to.format("%Y-%m-%dT%H:%M:%SZ"),
        folder_ref(folder)
    );
    let xml = ews.call(&body).await?;
    let mut fresh = parse_items(&xml)?;
    // Notes and invitees, 100 items per request.
    let ids: Vec<String> = fresh.iter().map(|e| e.remote_id.clone()).collect();
    for chunk in ids.chunks(100) {
        let list: String = chunk.iter().map(|id| format!(r#"<t:ItemId Id="{}"/>"#, esc(id))).collect();
        let body = format!(
            r#"<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:BodyType>Text</t:BodyType><t:AdditionalProperties><t:FieldURI FieldURI="item:Body"/><t:FieldURI FieldURI="calendar:RequiredAttendees"/><t:FieldURI FieldURI="calendar:OptionalAttendees"/></t:AdditionalProperties></m:ItemShape><m:ItemIds>{list}</m:ItemIds></m:GetItem>"#
        );
        // Details are a bonus: a failure here must not stop the sync.
        if let Ok(x) = ews.call_raw(&body).await {
            let _ = apply_details(&x, &mut fresh);
        }
    }
    for e in fresh.iter_mut() {
        if e.organizer.eq_ignore_ascii_case(&account.name) {
            e.my_status = None;
        }
        if let Some(s) = e.my_status {
            if !account.name.is_empty() && !e.attendees.iter().any(|a| a.email.eq_ignore_ascii_case(&account.name)) {
                e.attendees.push(Attendee { email: account.name.clone(), name: String::new(), status: s });
            } else if let Some(a) = e.attendees.iter_mut().find(|a| a.email.eq_ignore_ascii_case(&account.name)) {
                a.status = s;
            }
        }
    }
    store.replace_remote_events(cal, fresh);
    Ok(())
}

/// Busy times for each person (Exchange "GetUserAvailability").
pub fn availability_xml(emails: &[String], from: DateTime<Utc>, to: DateTime<Utc>) -> String {
    let tz = "<t:TimeZone><t:Bias>0</t:Bias><t:StandardTime><t:Bias>0</t:Bias><t:Time>00:00:00</t:Time><t:DayOrder>1</t:DayOrder><t:Month>1</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek></t:StandardTime><t:DaylightTime><t:Bias>0</t:Bias><t:Time>00:00:00</t:Time><t:DayOrder>1</t:DayOrder><t:Month>1</t:Month><t:DayOfWeek>Sunday</t:DayOfWeek></t:DaylightTime></t:TimeZone>";
    let boxes: String = emails
        .iter()
        .map(|e| format!("<t:MailboxData><t:Email><t:Address>{}</t:Address></t:Email><t:AttendeeType>Required</t:AttendeeType><t:ExcludeConflicts>false</t:ExcludeConflicts></t:MailboxData>", esc(e)))
        .collect();
    format!(
        "<m:GetUserAvailabilityRequest>{tz}<m:MailboxDataArray>{boxes}</m:MailboxDataArray><t:FreeBusyViewOptions><t:TimeWindow><t:StartTime>{}</t:StartTime><t:EndTime>{}</t:EndTime></t:TimeWindow><t:MergedFreeBusyIntervalInMinutes>30</t:MergedFreeBusyIntervalInMinutes><t:RequestedView>FreeBusy</t:RequestedView></t:FreeBusyViewOptions></m:GetUserAvailabilityRequest>",
        from.format("%Y-%m-%dT%H:%M:%S"),
        to.format("%Y-%m-%dT%H:%M:%S")
    )
}

pub type FreeBusy = Vec<(String, std::result::Result<Vec<(DateTime<Utc>, DateTime<Utc>)>, String>)>;

pub fn parse_availability(xml: &str, emails: &[String]) -> Result<FreeBusy> {
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = Vec::new();
    let responses: Vec<_> = doc.descendants().filter(|n| n.tag_name().name() == "FreeBusyResponse").collect();
    for (i, r) in responses.iter().enumerate() {
        let who = emails.get(i).cloned().unwrap_or_default();
        if let Some(m) = r.descendants().find(|n| n.attribute("ResponseClass") == Some("Error")) {
            out.push((who, Err(child_text(m, "MessageText").unwrap_or("not available").to_string())));
            continue;
        }
        let mut busy = Vec::new();
        for ev in r.descendants().filter(|n| n.tag_name().name() == "CalendarEvent") {
            if child_text(ev, "BusyType") == Some("Free") {
                continue;
            }
            let p = |s: &str| chrono::NaiveDateTime::parse_from_str(s.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S").ok().map(|n| n.and_utc());
            if let (Some(a), Some(b)) = (child_text(ev, "StartTime").and_then(p), child_text(ev, "EndTime").and_then(p)) {
                busy.push((a, b));
            }
        }
        out.push((who, Ok(busy)));
    }
    Ok(out)
}

pub async fn free_busy(store: &Store, account: &Account, emails: &[String], from: DateTime<Utc>, to: DateTime<Utc>) -> Result<FreeBusy> {
    let ews = session(store, account).await?;
    let xml = ews.call_raw(&availability_xml(emails, from, to)).await?;
    parse_availability(&xml, emails)
}

pub async fn rsvp(store: &Store, account: &Account, ev: &Event, status: PartStat) -> Result<()> {
    let ews = session(store, account).await?;
    let kind = match status {
        PartStat::Accepted => "AcceptItem",
        PartStat::Declined => "DeclineItem",
        _ => "TentativelyAcceptItem",
    };
    let body = format!(
        r#"<m:CreateItem MessageDisposition="SendAndSaveCopy"><m:Items><t:{kind}><t:ReferenceItemId Id="{}"/></t:{kind}></m:Items></m:CreateItem>"#,
        esc(&ev.remote_id)
    );
    ews.call(&body).await?;
    Ok(())
}


// ---------------------------------------------------------------- tasks

fn task_xml(t: &crate::model::Task) -> String {
    let mut x = format!("<t:Task><t:Subject>{}</t:Subject>", esc(&t.title));
    x.push_str(&format!("<t:Body BodyType=\"Text\">{}</t:Body>", esc(&t.notes)));
    if let Some(d) = t.due {
        x.push_str(&format!("<t:DueDate>{}T00:00:00Z</t:DueDate>", d.format("%Y-%m-%d")));
    }
    x.push_str(&format!("<t:Status>{}</t:Status></t:Task>", if t.done { "Completed" } else { "NotStarted" }));
    x
}

fn task_update_xml(t: &crate::model::Task) -> String {
    let f = |uri: &str, inner: String| format!(r#"<t:SetItemField><t:FieldURI FieldURI="{uri}"/><t:Task>{inner}</t:Task></t:SetItemField>"#);
    let mut u = f("item:Subject", format!("<t:Subject>{}</t:Subject>", esc(&t.title)));
    u.push_str(&f("item:Body", format!("<t:Body BodyType=\"Text\">{}</t:Body>", esc(&t.notes))));
    match t.due {
        Some(d) => u.push_str(&f("task:DueDate", format!("<t:DueDate>{}T00:00:00Z</t:DueDate>", d.format("%Y-%m-%d")))),
        None => u.push_str(r#"<t:DeleteItemField><t:FieldURI FieldURI="task:DueDate"/></t:DeleteItemField>"#),
    }
    u.push_str(&f("task:Status", format!("<t:Status>{}</t:Status>", if t.done { "Completed" } else { "NotStarted" })));
    format!(
        r#"<m:UpdateItem ConflictResolution="AlwaysOverwrite" MessageDisposition="SaveOnly"><m:ItemChanges><t:ItemChange><t:ItemId Id="{}"/><t:Updates>{u}</t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>"#,
        esc(&t.remote_id)
    )
}

pub fn parse_tasks(xml: &str, list_id: i64) -> Result<Vec<crate::model::Task>> {
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = Vec::new();
    for it in doc.descendants().filter(|n| n.tag_name().name() == "Task" && n.tag_name().namespace() == Some(NS_T)) {
        let Some(id) = it.children().find(|c| c.tag_name().name() == "ItemId").and_then(|c| c.attribute("Id")) else { continue };
        let mut t = crate::model::Task::new(list_id, child_text(it, "Subject").unwrap_or(""));
        t.remote_id = id.to_string();
        t.notes = it.children().find(|c| c.tag_name().name() == "Body").and_then(|c| c.text()).unwrap_or("").trim().replace("\r\n", "\n");
        t.done = child_text(it, "Status") == Some("Completed");
        t.due = child_text(it, "DueDate").and_then(parse_time).map(|d| d.date_naive());
        t.completed = child_text(it, "CompleteDate").and_then(parse_time);
        out.push(t);
    }
    Ok(out)
}

async fn sync_tasks(store: &Store, account: &Account, ews: &Ews) -> Result<()> {
    let list_id = store.upsert_task_list(account.id, "tasks", "Tasks");
    for t in store.tasks().into_iter().filter(|t| t.list_id == list_id && t.dirty != Dirty::Clean) {
        if t.dirty == Dirty::Deleted {
            if !t.remote_id.is_empty() {
                let body = format!(
                    r#"<m:DeleteItem DeleteType="MoveToDeletedItems" AffectedTaskOccurrences="AllOccurrences"><m:ItemIds><t:ItemId Id="{}"/></m:ItemIds></m:DeleteItem>"#,
                    esc(&t.remote_id)
                );
                if let Err(e) = ews.call(&body).await {
                    if !e.to_string().contains("not found") {
                        return Err(e);
                    }
                }
            }
            store.delete_task_row(t.id);
            continue;
        }
        let xml = if t.remote_id.is_empty() {
            ews.call(&format!(
                r#"<m:CreateItem MessageDisposition="SaveOnly"><m:SavedItemFolderId><t:DistinguishedFolderId Id="tasks"/></m:SavedItemFolderId><m:Items>{}</m:Items></m:CreateItem>"#,
                task_xml(&t)
            ))
            .await?
        } else {
            ews.call(&task_update_xml(&t)).await?
        };
        let mut done = t.clone();
        if let Some(id) = roxmltree::Document::parse(&xml)?
            .descendants()
            .find(|n| n.tag_name().name() == "ItemId")
            .and_then(|n| n.attribute("Id"))
        {
            done.remote_id = id.to_string();
        }
        done.dirty = Dirty::Clean;
        store.save_task(&done);
    }
    let found = ews
        .call(r#"<m:FindItem Traversal="Shallow"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape></m:ItemShape><m:IndexedPageItemView MaxEntriesReturned="1000" Offset="0" BasePoint="Beginning"/><m:ParentFolderIds><t:DistinguishedFolderId Id="tasks"/></m:ParentFolderIds></m:FindItem>"#)
        .await?;
    let ids: Vec<String> = roxmltree::Document::parse(&found)?
        .descendants()
        .filter(|n| n.tag_name().name() == "ItemId")
        .filter_map(|n| n.attribute("Id").map(str::to_string))
        .collect();
    let mut fresh = Vec::new();
    for chunk in ids.chunks(100) {
        let list: String = chunk.iter().map(|id| format!(r#"<t:ItemId Id="{}"/>"#, esc(id))).collect();
        let x = ews
            .call(&format!(
                r#"<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:BodyType>Text</t:BodyType><t:AdditionalProperties><t:FieldURI FieldURI="item:Subject"/><t:FieldURI FieldURI="item:Body"/><t:FieldURI FieldURI="task:DueDate"/><t:FieldURI FieldURI="task:Status"/><t:FieldURI FieldURI="task:CompleteDate"/></t:AdditionalProperties></m:ItemShape><m:ItemIds>{list}</m:ItemIds></m:GetItem>"#
            ))
            .await?;
        fresh.extend(parse_tasks(&x, list_id)?);
    }
    store.replace_tasks(list_id, fresh);
    Ok(())
}

// ---------------------------------------------------------------- calendars

pub async fn create_calendar(store: &Store, account: &Account, name: &str) -> Result<()> {
    let ews = session(store, account).await?;
    ews.call(&format!(
        r#"<m:CreateFolder><m:ParentFolderId><t:DistinguishedFolderId Id="calendar"/></m:ParentFolderId><m:Folders><t:CalendarFolder><t:DisplayName>{}</t:DisplayName></t:CalendarFolder></m:Folders></m:CreateFolder>"#,
        esc(name)
    ))
    .await?;
    Ok(())
}

pub async fn rename_calendar(store: &Store, account: &Account, remote_id: &str, name: &str) -> Result<()> {
    if remote_id == "calendar" {
        bail!("the main Exchange calendar can't be renamed");
    }
    let ews = session(store, account).await?;
    ews.call(&format!(
        r#"<m:UpdateFolder><m:FolderChanges><t:FolderChange><t:FolderId Id="{}"/><t:Updates><t:SetFolderField><t:FieldURI FieldURI="folder:DisplayName"/><t:CalendarFolder><t:DisplayName>{}</t:DisplayName></t:CalendarFolder></t:SetFolderField></t:Updates></t:FolderChange></m:FolderChanges></m:UpdateFolder>"#,
        esc(remote_id),
        esc(name)
    ))
    .await?;
    Ok(())
}

pub async fn delete_calendar(store: &Store, account: &Account, remote_id: &str) -> Result<()> {
    if remote_id == "calendar" {
        bail!("the main Exchange calendar can't be deleted");
    }
    let ews = session(store, account).await?;
    ews.call(&format!(
        r#"<m:DeleteFolder DeleteType="MoveToDeletedItems"><m:FolderIds><t:FolderId Id="{}"/></m:FolderIds></m:DeleteFolder>"#,
        esc(remote_id)
    ))
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn folders_details_availability() {
        let folders = r#"<s:Envelope xmlns:s="x" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"><s:Body><t:Folders>
<t:CalendarFolder><t:FolderId Id="MAIN"/><t:DisplayName>Kalender</t:DisplayName><t:FolderClass>IPF.Appointment</t:FolderClass></t:CalendarFolder>
<t:CalendarFolder><t:FolderId Id="TEAM"/><t:DisplayName>Team</t:DisplayName><t:FolderClass>IPF.Appointment</t:FolderClass></t:CalendarFolder>
<t:Folder><t:FolderId Id="INBOX"/><t:DisplayName>Inbox</t:DisplayName><t:FolderClass>IPF.Note</t:FolderClass></t:Folder>
</t:Folders></s:Body></s:Envelope>"#;
        let f = parse_folders(folders, "MAIN").unwrap();
        assert_eq!(f, vec![("calendar".into(), "Kalender".into()), ("TEAM".into(), "Team".into())]);

        let details = r#"<s:Envelope xmlns:s="x" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types"><s:Body>
<t:CalendarItem><t:ItemId Id="A1"/><t:Body BodyType="Text">Agenda&#13;
line 2</t:Body><t:RequiredAttendees><t:Attendee><t:Mailbox><t:Name>Bob</t:Name><t:EmailAddress>bob@x.org</t:EmailAddress></t:Mailbox><t:ResponseType>Tentative</t:ResponseType></t:Attendee></t:RequiredAttendees></t:CalendarItem>
</s:Body></s:Envelope>"#;
        let mut evs = vec![Event::new(0, Utc::now(), Utc::now())];
        evs[0].remote_id = "A1".into();
        apply_details(details, &mut evs).unwrap();
        assert_eq!(evs[0].description, "Agenda\nline 2");
        assert_eq!(evs[0].attendees[0].email, "bob@x.org");
        assert_eq!(evs[0].attendees[0].status, PartStat::Tentative);

        let fb = r#"<s:Envelope xmlns:s="x" xmlns:m="m" xmlns:t="t"><s:Body><m:FreeBusyResponseArray>
<m:FreeBusyResponse><m:ResponseMessage ResponseClass="Success"/><m:FreeBusyView><t:CalendarEventArray>
<t:CalendarEvent><t:StartTime>2026-12-22T09:00:00</t:StartTime><t:EndTime>2026-12-22T10:00:00</t:EndTime><t:BusyType>Busy</t:BusyType></t:CalendarEvent>
<t:CalendarEvent><t:StartTime>2026-12-22T11:00:00</t:StartTime><t:EndTime>2026-12-22T12:00:00</t:EndTime><t:BusyType>Free</t:BusyType></t:CalendarEvent>
</t:CalendarEventArray></m:FreeBusyView></m:FreeBusyResponse>
<m:FreeBusyResponse><m:ResponseMessage ResponseClass="Error"><m:MessageText>No mailbox</m:MessageText></m:ResponseMessage></m:FreeBusyResponse>
</m:FreeBusyResponseArray></s:Body></s:Envelope>"#;
        let emails = vec!["a@x.org".to_string(), "nobody@x.org".to_string()];
        let r = parse_availability(fb, &emails).unwrap();
        assert_eq!(r[0].1.as_ref().unwrap().len(), 1);
        assert_eq!(r[1].1.as_ref().unwrap_err(), "No mailbox");
        assert!(availability_xml(&emails, Utc::now(), Utc::now()).contains("<t:Address>a@x.org</t:Address>"));
    }

    use super::*;

    #[test]
    fn parses_find_item_reply() {
        let xml = r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<m:FindItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages" xmlns:t="http://schemas.microsoft.com/exchange/services/2006/types">
<m:ResponseMessages><m:FindItemResponseMessage ResponseClass="Success"><m:ResponseCode>NoError</m:ResponseCode>
<m:RootFolder TotalItemsInView="1" IncludesLastItemInRange="true"><t:Items>
<t:CalendarItem><t:ItemId Id="AAMk1" ChangeKey="DwAA"/><t:Subject>Hearing</t:Subject>
<t:Start>2026-12-29T15:00:00Z</t:Start><t:End>2026-12-29T16:30:00Z</t:End><t:IsAllDayEvent>false</t:IsAllDayEvent>
<t:Location>Room 2</t:Location><t:CalendarItemType>Single</t:CalendarItemType><t:MyResponseType>NoResponseReceived</t:MyResponseType>
<t:Organizer><t:Mailbox><t:Name>IHO</t:Name><t:EmailAddress>iho@court.example</t:EmailAddress></t:Mailbox></t:Organizer>
<t:UID>040000008200E00074C5B7101A82E008</t:UID></t:CalendarItem>
</t:Items></m:RootFolder></m:FindItemResponseMessage></m:ResponseMessages></m:FindItemResponse></s:Body></s:Envelope>"#;
        check_errors(xml).unwrap();
        let evs = parse_items(xml).unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].summary, "Hearing");
        assert_eq!(evs[0].remote_id, "AAMk1");
        assert_eq!(evs[0].organizer, "iho@court.example");
        assert_eq!(evs[0].my_status, Some(PartStat::NeedsAction));
        assert_eq!((evs[0].end - evs[0].start).num_minutes(), 90);
    }

    #[test]
    fn reports_errors() {
        let xml = r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>
<m:CreateItemResponse xmlns:m="http://schemas.microsoft.com/exchange/services/2006/messages"><m:ResponseMessages>
<m:CreateItemResponseMessage ResponseClass="Error"><m:MessageText>The request failed schema validation.</m:MessageText></m:CreateItemResponseMessage>
</m:ResponseMessages></m:CreateItemResponse></s:Body></s:Envelope>"#;
        assert!(check_errors(xml).unwrap_err().to_string().contains("schema validation"));
    }

    #[test]
    fn create_xml_is_well_formed() {
        let s = Utc::now();
        let mut e = Event::new(1, s, s + Duration::hours(1));
        e.summary = "Budget <review> & lunch".into();
        e.rrule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=5".into();
        e.reminders = vec![15];
        let x = format!("<root xmlns:t=\"{NS_T}\">{}</root>", create_xml(&e));
        let doc = roxmltree::Document::parse(&x).unwrap();
        assert!(doc.descendants().any(|n| n.tag_name().name() == "NumberedRecurrence"));
        assert!(x.contains("Monday Wednesday"));
    }

    #[tokio::test]
    async fn round_trip_against_fake_server() {
        let Ok(url) = std::env::var("CALVISTA_TEST_EWS") else { return };
        let dir = std::env::temp_dir().join(format!("calvista-ews-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("t.db")).unwrap();
        Ews::connect(&url, "CORP\\alice", "pw123").await.expect("connect");
        assert!(Ews::connect(&url, "CORP\\alice", "wrong").await.is_err());
        let id = store.add_account(&Account {
            id: 0, kind: crate::model::AccountKind::Exchange, name: "alice@corp.example".into(), provider: "Exchange".into(),
            url: normalize_url(&url), username: "CORP\\alice".into(), client_id: String::new(), client_secret: String::new(),
            last_sync: None, last_error: None,
        });
        crate::secrets::set(&store, id, "pw123");
        let acct = store.account(id).unwrap();
        sync(&store, &acct).await.expect("first sync");
        let evs = store.events();
        assert!(evs.iter().any(|e| e.summary == "Hearing - Case 1234" && e.my_status == Some(PartStat::NeedsAction)));
        let h = evs.iter().find(|e| e.summary.starts_with("Hearing")).unwrap();
        assert_eq!(h.description, "Bring the file.");
        assert!(h.attendees.iter().any(|a| a.email == "bob@court.example"));
        let cals: Vec<_> = store.calendars().into_iter().filter(|c| c.account_id == id).collect();
        assert_eq!(cals.len(), 2, "main calendar plus Team");
        let team = cals.iter().find(|c| c.name == "Team").unwrap();
        assert!(store.events_for_calendar(team.id).iter().any(|e| e.summary == "Team lunch"));
        let s2 = Utc::now() + Duration::days(3);
        let mut te = Event::new(team.id, s2, s2 + Duration::hours(1));
        te.summary = "Team retro".into();
        te.dirty = Dirty::Modified;
        store.save_event(&te);
        sync(&store, &acct).await.expect("push to team");
        assert!(store.events_for_calendar(team.id).iter().any(|e| e.summary == "Team retro" && e.remote_id.starts_with("AAMk-")));
        let fb = free_busy(&store, &acct, &["bob@court.example".to_string()], Utc::now(), Utc::now() + Duration::days(30)).await.expect("availability");
        assert_eq!(fb[0].1.as_ref().unwrap().len(), 1);
        let cal = cals.iter().find(|c| c.remote_id == "calendar").unwrap().clone();
        let s = Utc::now() + Duration::days(2);
        let mut e = Event::new(cal.id, s, s + Duration::hours(1));
        e.summary = "Prep call".into();
        e.dirty = Dirty::Modified;
        store.save_event(&e);
        sync(&store, &acct).await.expect("push create");
        let mine = store.events().into_iter().find(|x| x.summary == "Prep call").expect("created on server and pulled back");
        assert!(mine.remote_id.starts_with("AAMk-"));
        let hearing = store.events().into_iter().find(|x| x.summary.starts_with("Hearing")).unwrap();
        rsvp(&store, &acct, &hearing, PartStat::Accepted).await.expect("rsvp");
        sync(&store, &acct).await.unwrap();
        assert_eq!(store.events().into_iter().find(|x| x.summary.starts_with("Hearing")).unwrap().my_status, Some(PartStat::Accepted));
        let mut d = store.events().into_iter().find(|x| x.summary == "Prep call").unwrap();
        d.dirty = Dirty::Deleted;
        store.save_event(&d);
        sync(&store, &acct).await.expect("push delete");
        assert!(store.events().iter().all(|x| x.summary != "Prep call"));

        // Tasks
        let tasks: Vec<_> = store.tasks();
        let brief = tasks.iter().find(|t| t.title == "File the brief").expect("task pulled");
        assert_eq!(brief.notes, "Before noon");
        assert_eq!(brief.due, chrono::NaiveDate::from_ymd_opt(2026, 12, 30));
        let mut b = brief.clone();
        b.done = true;
        b.dirty = Dirty::Modified;
        store.save_task(&b);
        let mut n = crate::model::Task::new(b.list_id, "Call the clerk");
        n.dirty = Dirty::Modified;
        store.save_task(&n);
        sync(&store, &acct).await.expect("push tasks");
        let tasks = store.tasks();
        assert!(tasks.iter().any(|t| t.title == "File the brief" && t.done), "completion reached the server and came back");
        let clerk = tasks.iter().find(|t| t.title == "Call the clerk").expect("new task on server");
        assert!(clerk.remote_id.starts_with("TSK-"));
        let mut d = clerk.clone();
        d.dirty = Dirty::Deleted;
        store.save_task(&d);
        sync(&store, &acct).await.unwrap();
        assert!(store.tasks().iter().all(|t| t.title != "Call the clerk"));

        // Calendars
        create_calendar(&store, &acct, "Hearings").await.expect("create calendar");
        sync(&store, &acct).await.unwrap();
        let h = store.calendars().into_iter().find(|c| c.name == "Hearings").expect("new calendar listed");
        rename_calendar(&store, &acct, &h.remote_id, "Court").await.unwrap();
        sync(&store, &acct).await.unwrap();
        assert!(store.calendars().iter().any(|c| c.name == "Court"));
        delete_calendar(&store, &acct, &h.remote_id).await.unwrap();
        sync(&store, &acct).await.unwrap();
        assert!(store.calendars().iter().all(|c| c.remote_id != h.remote_id));
        assert!(delete_calendar(&store, &acct, "calendar").await.is_err());
        println!("EWS round trip OK");
    }
}
