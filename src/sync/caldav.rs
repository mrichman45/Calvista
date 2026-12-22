//! CalDAV (RFC 4791): iCloud, Nextcloud, ownCloud, Yahoo, GMX, Synology,
//! mailbox.org, Fastmail, Radicale and other servers.

use super::{apply_my_status, dirty_groups, http, window};
use crate::model::{Account, Dirty};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};
use reqwest::header::HeaderMap;
use reqwest::Method;
use chrono::{DateTime, Utc};
use url::Url;

const NS_DAV: &str = "DAV:";
const NS_CAL: &str = "urn:ietf:params:xml:ns:caldav";

pub struct Dav {
    user: String,
    pass: String,
}

#[derive(Debug, Clone)]
pub struct DavCalendar {
    pub href: String,
    pub name: String,
    pub color: Option<u32>,
    pub read_only: bool,
    /// Changes whenever anything in the calendar changes.
    pub ctag: Option<String>,
    pub events: bool,
    pub todos: bool,
}

pub struct Resp {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
    pub url: Url,
}

impl Dav {
    pub fn new(user: &str, pass: &str) -> Self {
        Dav {
            user: user.into(),
            pass: pass.into(),
        }
    }

    pub async fn request(
        &self,
        method: &str,
        url: &Url,
        depth: Option<&str>,
        body: Option<String>,
        extra: &[(&str, String)],
        content_type: &str,
    ) -> Result<Resp> {
        let mut url = url.clone();
        for _ in 0..6 {
            let mut req = http()
                .request(Method::from_bytes(method.as_bytes())?, url.clone())
                .basic_auth(&self.user, Some(&self.pass));
            if let Some(d) = depth {
                req = req.header("Depth", d);
            }
            for (k, v) in extra {
                req = req.header(*k, v);
            }
            if let Some(b) = &body {
                req = req.header("Content-Type", content_type).body(b.clone());
            }
            let resp = req.send().await?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if let Some(loc) = resp.headers().get("location").and_then(|l| l.to_str().ok()) {
                    url = url.join(loc)?;
                    continue;
                }
            }
            let headers = resp.headers().clone();
            let body = resp.text().await.unwrap_or_default();
            if status == 401 {
                bail!("the server rejected the user name or password");
            }
            return Ok(Resp {
                status,
                headers,
                body,
                url,
            });
        }
        bail!("too many redirects")
    }

    async fn propfind(&self, url: &Url, depth: &str, props: &str) -> Result<Resp> {
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/"><d:prop>{props}</d:prop></d:propfind>"#
        );
        self.request("PROPFIND", url, Some(depth), Some(body), &[], "application/xml; charset=utf-8")
            .await
    }

    /// Finds the user's calendars starting from any server URL.
    pub async fn discover(&self, base: &str) -> Result<(Url, Vec<DavCalendar>)> {
        let base = if base.contains("://") {
            base.to_string()
        } else {
            format!("https://{base}")
        };
        let mut start = Url::parse(&base)?;
        if !start.path().ends_with('/') {
            let p = format!("{}/", start.path());
            start.set_path(&p);
        }
        let props = "<d:current-user-principal/><c:calendar-home-set/><d:resourcetype/>";
        let mut candidates = vec![start.clone()];
        if let Ok(wk) = start.join("/.well-known/caldav") {
            candidates.push(wk);
        }
        let mut home: Option<Url> = None;
        let mut principal: Option<Url> = None;
        let mut last_err = anyhow!("no CalDAV service found at {base}");
        for cand in candidates {
            let r = match self.propfind(&cand, "0", props).await {
                Ok(r) => r,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            if r.status != 207 {
                last_err = anyhow!("server answered {} at {}", r.status, cand);
                continue;
            }
            for resp in parse_multistatus(&r.body)? {
                if let Some(h) = resp.prop_href("calendar-home-set") {
                    home = Some(r.url.join(&h)?);
                }
                if let Some(p) = resp.prop_href("current-user-principal") {
                    principal = Some(r.url.join(&p)?);
                }
                if resp.is_calendar() {
                    // The URL itself is a calendar collection.
                    let cal = resp.to_calendar(&r.url)?;
                    return Ok((r.url.clone(), vec![cal]));
                }
            }
            if home.is_some() || principal.is_some() {
                break;
            }
        }
        if home.is_none() {
            let p = principal.ok_or(last_err)?;
            let r = self.propfind(&p, "0", "<c:calendar-home-set/>").await?;
            for resp in parse_multistatus(&r.body)? {
                if let Some(h) = resp.prop_href("calendar-home-set") {
                    home = Some(r.url.join(&h)?);
                }
            }
        }
        let home = home.ok_or_else(|| anyhow!("the server did not report a calendar home"))?;
        let cals = self.list_calendars(&home).await?;
        Ok((home, cals))
    }

    pub async fn list_calendars(&self, home: &Url) -> Result<Vec<DavCalendar>> {
        let r = self
            .propfind(
                home,
                "1",
                "<d:displayname/><d:resourcetype/><cs:getctag/><d:sync-token/><ic:calendar-color/><c:supported-calendar-component-set/><d:current-user-privilege-set/>",
            )
            .await?;
        if r.status != 207 {
            bail!("listing calendars failed with status {}", r.status);
        }
        let mut out = Vec::new();
        for resp in parse_multistatus(&r.body)? {
            if resp.is_calendar() && (resp.supports("VEVENT") || resp.supports("VTODO")) {
                out.push(resp.to_calendar(&r.url)?);
            }
        }
        Ok(out)
    }
}

