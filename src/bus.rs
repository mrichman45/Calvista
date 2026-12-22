//! Delivers events from outside the window (tray menu, notification
//! buttons) into the app's update loop.

use crate::app::Message;
use iced::futures::SinkExt;
use iced::Subscription;
use std::sync::{Mutex, OnceLock};
use tokio::sync::mpsc::UnboundedSender;

static BUS: OnceLock<Mutex<Option<UnboundedSender<Message>>>> = OnceLock::new();

pub fn send(m: Message) {
    let tx = BUS
        .get()
        .and_then(|b| b.lock().ok().and_then(|g| g.clone()));
    if let Some(tx) = tx {
        let _ = tx.send(m);
    }
}

fn stream() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(64, |mut out| async move {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        if let Ok(mut g) = BUS.get_or_init(|| Mutex::new(None)).lock() {
            *g = Some(tx);
        }
        // Keep the tray handle alive for as long as the app runs.
        let tray = crate::tray::spawn().await;
        let _ = out.send(Message::TrayReady(tray.is_some())).await;
        while let Some(m) = rx.recv().await {
            if out.send(m).await.is_err() {
                break;
            }
        }
        drop(tray);
    })
}

pub fn subscription() -> Subscription<Message> {
    Subscription::run(stream)
}
