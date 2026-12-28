//! SQLite offline cache: accounts, calendars, events, settings.

use crate::model::*;
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Store")
    }
}

pub fn data_dir() -> PathBuf {
    let d = dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("calvista");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn ts(dt: DateTime<Utc>) -> i64 {
    dt.timestamp()
}
fn from_ts(v: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(v, 0).single().unwrap_or_else(Utc::now)
}

const EVENT_COLS: &str = "id, calendar_id, uid, remote_id, etag, summary, location, description, start, end, all_day, tzid, rrule, exdates, recurrence_id, series_id, color, organizer, attendees, reminders, cancelled, my_status, push_target, dirty, meeting_url, add_meeting";

fn row_to_event(r: &Row) -> rusqlite::Result<Event> {
    let exdates: String = r.get(13)?;
    let exdates: Vec<i64> = serde_json::from_str(&exdates).unwrap_or_default();
    let attendees: String = r.get(18)?;
    let reminders: String = r.get(19)?;
    let my_status: Option<String> = r.get(21)?;
    Ok(Event {
        id: r.get(0)?,
        calendar_id: r.get(1)?,
        uid: r.get(2)?,
        remote_id: r.get(3)?,
        etag: r.get(4)?,
        summary: r.get(5)?,
        location: r.get(6)?,
        description: r.get(7)?,
        start: from_ts(r.get(8)?),
        end: from_ts(r.get(9)?),
        all_day: r.get::<_, i64>(10)? != 0,
        tzid: r.get(11)?,
        rrule: r.get(12)?,
        exdates: exdates.into_iter().map(from_ts).collect(),
        recurrence_id: r.get::<_, Option<i64>>(14)?.map(from_ts),
        series_id: r.get(15)?,
        color: r.get::<_, Option<i64>>(16)?.map(|c| c as u32),
        organizer: r.get(17)?,
        attendees: serde_json::from_str(&attendees).unwrap_or_default(),
        reminders: serde_json::from_str(&reminders).unwrap_or_default(),
        cancelled: r.get::<_, i64>(20)? != 0,
        my_status: my_status.and_then(|s| serde_json::from_str(&s).ok()),
        push_target: r.get(22)?,
        dirty: Dirty::from_i64(r.get(23)?),
        meeting_url: r.get::<_, Option<String>>(24)?.unwrap_or_default(),
        add_meeting: r.get::<_, Option<i64>>(25)?.unwrap_or(0) != 0,
    })
}

fn row_to_account(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        kind: AccountKind::parse(&r.get::<_, String>(1)?),
        name: r.get(2)?,
        provider: r.get(3)?,
        url: r.get(4)?,
        username: r.get(5)?,
        client_id: r.get(6)?,
        client_secret: r.get(7)?,
        last_sync: r.get::<_, Option<i64>>(8)?.map(from_ts),
        last_error: r.get(9)?,
    })
}

impl Store {
    // ------------------------------------------------------------ notes
    pub fn notes(&self) -> Vec<crate::model::Note> {
        let c = self.c();
        // Older notes get their key the first time they're read.
        let _ = c.execute("UPDATE notes SET key = lower(hex(randomblob(8))) WHERE key = ''", []);
        let Ok(mut st) = c.prepare("SELECT id, text, color, pinned, updated, key FROM notes ORDER BY pinned DESC, updated DESC") else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(crate::model::Note {
                id: r.get(0)?,
                text: r.get(1)?,
                color: r.get::<_, i64>(2)? as u32,
                pinned: r.get::<_, i64>(3)? != 0,
                updated: r.get(4)?,
                key: r.get(5)?,
            })
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }

    pub fn add_note(&self, text: &str, color: u32) -> i64 {
        self.add_note_with_key(text, color, &uuid::Uuid::new_v4().simple().to_string()[..16])
    }

