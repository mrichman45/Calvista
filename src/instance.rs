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
