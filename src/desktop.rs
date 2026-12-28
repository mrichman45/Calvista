//! Putting a sticky note on the KDE Plasma desktop as its own widget.

/// Plasma's desktop script: adds a "Calvista Sticky Note" widget showing the
/// note with this key, unless one already does. Prints "added" or "exists".
pub fn add_widget_script(key: &str) -> String {
    // The key is letters and digits only (see store), so it is safe to embed.
    let key: String = key.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    format!(
        r#"var ds = desktops();
var d = ds[0];
for (var i = 0; i < ds.length; i++) {{ if (ds[i].screen === 0) {{ d = ds[i]; break; }} }}
var have = d.widgets("com.calvista.note");
var found = false;
for (var j = 0; j < have.length; j++) {{
    have[j].currentConfigGroup = ["General"];
    if (have[j].readConfig("noteKey", "") === "{key}") {{ found = true; }}
}}
if (found) {{
    print("exists");
}} else {{
    var n = have.length % 8;
    var w = d.addWidget("com.calvista.note", 120 + 36 * n, 120 + 36 * n, 280, 260);
    w.currentConfigGroup = ["General"];
    w.writeConfig("noteKey", "{key}");
    w.reloadConfig();
    print("added");
}}
"#
    )
}

/// Ok(true) when added, Ok(false) when that note was already on the desktop.
pub async fn put_note(key: String) -> zbus::Result<bool> {
    let conn = zbus::Connection::session().await?;
    let shell = zbus::Proxy::new(&conn, "org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell").await?;
    let out: String = shell.call("evaluateScript", &(add_widget_script(&key),)).await?;
    if out.contains("added") {
        Ok(true)
    } else if out.contains("exists") {
        Ok(false)
    } else {
        Err(zbus::Error::Failure(out.trim().to_string()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn script_embeds_only_a_clean_key() {
        let s = super::add_widget_script("ab12\"); evil(\"");
        assert!(s.contains("\"ab12evil\""));
        assert!(!s.contains("evil(") && s.contains("com.calvista.note"));
    }
}
