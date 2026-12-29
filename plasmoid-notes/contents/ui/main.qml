import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

// Sticky notes kept by Calvista. Calvista writes notes.json; edits made
// here are sent back with `calvista --note-set <id> <text>`.
PlasmoidItem {
    id: root
    property var notes: []
    property string lastJson: ""
    property int editing: 0          // 1 while a card is being typed in
    // Plasma doesn't always have ~/.local/bin on its PATH, so look there first.
    readonly property string bin: 'c="$HOME/.local/bin/calvista"; [ -x "$c" ] || c=/usr/bin/calvista; [ -x "$c" ] || c=calvista; "$c"'
    property bool running: true
    function checkRunning() {
        exec.connectSource('pgrep -u "$(id -u)" -x calvista >/dev/null && echo yes || echo no #alive' + Date.now());
    }
    readonly property var paper: ["#fff59d", "#f8bbd0", "#b3e5fc", "#d1c4e9", "#ffcc80"]

    preferredRepresentation: Plasmoid.formFactor === PlasmaCore.Types.Planar ? fullRepresentation : compactRepresentation
    toolTipMainText: "Calvista Notes"
    toolTipSubText: notes.length === 1 ? "1 note" : notes.length + " notes"

    P5Support.DataSource {
        id: exec
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            if (source.indexOf("#alive") >= 0) {
                root.running = (data["stdout"] || "").trim() === "yes";
                disconnectSource(source);
                return;
            }
            if (source.indexOf("notes.json") >= 0) {
                const out = data["stdout"] || "";
                // Don't rebuild the cards while someone is typing in one.
                if (out !== root.lastJson && root.editing === 0) {
                    try {
                        const list = (JSON.parse(out).notes) || [];
                        let stale = false;
                        for (const id in root.pending) {
                            const n = list.find(x => String(x.id) === String(id));
                            if (!n || n.text === root.pending[id].text || Date.now() - root.pending[id].at > 10000) delete root.pending[id];
                            else stale = true;
                        }
                        if (!stale) {
                            root.notes = list;
                            root.lastJson = out;
                        }
                    } catch (e) {}
                }
            }
            disconnectSource(source);
        }
    }
    function refresh() {
        exec.connectSource('cat "${XDG_DATA_HOME:-$HOME/.local/share}/calvista/notes.json" 2>/dev/null #' + Date.now());
    }
    function run(args) {
        exec.connectSource(root.bin + " " + args + " >/dev/null 2>&1 & #" + Date.now());
    }
    // One shell word: encodeURIComponent leaves only letters, digits, %XX and
    // - _ . ! ~ * ( ) ' — quote marks are escaped too.
    function word(t) {
        return "'" + encodeURIComponent(t).replace(/'/g, "%27") + "'";
    }
    // Texts sent to Calvista but not yet in its file (id -> {text, at}).
    // Until the file catches up, an older copy must not undo the edit.
    property var pending: ({})
    function save(id, text) {
        root.pending[id] = { text: text, at: Date.now() };
        run("--note-set " + id + " " + word(text));
    }
    Timer { interval: 2000; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.refresh() }
    Timer { interval: 10000; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.checkRunning() }

    compactRepresentation: MouseArea {
        onClicked: root.expanded = !root.expanded
        Kirigami.Icon { anchors.fill: parent; source: "calvista" }
    }

    fullRepresentation: ColumnLayout {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 14
        Layout.minimumHeight: Kirigami.Units.gridUnit * 12
        Layout.preferredWidth: Kirigami.Units.gridUnit * 30
        Layout.preferredHeight: Kirigami.Units.gridUnit * 22
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            Layout.fillWidth: true
            PlasmaExtras.Heading { level: 3; text: "Sticky notes"; Layout.fillWidth: true }
            PlasmaComponents.ToolButton { icon.name: "list-add"; text: "New note"; onClicked: root.save(0, "") }
            PlasmaComponents.ToolButton { icon.name: "calvista"; text: "Open"; onClicked: root.run("--notes") }
        }

        // Shown when Calvista isn't running: nothing updates until it is.
        RowLayout {
            Layout.fillWidth: true
            visible: !root.running
            Kirigami.Icon { source: "dialog-warning"; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth }
            PlasmaComponents.Label { text: "Calvista isn't running."; Layout.fillWidth: true; wrapMode: Text.Wrap }
            PlasmaComponents.Button { text: "Start it"; onClicked: { root.run("--hidden"); root.running = true; } }
        }
        QQC2.ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            Flow {
                width: parent.width
                spacing: Kirigami.Units.largeSpacing
                Repeater {
                    model: root.notes
                    delegate: Rectangle {
                        id: card
                        required property var modelData
                        width: Kirigami.Units.gridUnit * 12
                        height: Kirigami.Units.gridUnit * 11
                        radius: 4
                        color: modelData.color

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: Kirigami.Units.smallSpacing * 2
                            spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Repeater {
                                    model: root.paper
                                    delegate: Rectangle {
                                        required property string modelData
                                        width: 12; height: 12; radius: 6
                                        color: modelData
                                        border.color: "#55000000"
                                        border.width: modelData === card.modelData.color ? 2 : 1
                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: root.run("--note-color " + card.modelData.id + " " + parent.modelData.replace("#", ""))
                                        }
                                    }
                                }
                                Item { Layout.fillWidth: true }
                                QQC2.Label {
                                    text: card.modelData.pinned ? "★" : "☆"
                                    color: "#2b2b2b"
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.run("--note-pin " + card.modelData.id) }
                                }
                                QQC2.Label {
                                    text: "×"
                                    font.pixelSize: 18
                                    color: "#2b2b2b"
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.run("--note-delete " + card.modelData.id) }
                                }
                            }
                            QQC2.TextArea {
                                id: area
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                text: card.modelData.text
                                wrapMode: TextEdit.Wrap
                                color: "#2b2b2b"
                                // Not the desktop's accent color (green here): a soft
                                // shade that suits every paper color.
                                selectionColor: "#33000000"
                                selectedTextColor: "#2b2b2b"
                                placeholderText: "Write a note…"
                                placeholderTextColor: "#80000000"
                                background: null
                                // The desktop uses Ctrl+V (and others) for its own file
                                // actions; while typing here, editing keys belong to the note.
                                Keys.onShortcutOverride: (event) => {
                                    if (event.matches(StandardKey.Paste) || event.matches(StandardKey.Copy) || event.matches(StandardKey.Cut)
                                            || event.matches(StandardKey.SelectAll) || event.matches(StandardKey.Undo) || event.matches(StandardKey.Redo)
                                            || event.matches(StandardKey.Delete)) {
                                        event.accepted = true;
                                    }
                                }
                                // Right-click menu of our own: the desktop's menu would show instead.
                                TapHandler {
                                    acceptedButtons: Qt.RightButton
                                    onTapped: (ev) => { editMenu.popup(); }
                                }
                                QQC2.Menu {
                                    id: editMenu
                                    QQC2.MenuItem { text: "Cut"; icon.name: "edit-cut"; enabled: area.selectedText.length > 0; onTriggered: area.cut() }
                                    QQC2.MenuItem { text: "Copy"; icon.name: "edit-copy"; enabled: area.selectedText.length > 0; onTriggered: area.copy() }
                                    QQC2.MenuItem { text: "Paste"; icon.name: "edit-paste"; enabled: area.canPaste; onTriggered: { area.forceActiveFocus(); area.paste(); } }
                                    QQC2.MenuSeparator {}
                                    QQC2.MenuItem { text: "Select all"; icon.name: "edit-select-all"; onTriggered: { area.forceActiveFocus(); area.selectAll(); } }
                                }
                                onActiveFocusChanged: {
                                    if (activeFocus) {
                                        root.editing = 1;
                                    } else if (editMenu.visible) {
                                        // Right-click menu open: still editing this note.
                                    } else {
                                        root.editing = 0;
                                        if (text !== card.modelData.text) root.save(card.modelData.id, text);
                                    }
                                }
                                onTextChanged: if (activeFocus) pause.restart()
                                Timer { id: pause; interval: 1200; onTriggered: if (area.text !== card.modelData.text) root.save(card.modelData.id, area.text) }
                            }
                        }
                    }
                }
            }
        }
        PlasmaComponents.Label {
            visible: root.notes.length === 0
            text: "No notes yet. Press “New note”."
            horizontalAlignment: Text.AlignHCenter
            Layout.fillWidth: true
            opacity: 0.7
        }
    }
}