// ----------------------------------------------------------------------------
// Multistatus parsing

#[derive(Debug, Default)]
struct DavResponse {
    href: String,
    /// (local name, namespace, inner xml as text or child names)
    props: Vec<PropVal>,
}

#[derive(Debug, Default, Clone)]
struct PropVal {
    name: String,
    text: String,
    hrefs: Vec<String>,
    children: Vec<(String, String)>,
    comps: Vec<String>,
}

impl DavResponse {
    fn prop(&self, name: &str) -> Option<&PropVal> {
        self.props.iter().find(|p| p.name == name)
    }
    fn prop_href(&self, name: &str) -> Option<String> {
        self.prop(name).and_then(|p| p.hrefs.first().cloned())
    }
    fn is_calendar(&self) -> bool {
        self.prop("resourcetype")
            .map(|p| p.children.iter().any(|(n, ns)| n == "calendar" && ns == NS_CAL))
            .unwrap_or(false)
    }
    fn supports(&self, comp: &str) -> bool {
        match self.prop("supported-calendar-component-set") {
            Some(p) if !p.comps.is_empty() => p.comps.iter().any(|c| c.eq_ignore_ascii_case(comp)),
            _ => true,
        }
    }
    fn read_only(&self) -> bool {
        match self.prop("current-user-privilege-set") {
            Some(p) if !p.children.is_empty() => !p
                .children
                .iter()
                .any(|(n, _)| n == "write" || n == "write-content" || n == "all" || n == "bind"),
            _ => false,
        }
    }
    fn to_calendar(&self, base: &Url) -> Result<DavCalendar> {
        let href = base.join(&self.href)?.to_string();
        let name = self
            .prop("displayname")
            .map(|p| p.text.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                href.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("Calendar")
                    .to_string()
            });
        let color = self
            .prop("calendar-color")
            .and_then(|p| crate::ics::parse_css_color(p.text.trim()));
        let ctag = self
            .prop("getctag")
            .or_else(|| self.prop("sync-token"))
            .map(|p| p.text.trim().to_string())
            .filter(|s| !s.is_empty());
        Ok(DavCalendar {
            href,
            name,
            color,
            read_only: self.read_only(),
            ctag,
            events: self.supports("VEVENT"),
            todos: self.supports("VTODO"),
        })
    }
}

