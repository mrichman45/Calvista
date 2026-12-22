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
        check_errors(&text)?;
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

pub async fn sync(store: &Store, account: &Account) -> Result<()> {
    let ews = session(store, account).await?;
    let cal = store.upsert_calendar(account.id, "calendar", "Calendar", 0x0078D4, false);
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
                        r#"<m:CreateItem SendMeetingInvitations="SendToAllAndSaveCopy"><m:SavedItemFolderId><t:DistinguishedFolderId Id="calendar"/></m:SavedItemFolderId><m:Items>{}</m:Items></m:CreateItem>"#,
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
<m:ParentFolderIds><t:DistinguishedFolderId Id="calendar"/></m:ParentFolderIds></m:FindItem>"#,
        from.format("%Y-%m-%dT%H:%M:%SZ"),
        to.format("%Y-%m-%dT%H:%M:%SZ")
    );
    let xml = ews.call(&body).await?;
    let mut fresh = parse_items(&xml)?;
    for e in fresh.iter_mut() {
        if e.organizer.eq_ignore_ascii_case(&account.name) {
            e.my_status = None;
        }
        if let Some(s) = e.my_status {
            if !account.name.is_empty() {
                e.attendees.push(Attendee { email: account.name.clone(), name: String::new(), status: s });
            }
        }
    }
    store.replace_remote_events(cal, fresh);
    Ok(())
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

#[cfg(test)]
mod tests {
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
        let cal = store.calendars().into_iter().find(|c| c.account_id == id).unwrap();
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
        let mut d = mine.clone();
        d.dirty = Dirty::Deleted;
        store.save_event(&d);
        sync(&store, &acct).await.expect("push delete");
        assert!(store.events().iter().all(|x| x.summary != "Prep call"));
        println!("EWS round trip OK");
    }
}
