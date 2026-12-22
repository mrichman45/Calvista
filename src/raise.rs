//! Bringing the open window to the front.
//!
//! On Wayland a program can't raise its own window (KDE ignores the request
//! to stop windows stealing focus), so on KDE Plasma Calvista asks KWin to
//! do it with a tiny KWin script. That also works on X11.

/// The KWin script that un-minimizes Calvista's window and makes it active.
pub fn kwin_script() -> &'static str {
    r#"(function () {
    var list = workspace.windowList ? workspace.windowList() : workspace.clientList();
    for (var i = 0; i < list.length; i++) {
        var w = list[i];
        if (String(w.resourceClass).toLowerCase() === "calvista" || String(w.desktopFileName) === "calvista") {
            if (w.minimized) { w.minimized = false; }
            if (workspace.currentDesktop !== undefined && w.desktops !== undefined && w.desktops.length > 0 && w.desktops.indexOf(workspace.currentDesktop) < 0) {
                workspace.currentDesktop = w.desktops[0];
            }
            if ("activeWindow" in workspace) { workspace.activeWindow = w; } else { workspace.activeClient = w; }
            return;
        }
    }
})();
"#
}

/// Asks KWin to raise the window. Returns false when KWin isn't there
/// (another desktop), so the caller can use another way.
pub async fn via_kwin() -> bool {
    run().await.is_ok()
}

async fn run() -> zbus::Result<()> {
    let conn = zbus::Connection::session().await?;
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());
    let path = format!("{dir}/calvista-raise.js");
    std::fs::write(&path, kwin_script()).map_err(|e| zbus::Error::Failure(e.to_string()))?;
    let plugin = "calvista-raise";
    let s = zbus::Proxy::new(&conn, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting").await?;
    // A leftover from an earlier click would block loading it again.
    let _: zbus::Result<bool> = s.call("unloadScript", &(plugin,)).await;
    let id: i32 = s.call("loadScript", &(path.as_str(), plugin)).await?;
    if id < 0 {
        return Err(zbus::Error::Failure("KWin did not load the script".into()));
    }
    // Plasma 6 uses /Scripting/Script<id>; Plasma 5 used /<id>.
    let mut ran = false;
    for obj in [format!("/Scripting/Script{id}"), format!("/{id}")] {
        if let Ok(p) = zbus::Proxy::new(&conn, "org.kde.KWin", obj.as_str(), "org.kde.kwin.Script").await {
            if p.call::<_, _, ()>("run", &()).await.is_ok() {
                ran = true;
                break;
            }
        }
    }
    let _: zbus::Result<bool> = s.call("unloadScript", &(plugin,)).await;
    if ran { Ok(()) } else { Err(zbus::Error::Failure("could not run the KWin script".into())) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_targets_calvista_only() {
        let s = super::kwin_script();
        assert!(s.contains("\"calvista\"") && s.contains("minimized = false") && s.contains("activeWindow"));
    }
}