    pub fn add_note_with_key(&self, text: &str, color: u32, key: &str) -> i64 {
        let c = self.c();
        let _ = c.execute(
            "INSERT INTO notes(text, color, pinned, updated, key) VALUES(?1, ?2, 0, ?3, ?4)",
            rusqlite::params![text, color as i64, chrono::Utc::now().timestamp(), key],
        );
        c.last_insert_rowid()
    }

    /// Puts a note back (after "Undo"), with its old id.
    pub fn restore_note(&self, n: &crate::model::Note) {
        let _ = self.c().execute(
            "INSERT OR REPLACE INTO notes(id, text, color, pinned, updated, key) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![n.id, n.text, n.color as i64, n.pinned as i64, n.updated, n.key],
        );
    }

    pub fn set_note_text(&self, id: i64, text: &str) {
        let _ = self.c().execute(
            "UPDATE notes SET text = ?2, updated = ?3 WHERE id = ?1",
            rusqlite::params![id, text, chrono::Utc::now().timestamp()],
        );
    }

    pub fn set_note_color(&self, id: i64, color: u32) {
        let _ = self.c().execute("UPDATE notes SET color = ?2 WHERE id = ?1", rusqlite::params![id, color as i64]);
    }

    pub fn set_note_pinned(&self, id: i64, pinned: bool) {
        let _ = self.c().execute("UPDATE notes SET pinned = ?2 WHERE id = ?1", rusqlite::params![id, pinned as i64]);
    }

    pub fn delete_note(&self, id: i64) {
        let _ = self.c().execute("DELETE FROM notes WHERE id = ?1", [id]);
    }

    pub fn open_default() -> anyhow::Result<Self> {
        Self::open(data_dir().join("calvista.db"))
    }

    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let conn = Connection::open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS accounts(
                id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, provider TEXT NOT NULL,
                url TEXT NOT NULL, username TEXT NOT NULL, client_id TEXT NOT NULL, client_secret TEXT NOT NULL,
                last_sync INTEGER, last_error TEXT);
             CREATE TABLE IF NOT EXISTS calendars(
                id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
                remote_id TEXT NOT NULL, name TEXT NOT NULL, color INTEGER NOT NULL, visible INTEGER NOT NULL,
                read_only INTEGER NOT NULL, UNIQUE(account_id, remote_id));
             CREATE TABLE IF NOT EXISTS events(
                id INTEGER PRIMARY KEY, calendar_id INTEGER NOT NULL REFERENCES calendars(id) ON DELETE CASCADE,
                uid TEXT NOT NULL, remote_id TEXT NOT NULL, etag TEXT NOT NULL, summary TEXT NOT NULL,
                location TEXT NOT NULL, description TEXT NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL,
                all_day INTEGER NOT NULL, tzid TEXT NOT NULL, rrule TEXT NOT NULL, exdates TEXT NOT NULL,
                recurrence_id INTEGER, series_id TEXT NOT NULL, color INTEGER, organizer TEXT NOT NULL,
                attendees TEXT NOT NULL, reminders TEXT NOT NULL, cancelled INTEGER NOT NULL, my_status TEXT,
                push_target TEXT NOT NULL, dirty INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS events_cal ON events(calendar_id);
             CREATE INDEX IF NOT EXISTS events_uid ON events(uid);
             CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS secrets(account_id INTEGER PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS local_colors(uid TEXT PRIMARY KEY, color INTEGER NOT NULL);",
        )?;
        // Added in 1.1: per-calendar change token (Google syncToken / CalDAV ctag).
        let _ = conn.execute("ALTER TABLE calendars ADD COLUMN sync_token TEXT", []);
        // Added in 1.2: tasks.
        let _ = conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS task_lists(
                id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, remote_id TEXT NOT NULL, name TEXT NOT NULL,
                UNIQUE(account_id, remote_id));
             CREATE TABLE IF NOT EXISTS tasks(
                id INTEGER PRIMARY KEY, list_id INTEGER NOT NULL, uid TEXT NOT NULL, remote_id TEXT NOT NULL,
                etag TEXT NOT NULL, title TEXT NOT NULL, notes TEXT NOT NULL, due TEXT, done INTEGER NOT NULL,
                completed INTEGER, dirty INTEGER NOT NULL);",
        );
        // Added in 1.6: sticky notes.
        let _ = conn.execute(
            "CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, text TEXT NOT NULL, color INTEGER NOT NULL, pinned INTEGER NOT NULL, updated INTEGER NOT NULL)",
            [],
        );
        // 1.7: a lasting key per note, for single-note desktop widgets.
        let _ = conn.execute("ALTER TABLE notes ADD COLUMN key TEXT NOT NULL DEFAULT ''", []);
        // Added in 1.2: video-call links.
        let _ = conn.execute("ALTER TABLE events ADD COLUMN meeting_url TEXT", []);
        let _ = conn.execute("ALTER TABLE events ADD COLUMN add_meeting INTEGER", []);
        Ok(Store {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---------- settings ----------
    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.c()
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }
    pub fn set_setting(&self, key: &str, value: &str) {
        let _ = self.c().execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        );
    }

