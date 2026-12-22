//! System tray icon (StatusNotifierItem: KDE Plasma, GNOME with the
//! AppIndicator extension, and most other Linux desktops).

#[allow(unused_imports)]
use crate::i18n::{t as tr, LFormat};
use crate::app::{Ext, Message};
use crate::bus;
use ksni::TrayMethods;

pub struct CalTray;

impl ksni::Tray for CalTray {
    fn id(&self) -> String {
        "calvista".into()
    }
    fn title(&self) -> String {
        "Calvista".into()
    }
    fn icon_name(&self) -> String {
        "calvista".into()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Calvista".into(),
            description: "Calendar — click to open".into(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        bus::send(Message::Ext(Ext::Show));
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: tr("Open Calvista").into(),
                icon_name: "calvista".into(),
                activate: Box::new(|_: &mut Self| bus::send(Message::Ext(Ext::Show))),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: tr("New event").into(),
                icon_name: "list-add".into(),
                activate: Box::new(|_: &mut Self| bus::send(Message::Ext(Ext::NewEvent))),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: tr("Sync now").into(),
                icon_name: "view-refresh".into(),
                activate: Box::new(|_: &mut Self| bus::send(Message::SyncNow)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: tr("Quit").into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_: &mut Self| bus::send(Message::Ext(Ext::Quit))),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub async fn spawn() -> Option<ksni::Handle<CalTray>> {
    match CalTray.spawn().await {
        Ok(h) => Some(h),
        Err(e) => {
            eprintln!("calvista: no system tray available ({e}); closing the window will quit");
            None
        }
    }
}