fn parse_multistatus(xml: &str) -> Result<Vec<DavResponse>> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| anyhow!("bad XML from server: {e}"))?;
    let mut out = Vec::new();
    for resp in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "response" && n.tag_name().namespace() == Some(NS_DAV))
    {
        let mut r = DavResponse::default();
        for c in resp.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "href" => r.href = c.text().unwrap_or("").trim().to_string(),
                "propstat" => {
                    let ok = c
                        .children()
                        .find(|s| s.tag_name().name() == "status")
                        .and_then(|s| s.text())
                        .map(|t| t.contains(" 200"))
                        .unwrap_or(true);
                    if !ok {
                        continue;
                    }
                    if let Some(prop) = c.children().find(|p| p.tag_name().name() == "prop") {
                        for p in prop.children().filter(|p| p.is_element()) {
                            let mut v = PropVal {
                                name: p.tag_name().name().to_string(),
                                ..Default::default()
                            };
                            v.text = p
                                .descendants()
                                .filter(|d| d.is_text())
                                .filter_map(|d| d.text())
                                .collect::<Vec<_>>()
                                .join("");
                            for d in p.descendants().filter(|d| d.is_element() && *d != p) {
                                let n = d.tag_name().name().to_string();
                                if n == "href" {
                                    v.hrefs.push(d.text().unwrap_or("").trim().to_string());
                                }
                                if n == "comp" {
                                    if let Some(name) = d.attribute("name") {
                                        v.comps.push(name.to_string());
                                    }
                                }
                                v.children
                                    .push((n, d.tag_name().namespace().unwrap_or("").to_string()));
                            }
                            r.props.push(v);
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(r);
    }
    Ok(out)
}

// ----------------------------------------------------------------------------
// Account setup and sync

/// Validates the credentials and finds calendars. Returns the calendar home URL.
pub async fn connect(url: &str, user: &str, pass: &str) -> Result<(String, Vec<DavCalendar>)> {
    let dav = Dav::new(user, pass);
    let (home, cals) = dav.discover(url).await?;
    Ok((home.to_string(), cals))
}

pub async fn sync(store: &Store, account: &Account) -> Result<()> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    let dav = Dav::new(&account.username, &pass);
    let home = Url::parse(&account.url)?;
    let cals = match dav.list_calendars(&home).await {
        Ok(c) => c,
        Err(_) => dav.discover(&account.url).await?.1,
    };
    let mut keep = Vec::new();
    for c in cals.iter().filter(|c| c.events) {
        store.upsert_calendar(account.id, &c.href, &c.name, c.color.unwrap_or(0x1E88E5), c.read_only);
        keep.push(c.href.clone());
    }
    if !cals.is_empty() {
        store.prune_calendars(account.id, &keep);
    }
    let my_addr = if account.username.contains('@') {
        account.username.clone()
    } else {
        String::new()
    };
    for cal in store.calendars().into_iter().filter(|c| c.account_id == account.id) {
        let cal_url = Url::parse(&cal.remote_id)?;
        let mut pushed = false;
        if !cal.read_only && store.has_dirty_in(cal.id) {
            push(&dav, store, cal.id, &cal_url).await?;
            pushed = true;
        }
        // Fast path: nothing changed on the server since the last sync.
        let server_tag = cals.iter().find(|c| c.href == cal.remote_id).and_then(|c| c.ctag.clone());
        if !pushed && server_tag.is_some() && server_tag == store.sync_token(cal.id) {
            continue;
        }
        let mut fresh = fetch(&dav, &cal_url).await?;
        for e in fresh.iter_mut() {
            apply_my_status(e, &my_addr);
        }
        store.replace_remote_events(cal.id, fresh);
        // After our own upload the tag changed; read it again next time.
        store.set_sync_token(cal.id, if pushed { None } else { server_tag.as_deref() });
    }
    let r = sync_todos(&dav, store, account, &cals).await;
    super::record_task_result(store, account.id, r);
    Ok(())
}

async fn sync_todos(dav: &Dav, store: &Store, account: &Account, cals: &[DavCalendar]) -> Result<()> {
    let mut keep = Vec::new();
    for c in cals.iter().filter(|c| c.todos && !c.read_only) {
        keep.push(c.href.clone());
        let list_id = store.upsert_task_list(account.id, &c.href, &c.name);
        let base = Url::parse(&c.href)?;
        for t in store.tasks().into_iter().filter(|t| t.list_id == list_id && t.dirty != Dirty::Clean) {
            if t.dirty == Dirty::Deleted {
                if !t.remote_id.is_empty() {
                    dav.request("DELETE", &Url::parse(&t.remote_id)?, None, None, &[], "").await?;
                }
                store.delete_task_row(t.id);
                continue;
            }
            let (url, hdr) = if t.remote_id.is_empty() {
                let safe: String = t.uid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
                (base.join(&format!("{safe}.ics"))?, vec![("If-None-Match", "*".to_string())])
            } else {
                (Url::parse(&t.remote_id)?, vec![])
            };
            let r = dav
                .request("PUT", &url, None, Some(crate::ics::serialize_todo(&t)), &hdr, "text/calendar; charset=utf-8")
                .await?;
            if !(200..300).contains(&r.status) {
                bail!("saving the task \"{}\" failed with status {}", t.title, r.status);
            }
            let mut done = t.clone();
            done.remote_id = url.to_string();
            done.dirty = Dirty::Clean;
            store.save_task(&done);
        }
        let body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VTODO"/></c:comp-filter></c:filter>
</c:calendar-query>"#;
        let r = dav
            .request("REPORT", &base, Some("1"), Some(body.to_string()), &[], "application/xml; charset=utf-8")
            .await?;
        if r.status != 207 {
            continue;
        }
        let mut fresh = Vec::new();
        for resp in parse_multistatus(&r.body)? {
            let Some(data) = resp.prop("calendar-data") else { continue };
            let href = r.url.join(&resp.href)?.to_string();
            for mut t in crate::ics::parse_todos(&data.text) {
                t.remote_id = href.clone();
                fresh.push(t);
            }
        }
        store.replace_tasks(list_id, fresh);
    }
    store.prune_task_lists(account.id, &keep);
    Ok(())
}

async fn fetch(dav: &Dav, cal_url: &Url) -> Result<Vec<crate::model::Event>> {
    let (from, to) = window();
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT">
    <c:time-range start="{}" end="{}"/>
  </c:comp-filter></c:comp-filter></c:filter>
</c:calendar-query>"#,
        from.format("%Y%m%dT%H%M%SZ"),
        to.format("%Y%m%dT%H%M%SZ")
    );
    let r = dav
        .request("REPORT", cal_url, Some("1"), Some(body), &[], "application/xml; charset=utf-8")
        .await?;
    if r.status != 207 {
        bail!("reading events failed with status {}", r.status);
    }
    let mut out = Vec::new();
    for resp in parse_multistatus(&r.body)? {
        let Some(data) = resp.prop("calendar-data") else { continue };
        let href = r.url.join(&resp.href)?.to_string();
        let etag = resp.prop("getetag").map(|p| p.text.trim().to_string()).unwrap_or_default();
        for mut e in crate::ics::parse(&data.text) {
            e.remote_id = href.clone();
            e.etag = etag.clone();
            out.push(e);
        }
    }
    Ok(out)
}

