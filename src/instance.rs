//! One Calvista at a time: a second launch (app menu, widget, `calvista
//! --event 12`) hands its request to the running copy and exits.

use crate::app::{Ext, Message};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let user = std::env::var("USER").unwrap_or_default();
    dir.join(format!("calvista-{user}.sock"))
}

/// The request this launch carries, from its command line.
pub fn request_from_args() -> String {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--event") {
        if let Some(id) = args.get(i + 1) {
            return format!("event {id}");
        }
    }
    // Sticky-note requests from the desktop widget.
    let after = |flag: &str, n: usize| -> Option<Vec<String>> {
        let i = args.iter().position(|a| a == flag)?;
        let v: Vec<String> = args.iter().skip(i + 1).take(n).cloned().collect();
        (v.len() == n).then_some(v)
    };
    if let Some(v) = after("--note-set", 2) {
        return format!("note-set {} {}", v[0], v[1]);
    }
    if let Some(v) = after("--note-color", 2) {
        return format!("note-color {} {}", v[0], v[1]);
    }
    if let Some(v) = after("--note-for", 1) {
        return format!("note-for {}", v[0]);
    }
    if let Some(v) = after("--note-delete", 1) {
        return format!("note-delete {}", v[0]);
    }
    if let Some(v) = after("--note-pin", 1) {
        return format!("note-pin {}", v[0]);
    }
    if args.iter().any(|a| a == "--note-new") {
        return "note-new".into();
    }
    if args.iter().any(|a| a == "--notes") {
        return "notes".into();
    }
    if args.iter().any(|a| a == "--new") {
        return "new".into();
    }
    if args.iter().any(|a| a == "--hidden") {
        return "hidden".into();
    }
    "show".into()
}

/// Returns true if another copy is running and took the request.
pub fn hand_off() -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut s) => {
            let _ = writeln!(s, "{}", request_from_args());
            true
        }
        Err(_) => false,
    }
}

pub fn to_message(req: &str) -> Option<Message> {
    let mut parts = req.split_whitespace();
    match parts.next()? {
        "show" => Some(Message::Ext(Ext::Show)),
        "new" => Some(Message::Ext(Ext::NewEvent)),
        "event" => parts.next()?.parse().ok().map(|id| Message::Ext(Ext::OpenEvent(id))),
        "notes" => Some(Message::Ext(Ext::ShowNotes)),
        "note-new" => Some(Message::Ext(Ext::NoteNew)),
        "note-set" => {
            let id = parts.next()?.parse().ok()?;
            Some(Message::Ext(Ext::NoteSet(id, percent_decode(parts.next().unwrap_or("")))))
        }
        "note-color" => {
            let id = parts.next()?.parse().ok()?;
            let c = u32::from_str_radix(parts.next()?.trim_start_matches('#'), 16).ok()?;
            Some(Message::Ext(Ext::NoteColor(id, c)))
        }
        "note-delete" => parts.next()?.parse().ok().map(|id| Message::Ext(Ext::NoteDelete(id))),
        "note-for" => {
            let key: String = parts.next()?.chars().filter(|c| c.is_ascii_alphanumeric()).take(40).collect();
            (!key.is_empty()).then(|| Message::Ext(Ext::NoteForKey(key)))
        }
        "note-pin" => parts.next()?.parse().ok().map(|id| Message::Ext(Ext::NotePin(id))),
        _ => None,
    }
}

/// Listens for later launches and forwards their requests.
pub fn listen() {
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok() {
                if let Some(m) = to_message(line.trim()) {
                    crate::bus::send(m);
                }
            }
        }
    });
}


/// Decodes the widget's text, sent as encodeURIComponent output so it fits
/// in one shell word (spaces, quotes and new lines all arrive as %XX).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_requests() {
        assert_eq!(percent_decode("Buy%20milk%0A%E2%80%A2%20eggs%20%27fresh%27"), "Buy milk\n• eggs 'fresh'");
        assert_eq!(percent_decode("100%"), "100%");
        assert!(matches!(to_message("note-set 4 Hi%20there"), Some(Message::Ext(Ext::NoteSet(4, ref t))) if t == "Hi there"));
        assert!(matches!(to_message("note-color 4 #f8bbd0"), Some(Message::Ext(Ext::NoteColor(4, 0xF8BBD0)))));
        assert!(matches!(to_message("note-delete 9"), Some(Message::Ext(Ext::NoteDelete(9)))));
        assert!(matches!(to_message("note-new"), Some(Message::Ext(Ext::NoteNew))));
        assert!(matches!(to_message("note-for ab12cd"), Some(Message::Ext(Ext::NoteForKey(ref k))) if k == "ab12cd"));
        assert!(to_message("note-for ;;").is_none(), "keys are letters and digits only");
    }
}