    // ---------- secrets (fallback when no keyring is available) ----------
    pub fn get_secret_fallback(&self, account_id: i64) -> Option<String> {
        self.c()
            .query_row("SELECT value FROM secrets WHERE account_id=?1", [account_id], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }
    pub fn set_secret_fallback(&self, account_id: i64, value: &str) {
        let _ = self.c().execute(
            "INSERT INTO secrets(account_id,value) VALUES(?1,?2) ON CONFLICT(account_id) DO UPDATE SET value=excluded.value",
            params![account_id, value],
        );
    }
    pub fn delete_secret_fallback(&self, account_id: i64) {
        let _ = self.c().execute("DELETE FROM secrets WHERE account_id=?1", [account_id]);
    }

    // ---------- accounts ----------
    pub fn accounts(&self) -> Vec<Account> {
        let c = self.c();
        let mut st = c
            .prepare("SELECT id,kind,name,provider,url,username,client_id,client_secret,last_sync,last_error FROM accounts ORDER BY id")
            .unwrap();
        st.query_map([], row_to_account).unwrap().filter_map(Result::ok).collect()
    }
    pub fn account(&self, id: i64) -> Option<Account> {
        self.c()
            .query_row(
                "SELECT id,kind,name,provider,url,username,client_id,client_secret,last_sync,last_error FROM accounts WHERE id=?1",
                [id],
                row_to_account,
            )
            .optional()
            .ok()
            .flatten()
    }
    pub fn add_account(&self, a: &Account) -> i64 {
        let c = self.c();
        c.execute(
            "INSERT INTO accounts(kind,name,provider,url,username,client_id,client_secret) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![a.kind.as_str(), a.name, a.provider, a.url, a.username, a.client_id, a.client_secret],
        )
        .unwrap();
        c.last_insert_rowid()
    }
    pub fn update_account_url(&self, id: i64, url: &str) {
        let _ = self.c().execute("UPDATE accounts SET url=?2 WHERE id=?1", params![id, url]);
    }
    pub fn rename_account(&self, id: i64, name: &str) {
        let _ = self.c().execute("UPDATE accounts SET name=?2 WHERE id=?1", params![id, name]);
    }
    pub fn set_account_status(&self, id: i64, ok: bool, err: Option<&str>) {
        let c = self.c();
        if ok {
            let _ = c.execute(
                "UPDATE accounts SET last_sync=?2, last_error=NULL WHERE id=?1",
                params![id, Utc::now().timestamp()],
            );
        } else {
            let _ = c.execute("UPDATE accounts SET last_error=?2 WHERE id=?1", params![id, err]);
        }
    }
    pub fn delete_account(&self, id: i64) {
        let c = self.c();
        let _ = c.execute(
            "DELETE FROM events WHERE calendar_id IN (SELECT id FROM calendars WHERE account_id=?1)",
            [id],
        );
        let _ = c.execute("DELETE FROM calendars WHERE account_id=?1", [id]);
        let _ = c.execute("DELETE FROM accounts WHERE id=?1", [id]);
        let _ = c.execute("DELETE FROM secrets WHERE account_id=?1", [id]);
    }

    // ---------- calendars ----------
    pub fn calendars(&self) -> Vec<Calendar> {
        let c = self.c();
        let mut st = c
            .prepare("SELECT id,account_id,remote_id,name,color,visible,read_only FROM calendars ORDER BY account_id, id")
            .unwrap();
        st.query_map([], |r| {
            Ok(Calendar {
                id: r.get(0)?,
                account_id: r.get(1)?,
                remote_id: r.get(2)?,
                name: r.get(3)?,
                color: r.get::<_, i64>(4)? as u32,
                visible: r.get::<_, i64>(5)? != 0,
                read_only: r.get::<_, i64>(6)? != 0,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }

    /// Insert or refresh a server calendar. Keeps the user's local color and visibility.
    pub fn upsert_calendar(&self, account_id: i64, remote_id: &str, name: &str, color: u32, read_only: bool) -> i64 {
        let c = self.c();
        let existing: Option<i64> = c
            .query_row(
                "SELECT id FROM calendars WHERE account_id=?1 AND remote_id=?2",
                params![account_id, remote_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        match existing {
            Some(id) => {
                let _ = c.execute(
                    "UPDATE calendars SET name=?2, read_only=?3 WHERE id=?1",
                    params![id, name, read_only as i64],
                );
                id
            }
            None => {
                c.execute(
                    "INSERT INTO calendars(account_id,remote_id,name,color,visible,read_only) VALUES(?1,?2,?3,?4,1,?5)",
                    params![account_id, remote_id, name, color as i64, read_only as i64],
                )
                .unwrap();
                c.last_insert_rowid()
            }
        }
    }
    pub fn prune_calendars(&self, account_id: i64, keep: &[String]) {
        let cals: Vec<(i64, String)> = self
            .calendars()
            .into_iter()
            .filter(|c| c.account_id == account_id)
            .map(|c| (c.id, c.remote_id))
            .collect();
        let c = self.c();
        for (id, rid) in cals {
            if !keep.contains(&rid) {
                let _ = c.execute("DELETE FROM events WHERE calendar_id=?1", [id]);
                let _ = c.execute("DELETE FROM calendars WHERE id=?1", [id]);
            }
        }
    }
    pub fn set_calendar_visible(&self, id: i64, v: bool) {
        let _ = self.c().execute("UPDATE calendars SET visible=?2 WHERE id=?1", params![id, v as i64]);
    }
    pub fn set_calendar_color(&self, id: i64, color: u32) {
        let _ = self.c().execute("UPDATE calendars SET color=?2 WHERE id=?1", params![id, color as i64]);
    }
    pub fn rename_calendar(&self, id: i64, name: &str) {
        let _ = self.c().execute("UPDATE calendars SET name=?2 WHERE id=?1", params![id, name]);
    }
    pub fn delete_calendar(&self, id: i64) {
        let c = self.c();
        let _ = c.execute("DELETE FROM events WHERE calendar_id=?1", [id]);
        let _ = c.execute("DELETE FROM calendars WHERE id=?1", [id]);
    }

    // ---------- events ----------
    pub fn events(&self) -> Vec<Event> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT {EVENT_COLS} FROM events")).unwrap();
        st.query_map([], row_to_event).unwrap().filter_map(Result::ok).collect()
    }
    pub fn events_for_calendar(&self, cal: i64) -> Vec<Event> {
        let c = self.c();
        let mut st = c
            .prepare(&format!("SELECT {EVENT_COLS} FROM events WHERE calendar_id=?1"))
            .unwrap();
        st.query_map([cal], row_to_event).unwrap().filter_map(Result::ok).collect()
    }
    pub fn event(&self, id: i64) -> Option<Event> {
        self.c()
            .query_row(&format!("SELECT {EVENT_COLS} FROM events WHERE id=?1"), [id], row_to_event)
            .optional()
            .ok()
            .flatten()
    }

    fn insert_event(c: &Connection, e: &Event) -> rusqlite::Result<i64> {
        c.execute(
            "INSERT INTO events(calendar_id, uid, remote_id, etag, summary, location, description, start, end, all_day, tzid, rrule, exdates, recurrence_id, series_id, color, organizer, attendees, reminders, cancelled, my_status, push_target, dirty, meeting_url, add_meeting)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)",
            params![
                e.calendar_id, e.uid, e.remote_id, e.etag, e.summary, e.location, e.description,
                ts(e.start), ts(e.end), e.all_day as i64, e.tzid, e.rrule,
                serde_json::to_string(&e.exdates.iter().map(|d| d.timestamp()).collect::<Vec<_>>()).unwrap(),
                e.recurrence_id.map(ts), e.series_id, e.color.map(|c| c as i64), e.organizer,
                serde_json::to_string(&e.attendees).unwrap(), serde_json::to_string(&e.reminders).unwrap(),
                e.cancelled as i64, e.my_status.map(|s| serde_json::to_string(&s).unwrap()), e.push_target,
                e.dirty as i64, e.meeting_url, e.add_meeting as i64
            ],
        )?;
        Ok(c.last_insert_rowid())
    }

    /// Insert (id == 0) or update an event; returns its id.
    pub fn save_event(&self, e: &Event) -> i64 {
        let c = self.c();
        if e.id == 0 {
            return Self::insert_event(&c, e).unwrap_or(0);
        }
        let _ = c.execute(
            "UPDATE events SET calendar_id=?2, uid=?3, remote_id=?4, etag=?5, summary=?6, location=?7, description=?8, start=?9, end=?10, all_day=?11, tzid=?12, rrule=?13, exdates=?14, recurrence_id=?15, series_id=?16, color=?17, organizer=?18, attendees=?19, reminders=?20, cancelled=?21, my_status=?22, push_target=?23, dirty=?24, meeting_url=?25, add_meeting=?26 WHERE id=?1",
            params![
                e.id, e.calendar_id, e.uid, e.remote_id, e.etag, e.summary, e.location, e.description,
                ts(e.start), ts(e.end), e.all_day as i64, e.tzid, e.rrule,
                serde_json::to_string(&e.exdates.iter().map(|d| d.timestamp()).collect::<Vec<_>>()).unwrap(),
                e.recurrence_id.map(ts), e.series_id, e.color.map(|c| c as i64), e.organizer,
                serde_json::to_string(&e.attendees).unwrap(), serde_json::to_string(&e.reminders).unwrap(),
                e.cancelled as i64, e.my_status.map(|s| serde_json::to_string(&s).unwrap()), e.push_target,
                e.dirty as i64, e.meeting_url, e.add_meeting as i64
            ],
        );
        e.id
    }

    pub fn delete_event_row(&self, id: i64) {
        let _ = self.c().execute("DELETE FROM events WHERE id=?1", [id]);
    }

    pub fn mark_clean(&self, id: i64, remote_id: &str, etag: &str) {
        let _ = self.c().execute(
            "UPDATE events SET dirty=0, remote_id=?2, etag=?3, push_target='', add_meeting=0 WHERE id=?1",
            params![id, remote_id, etag],
        );
    }

    pub fn dirty_events(&self, cal: i64) -> Vec<Event> {
        self.events_for_calendar(cal)
            .into_iter()
            .filter(|e| e.dirty != Dirty::Clean)
            .collect()
    }

    pub fn has_dirty_in(&self, cal: i64) -> bool {
        self.c()
            .query_row("SELECT COUNT(*) FROM events WHERE calendar_id=?1 AND dirty<>0", [cal], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0
    }

    pub fn has_dirty(&self) -> bool {
        self.c()
            .query_row("SELECT COUNT(*) FROM events WHERE dirty<>0", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            > 0
    }

    /// Replace the clean cached copy of a calendar with fresh server data.
    /// Rows that still carry unsent local edits are kept, and server rows
    /// for the same uid are skipped so the edit is not lost.
    pub fn replace_remote_events(&self, cal: i64, fresh: Vec<Event>) {
        let mut c = self.c();
        let tx = c.transaction().unwrap();
        let dirty_uids: Vec<String> = {
            let mut st = tx
                .prepare("SELECT DISTINCT uid FROM events WHERE calendar_id=?1 AND dirty<>0")
                .unwrap();
            st.query_map([cal], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
        };
        let _ = tx.execute("DELETE FROM events WHERE calendar_id=?1 AND dirty=0", [cal]);
        for mut e in fresh {
            if dirty_uids.contains(&e.uid) {
                continue;
            }
            e.calendar_id = cal;
            e.dirty = Dirty::Clean;
            let _ = Self::insert_event(&tx, &e);
        }
        let _ = tx.commit();
    }

    // ---------- incremental sync ----------
    pub fn sync_token(&self, cal: i64) -> Option<String> {
        self.c()
            .query_row("SELECT sync_token FROM calendars WHERE id=?1", [cal], |r| r.get::<_, Option<String>>(0))
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
    }
    pub fn set_sync_token(&self, cal: i64, token: Option<&str>) {
        let _ = self.c().execute("UPDATE calendars SET sync_token=?2 WHERE id=?1", params![cal, token]);
    }

    /// Applies one changed server event: replaces the clean copy with the same
    /// remote id, unless that series has unsent local edits.
    pub fn upsert_remote_event(&self, cal: i64, mut e: Event) {
        let c = self.c();
        let dirty: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM events WHERE calendar_id=?1 AND uid=?2 AND dirty<>0",
                params![cal, e.uid],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if dirty > 0 {
            return;
        }
        let _ = c.execute(
            "DELETE FROM events WHERE calendar_id=?1 AND remote_id=?2 AND dirty=0",
            params![cal, e.remote_id],
        );
        e.calendar_id = cal;
        e.dirty = Dirty::Clean;
        let _ = Self::insert_event(&c, &e);
    }

    /// Removes a deleted server event and, for a series, all of its exceptions.
    pub fn delete_remote_event(&self, cal: i64, remote_id: &str) {
        let _ = self.c().execute(
            "DELETE FROM events WHERE calendar_id=?1 AND dirty=0 AND (remote_id=?2 OR series_id=?2)",
            params![cal, remote_id],
        );
    }

    // ---------- tasks ----------
    pub fn task_lists(&self) -> Vec<TaskList> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, account_id, remote_id, name FROM task_lists ORDER BY account_id, id").unwrap();
        st.query_map([], |r| Ok(TaskList { id: r.get(0)?, account_id: r.get(1)?, remote_id: r.get(2)?, name: r.get(3)? }))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    }
    pub fn upsert_task_list(&self, account_id: i64, remote_id: &str, name: &str) -> i64 {
        let c = self.c();
        let _ = c.execute(
            "INSERT INTO task_lists(account_id, remote_id, name) VALUES(?1,?2,?3)
             ON CONFLICT(account_id, remote_id) DO UPDATE SET name=excluded.name",
            params![account_id, remote_id, name],
        );
        c.query_row(
            "SELECT id FROM task_lists WHERE account_id=?1 AND remote_id=?2",
            params![account_id, remote_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }
    pub fn prune_task_lists(&self, account_id: i64, keep: &[String]) {
        for l in self.task_lists().into_iter().filter(|l| l.account_id == account_id) {
            if !keep.contains(&l.remote_id) {
                self.delete_task_list(l.id);
            }
        }
    }
    pub fn delete_task_list(&self, id: i64) {
        let c = self.c();
        let _ = c.execute("DELETE FROM tasks WHERE list_id=?1", [id]);
        let _ = c.execute("DELETE FROM task_lists WHERE id=?1", [id]);
    }
    fn row_to_task(r: &Row) -> rusqlite::Result<Task> {
        let due: Option<String> = r.get(7)?;
        Ok(Task {
            id: r.get(0)?,
            list_id: r.get(1)?,
            uid: r.get(2)?,
            remote_id: r.get(3)?,
            etag: r.get(4)?,
            title: r.get(5)?,
            notes: r.get(6)?,
            due: due.and_then(|d| chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()),
            done: r.get::<_, i64>(8)? != 0,
            completed: r.get::<_, Option<i64>>(9)?.map(from_ts),
            dirty: Dirty::from_i64(r.get(10)?),
        })
    }
    pub fn tasks(&self) -> Vec<Task> {
        let c = self.c();
        let mut st = c
            .prepare("SELECT id, list_id, uid, remote_id, etag, title, notes, due, done, completed, dirty FROM tasks")
            .unwrap();
        st.query_map([], Self::row_to_task).unwrap().filter_map(Result::ok).collect()
    }
    pub fn save_task(&self, t: &Task) -> i64 {
        let c = self.c();
        let due = t.due.map(|d| d.format("%Y-%m-%d").to_string());
        if t.id == 0 {
            let _ = c.execute(
                "INSERT INTO tasks(list_id, uid, remote_id, etag, title, notes, due, done, completed, dirty) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![t.list_id, t.uid, t.remote_id, t.etag, t.title, t.notes, due, t.done as i64, t.completed.map(ts), t.dirty as i64],
            );
            return c.last_insert_rowid();
        }
        let _ = c.execute(
            "UPDATE tasks SET list_id=?2, uid=?3, remote_id=?4, etag=?5, title=?6, notes=?7, due=?8, done=?9, completed=?10, dirty=?11 WHERE id=?1",
            params![t.id, t.list_id, t.uid, t.remote_id, t.etag, t.title, t.notes, due, t.done as i64, t.completed.map(ts), t.dirty as i64],
        );
        t.id
    }
    pub fn delete_task_row(&self, id: i64) {
        let _ = self.c().execute("DELETE FROM tasks WHERE id=?1", [id]);
    }
    /// Replaces a list's clean tasks with fresh server data (keeps unsent edits).
    pub fn replace_tasks(&self, list_id: i64, fresh: Vec<Task>) {
        let dirty: Vec<String> = self
            .tasks()
            .into_iter()
            .filter(|t| t.list_id == list_id && t.dirty != Dirty::Clean)
            .map(|t| t.remote_id)
            .collect();
        {
            let _ = self.c().execute("DELETE FROM tasks WHERE list_id=?1 AND dirty=0", [list_id]);
        }
        for mut t in fresh {
            if !t.remote_id.is_empty() && dirty.contains(&t.remote_id) {
                continue;
            }
            t.list_id = list_id;
            t.dirty = Dirty::Clean;
            t.id = 0;
            self.save_task(&t);
        }
    }

    // ---------- per-event local colors ----------
    pub fn local_colors(&self) -> HashMap<String, u32> {
        let c = self.c();
        let mut st = c.prepare("SELECT uid, color FROM local_colors").unwrap();
        st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32)))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    }
    pub fn set_local_color(&self, uid: &str, color: Option<u32>) {
        let c = self.c();
        match color {
            Some(col) => {
                let _ = c.execute(
                    "INSERT INTO local_colors(uid,color) VALUES(?1,?2) ON CONFLICT(uid) DO UPDATE SET color=excluded.color",
                    params![uid, col as i64],
                );
            }
            None => {
                let _ = c.execute("DELETE FROM local_colors WHERE uid=?1", [uid]);
            }
        }
    }
}