async fn push(dav: &Dav, store: &Store, cal_id: i64, cal_url: &Url) -> Result<()> {
    for (uid, rows) in dirty_groups(store, cal_id) {
        let master = rows.iter().find(|e| e.recurrence_id.is_none());
        let remote = rows.iter().map(|e| e.remote_id.clone()).find(|r| !r.is_empty());
        let etag = rows.iter().map(|e| e.etag.clone()).find(|r| !r.is_empty());
        let deleting = master.map(|m| m.dirty == Dirty::Deleted).unwrap_or(false);
        if deleting {
            if let Some(href) = &remote {
                let url = Url::parse(href)?;
                let mut hdr = vec![];
                if let Some(t) = &etag {
                    hdr.push(("If-Match", t.clone()));
                }
                let mut r = dav.request("DELETE", &url, None, None, &hdr, "").await?;
                if r.status == 412 {
                    r = dav.request("DELETE", &url, None, None, &[], "").await?;
                }
                if !(200..300).contains(&r.status) && r.status != 404 && r.status != 410 {
                    bail!("deleting \"{}\" failed with status {}", master.unwrap().summary, r.status);
                }
            }
            for e in &rows {
                store.delete_event_row(e.id);
            }
            continue;
        }
        let keep: Vec<&crate::model::Event> = rows.iter().filter(|e| e.dirty != Dirty::Deleted).collect();
        if keep.is_empty() {
            continue;
        }
        let ics = crate::ics::serialize(&keep);
        let (url, hdr) = match &remote {
            Some(h) => {
                let mut hdr = vec![];
                if let Some(t) = &etag {
                    hdr.push(("If-Match", t.clone()));
                }
                (Url::parse(h)?, hdr)
            }
            None => {
                let safe: String = uid
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
                    .collect();
                (cal_url.join(&format!("{safe}.ics"))?, vec![("If-None-Match", "*".to_string())])
            }
        };
        let mut r = dav
            .request("PUT", &url, None, Some(ics.clone()), &hdr, "text/calendar; charset=utf-8")
            .await?;
        if r.status == 412 {
            // Changed on the server meanwhile: last write wins.
            r = dav
                .request("PUT", &url, None, Some(ics), &[], "text/calendar; charset=utf-8")
                .await?;
        }
        if !(200..300).contains(&r.status) {
            bail!("saving \"{}\" failed with status {}: {}", keep[0].summary, r.status, r.body.chars().take(200).collect::<String>());
        }
        let new_etag = r
            .headers
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        for e in &rows {
            if e.dirty == Dirty::Deleted {
                store.delete_event_row(e.id);
            } else {
                store.mark_clean(e.id, url.as_str(), &new_etag);
            }
        }
    }
    Ok(())
}

// ----------------------------------------------------------------------------
// Calendar management

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub async fn create_calendar(store: &Store, account: &Account, name: &str, color: u32) -> Result<()> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    let dav = Dav::new(&account.username, &pass);
    let home = Url::parse(&account.url)?;
    let url = home.join(&format!("{}/", uuid::Uuid::new_v4()))?;
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<c:mkcalendar xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ic="http://apple.com/ns/ical/">
  <d:set><d:prop>
    <d:displayname>{}</d:displayname>
    <ic:calendar-color>#{:06X}FF</ic:calendar-color>
    <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
  </d:prop></d:set>
</c:mkcalendar>"#,
        xml_escape(name),
        color
    );
    let r = dav.request("MKCALENDAR", &url, None, Some(body), &[], "application/xml; charset=utf-8").await?;
    if !(200..300).contains(&r.status) {
        bail!("the server refused to create the calendar (status {})", r.status);
    }
    Ok(())
}

pub async fn rename_calendar(store: &Store, account: &Account, href: &str, name: &str) -> Result<()> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    let dav = Dav::new(&account.username, &pass);
    let body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<d:propertyupdate xmlns:d="DAV:"><d:set><d:prop><d:displayname>{}</d:displayname></d:prop></d:set></d:propertyupdate>"#,
        xml_escape(name)
    );
    let r = dav
        .request("PROPPATCH", &Url::parse(href)?, None, Some(body), &[], "application/xml; charset=utf-8")
        .await?;
    if !(200..300).contains(&r.status) || r.body.contains(" 403") || r.body.contains(" 409") {
        bail!("the server refused to rename the calendar");
    }
    Ok(())
}

pub async fn delete_calendar(store: &Store, account: &Account, href: &str) -> Result<()> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    let dav = Dav::new(&account.username, &pass);
    let r = dav.request("DELETE", &Url::parse(href)?, None, None, &[], "").await?;
    if !(200..300).contains(&r.status) && r.status != 404 {
        bail!("the server refused to delete the calendar (status {})", r.status);
    }
    Ok(())
}


/// The scheduling outbox and the user's own address (RFC 6638).
async fn outbox(dav: &Dav, home: &Url) -> Result<(Url, String)> {
    let first_href = |xml: &str, prop: &str, want_mailto: bool| -> Option<String> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        let p = doc.descendants().find(|n| n.tag_name().name() == prop)?;
        p.descendants()
            .filter(|n| n.tag_name().name() == "href")
            .filter_map(|n| n.text())
            .map(|t| t.trim().to_string())
            .find(|t| !want_mailto || t.to_ascii_lowercase().starts_with("mailto:"))
    };
    let r = dav.propfind(home, "0", "<d:current-user-principal/>").await?;
    let principal = first_href(&r.body, "current-user-principal", false)
        .and_then(|h| r.url.join(&h).ok())
        .ok_or_else(|| anyhow!("the server didn't report who you are"))?;
    let r = dav.propfind(&principal, "0", "<c:schedule-outbox-URL/><c:calendar-user-address-set/>").await?;
    let out = first_href(&r.body, "schedule-outbox-URL", false)
        .and_then(|h| r.url.join(&h).ok())
        .ok_or_else(|| anyhow!("this server doesn't share free/busy times"))?;
    let me = first_href(&r.body, "calendar-user-address-set", true).unwrap_or_default();
    Ok((out, me))
}

pub fn freebusy_request(me: &str, emails: &[String], from: DateTime<Utc>, to: DateTime<Utc>) -> String {
    let f = |d: DateTime<Utc>| d.format("%Y%m%dT%H%M%SZ").to_string();
    let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Calvista//EN\r\nMETHOD:REQUEST\r\nBEGIN:VFREEBUSY\r\n");
    s.push_str(&format!("UID:{}\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\n", uuid::Uuid::new_v4(), f(Utc::now()), f(from), f(to)));
    if !me.is_empty() {
        s.push_str(&format!("ORGANIZER:{me}\r\n"));
    }
    for e in emails {
        s.push_str(&format!("ATTENDEE:mailto:{e}\r\n"));
    }
    s.push_str("END:VFREEBUSY\r\nEND:VCALENDAR\r\n");
    s
}

fn parse_period(p: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let (a, b) = p.trim().split_once('/')?;
    let t = |x: &str| chrono::NaiveDateTime::parse_from_str(x.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok().map(|n| n.and_utc());
    let start = t(a)?;
    let end = if b.starts_with('P') || b.starts_with("+P") {
        start + crate::ics::parse_duration(b.trim_start_matches('+'))?
    } else {
        t(b)?
    };
    Some((start, end))
}

pub fn parse_schedule_response(xml: &str, emails: &[String]) -> Result<crate::sync::ews::FreeBusy> {
    let doc = roxmltree::Document::parse(xml)?;
    let mut out = Vec::new();
    for r in doc.descendants().filter(|n| n.tag_name().name() == "response") {
        let who = r
            .descendants()
            .find(|n| n.tag_name().name() == "recipient")
            .and_then(|n| n.descendants().filter_map(|c| c.text()).map(str::trim).find(|t| !t.is_empty()))
            .unwrap_or("")
            .trim_start_matches("mailto:")
            .trim_start_matches("MAILTO:")
            .to_string();
        let status = r.descendants().find(|n| n.tag_name().name() == "request-status").and_then(|n| n.text()).unwrap_or("2.0");
        if !status.trim().starts_with('2') {
            let msg = status.split(';').nth(1).unwrap_or("not available").trim().to_string();
            out.push((who, Err(msg)));
            continue;
        }
        let data = r.descendants().find(|n| n.tag_name().name() == "calendar-data").and_then(|n| n.text()).unwrap_or("");
        let mut busy = Vec::new();
        for line in crate::ics::unfold(data) {
            let Some(rest) = line.strip_prefix("FREEBUSY") else { continue };
            let (params, value) = rest.split_once(':').unwrap_or(("", rest));
            if params.to_ascii_uppercase().contains("FBTYPE=FREE") {
                continue;
            }
            busy.extend(value.split(',').filter_map(parse_period));
        }
        out.push((who, Ok(busy)));
    }
    // Keep the order the user typed.
    out.sort_by_key(|(w, _)| emails.iter().position(|e| e.eq_ignore_ascii_case(w)).unwrap_or(usize::MAX));
    Ok(out)
}

pub async fn free_busy(store: &Store, account: &Account, emails: &[String], from: DateTime<Utc>, to: DateTime<Utc>) -> Result<crate::sync::ews::FreeBusy> {
    let pass = crate::secrets::get(store, account.id).unwrap_or_default();
    let dav = Dav::new(&account.username, &pass);
    let home = Url::parse(&account.url)?;
    let (out, me) = outbox(&dav, &home).await?;
    let mut extra = vec![];
    if !me.is_empty() {
        extra.push(("Originator", me.clone()));
    }
    for e in emails {
        extra.push(("Recipient", format!("mailto:{e}")));
    }
    let r = dav
        .request("POST", &out, None, Some(freebusy_request(&me, emails, from, to)), &extra, "text/calendar; charset=utf-8; method=REQUEST")
        .await?;
    if !(200..300).contains(&r.status) {
        bail!("this server doesn't share free/busy times (it answered {})", r.status);
    }
    parse_schedule_response(&r.body, emails)
}

#[cfg(test)]
mod fb_tests {
    use super::*;
    #[test]
    fn freebusy_parsing() {
        let emails = vec!["bob@x.org".to_string(), "eve@x.org".to_string()];
        let req = freebusy_request("mailto:me@x.org", &emails, Utc::now(), Utc::now());
        assert!(req.contains("ATTENDEE:mailto:eve@x.org") && req.contains("METHOD:REQUEST"));
        let xml = r#"<?xml version="1.0"?><C:schedule-response xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
<C:response><C:recipient><D:href>mailto:eve@x.org</D:href></C:recipient><C:request-status>3.7;Invalid calendar user</C:request-status></C:response>
<C:response><C:recipient><D:href>mailto:bob@x.org</D:href></C:recipient><C:request-status>2.0;Success</C:request-status>
<C:calendar-data>BEGIN:VCALENDAR
BEGIN:VFREEBUSY
FREEBUSY;FBTYPE=BUSY:20261222T090000Z/20261222T100000Z,20261222T140000Z/PT30M
FREEBUSY;FBTYPE=FREE:20261222T110000Z/20261222T120000Z
END:VFREEBUSY
END:VCALENDAR
</C:calendar-data></C:response></C:schedule-response>"#;
        let r = parse_schedule_response(xml, &emails).unwrap();
        assert_eq!(r[0].0, "bob@x.org");
        let b = r[0].1.as_ref().unwrap();
        assert_eq!(b.len(), 2);
        assert_eq!(b[1].1 - b[1].0, chrono::Duration::minutes(30));
        assert_eq!(r[1].1.as_ref().unwrap_err(), "Invalid calendar user");
    }
}

#[cfg(test)]
mod live_tests {
    //! Runs against a local CalDAV server when CALVISTA_TEST_DAV is set,
    //! e.g. CALVISTA_TEST_DAV=http://127.0.0.1:5232/|user|pass
    use super::*;
    use crate::model::{AccountKind, Event};
    use chrono::{Duration, TimeZone, Utc};

    #[tokio::test]
    async fn round_trip() {
        let Ok(cfg) = std::env::var("CALVISTA_TEST_DAV") else { return };
        let parts: Vec<&str> = cfg.split('|').collect();
        let (url, user, pass) = (parts[0], parts[1], parts[2]);
        let dir = std::env::temp_dir().join(format!("calvista-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("t.db")).unwrap();

        let (home, cals) = connect(url, user, pass).await.expect("discovery");
        println!("home={home} cals={cals:?}");
        assert!(!cals.is_empty());
        let id = store.add_account(&Account {
            id: 0, kind: AccountKind::CalDav, name: user.into(), provider: "Test".into(), url: home,
            username: user.into(), client_id: String::new(), client_secret: String::new(), last_sync: None, last_error: None,
        });
        crate::secrets::set(&store, id, pass);
        let acct = store.account(id).unwrap();
        sync(&store, &acct).await.expect("first sync");
        let evs = store.events();
        println!("pulled {} rows: {:?}", evs.len(), evs.iter().map(|e| (&e.summary, &e.rrule, e.my_status)).collect::<Vec<_>>());
        let standup = evs.iter().find(|e| e.summary == "Team standup").expect("standup pulled");
        assert_eq!(standup.my_status, Some(crate::model::PartStat::NeedsAction));
        let cal = store.calendars()[0].clone();
        assert_eq!(cal.name, "Work");
        assert_eq!(cal.color, 0xE53935);

        // Create a new event locally and push it.
        let s = Utc.with_ymd_and_hms(2026, 12, 22, 15, 0, 0).unwrap();
        let mut e = Event::new(cal.id, s, s + Duration::hours(1));
        e.summary = "Dentist, 2nd floor".into();
        e.tzid = "America/New_York".into();
        e.reminders = vec![30];
        e.dirty = Dirty::Modified;
        store.save_event(&e);
        sync(&store, &acct).await.expect("push new");
        let mine = store.events().into_iter().find(|x| x.summary == "Dentist, 2nd floor").expect("still there");
        assert_eq!(mine.dirty, Dirty::Clean);
        assert!(mine.remote_id.ends_with(".ics"), "{}", mine.remote_id);
        assert_eq!(mine.reminders, vec![30]);

        // Exception + exdate on the recurring series.
        let mut master = store.events().into_iter().find(|x| x.uid == "standup-1").unwrap();
        let tz: chrono_tz::Tz = "America/New_York".parse().unwrap();
        let skip = tz.with_ymd_and_hms(2026, 12, 23, 9, 30, 0).unwrap().with_timezone(&Utc);
        let moved = tz.with_ymd_and_hms(2026, 12, 21, 9, 30, 0).unwrap().with_timezone(&Utc);
        master.exdates.push(skip);
        master.dirty = Dirty::Modified;
        store.save_event(&master);
        let mut ex = master.clone();
        ex.id = 0;
        ex.rrule.clear();
        ex.exdates.clear();
        ex.recurrence_id = Some(moved);
        ex.start = moved + Duration::hours(1);
        ex.end = ex.start + Duration::minutes(15);
        ex.summary = "Team standup (late)".into();
        ex.dirty = Dirty::Modified;
        store.save_event(&ex);
        sync(&store, &acct).await.expect("push exception");
        let rows: Vec<Event> = store.events().into_iter().filter(|x| x.uid == "standup-1").collect();
        assert_eq!(rows.len(), 2, "master + exception after re-pull");
        let m = rows.iter().find(|r| r.recurrence_id.is_none()).unwrap();
        assert_eq!(m.exdates.len(), 1);
        let cals_map: std::collections::HashMap<i64, crate::model::Calendar> = store.calendars().into_iter().map(|c| (c.id, c)).collect();
        let lc = std::collections::HashMap::new();
        let ctx = crate::recur::ColorCtx { calendars: &cals_map, local_colors: &lc };
        let week = crate::recur::occurrences(&store.events(), &ctx, chrono::NaiveDate::from_ymd_opt(2026,12,21).unwrap(), chrono::NaiveDate::from_ymd_opt(2026,12,27).unwrap());
        let titles: Vec<String> = week.iter().map(|o| format!("{} {}", o.start.format("%a %H:%M"), o.title)).collect();
        println!("week: {titles:?}");
        assert!(titles.iter().any(|t| t.contains("(late)")));
        assert_eq!(week.iter().filter(|o| o.title.starts_with("Team standup")).count(), 2, "Mon (moved) + Fri; Wed skipped");

        // Delete the dentist event.
        let mut d = store.events().into_iter().find(|x| x.summary == "Dentist, 2nd floor").unwrap();
        d.dirty = Dirty::Deleted;
        store.save_event(&d);
        sync(&store, &acct).await.expect("push delete");
        assert!(store.events().iter().all(|x| x.summary != "Dentist, 2nd floor"));
        println!("OK");
    }

    #[tokio::test]
    async fn calendar_management() {
        let Ok(cfg) = std::env::var("CALVISTA_TEST_DAV") else { return };
        let parts: Vec<&str> = cfg.split('|').collect();
        let (url, user, pass) = (parts[0], parts[1], parts[2]);
        let dir = std::env::temp_dir().join(format!("calvista-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = Store::open(dir.join("t.db")).unwrap();
        let (home, _) = connect(url, user, pass).await.unwrap();
        let id = store.add_account(&Account {
            id: 0, kind: AccountKind::CalDav, name: user.into(), provider: "Test".into(), url: home,
            username: user.into(), client_id: String::new(), client_secret: String::new(), last_sync: None, last_error: None,
        });
        crate::secrets::set(&store, id, pass);
        let acct = store.account(id).unwrap();
        create_calendar(&store, &acct, "Hearings & Calls", 0x8E24AA).await.expect("create");
        sync(&store, &acct).await.unwrap();
        let cal = store.calendars().into_iter().find(|c| c.name == "Hearings & Calls").expect("created calendar visible after sync");
        assert_eq!(cal.color, 0x8E24AA);
        rename_calendar(&store, &acct, &cal.remote_id, "Hearings").await.expect("rename");
        sync(&store, &acct).await.unwrap();
        assert!(store.calendars().iter().any(|c| c.name == "Hearings"));
        delete_calendar(&store, &acct, &cal.remote_id).await.expect("delete");
        sync(&store, &acct).await.unwrap();
        assert!(!store.calendars().iter().any(|c| c.remote_id == cal.remote_id));
        println!("calendar management OK");
        // Radicale has no scheduling outbox: the user should get a plain explanation.
        let err = free_busy(&store, &acct, &["bob@example.com".to_string()], Utc::now(), Utc::now() + Duration::days(1)).await.unwrap_err();
        assert!(err.to_string().contains("free/busy"), "{err}");
    }
}
