import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

// One sticky note, kept by Calvista. Each widget remembers its note by a
// key; a widget added by hand gets a fresh note of its own.
PlasmoidItem {
    id: root
    readonly property string key: Plasmoid.configuration.noteKey
    property var note: null          // {id, key, text, color, pinned}
    property bool everFound: false   // false until Calvista has the note
    property bool running: true
    property bool confirmDelete: false
    // True while the text box has the cursor. (The text box lives inside
    // fullRepresentation, which code up here can't refer to by its id.)
    property bool typing: false
    readonly property var paper: ["#fff59d", "#f8bbd0", "#b3e5fc", "#d1c4e9", "#ffcc80"]
    readonly property string ink: "#2b2b2b"
    // Plasma doesn't always have ~/.local/bin on its PATH, so look there first.
    readonly property string bin: 'c="$HOME/.local/bin/calvista"; [ -x "$c" ] || c=/usr/bin/calvista; [ -x "$c" ] || c=calvista; "$c"'

    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: Plasmoid.formFactor === PlasmaCore.Types.Planar ? fullRepresentation : compactRepresentation
    toolTipMainText: "Sticky note"
    toolTipSubText: note ? note.text.split("\n")[0] : ""

    function run(args) {
        exec.connectSource(root.bin + " " + args + " >/dev/null 2>&1 & #" + Date.now());
    }
    // The last text sent to Calvista, until Calvista's file shows it.
    // Until then an older copy of the file must not undo the edit.
    property var pending: null
    property double pendingAt: 0
    function save(text) {
        if (!root.note) return;
        root.pending = text;
        root.pendingAt = Date.now();
        run("--note-set " + root.note.id + " '" + encodeURIComponent(text).replace(/'/g, "%27") + "'");
    }
    // Moving without edit mode: the desktop holds each widget in a container
    // with its own editMode switch. While the pointer is on the grip we turn
    // it on for this note only, so Plasma's own drag moves (and remembers)
    // it; off the grip it goes back to normal so typing still works.
    function holder() {
        let p = root.parent;
        while (p) {
            if ("editMode" in p && "dragActive" in p) return p;
            p = p.parent;
        }
        return null;
    }
    property bool overGrip: false
    function setMovable(on) {
        root.overGrip = on;
        const h = holder();
        if (!h) return;
        if (on) h.editMode = true;
        else if (!h.dragActive) h.editMode = false;
        else settle.restart();            // still dragging: check again shortly
    }
    Timer {
        id: settle
        interval: 300
        onTriggered: {
            const h = root.holder();
            if (!h || root.overGrip) return;
            if (h.dragActive) settle.restart(); else h.editMode = false;
        }
    }

    function newKey() {
        return Math.random().toString(16).slice(2, 10) + Date.now().toString(16);
    }

    Component.onCompleted: {
        if (!root.key) {
            Plasmoid.configuration.noteKey = newKey();
        }
    }
    onKeyChanged: if (root.key) run("--note-for " + root.key)

    P5Support.DataSource {
        id: exec
        engine: "executable"
        connectedSources: []
        onNewData: (source, data) => {
            const out = (data["stdout"] || "");
            if (source.indexOf("#alive") >= 0) {
                root.running = out.trim() === "yes";
            } else if (source.indexOf("notes.json") >= 0 && root.key) {
                let found = null;
                try {
                    const list = JSON.parse(out).notes || [];
                    for (let i = 0; i < list.length; i++) if (list[i].key === root.key) found = list[i];
                } catch (e) { disconnectSource(source); return; }
                if (found) {
                    if (root.pending !== null) {
                        if (found.text === root.pending || Date.now() - root.pendingAt > 10000) {
                            root.pending = null;                       // Calvista has it
                        } else {
                            found = Object.assign({}, found, { text: root.pending });   // file is older
                        }
                    }
                    root.note = found;
                    root.everFound = true;
                } else if (!root.everFound) {
                    root.run("--note-for " + root.key);   // not made yet: ask again
                } else {
                    root.note = null;                     // deleted in Calvista
                }
            }
            disconnectSource(source);
        }
    }
    Timer {
        interval: 2000; running: true; repeat: true; triggeredOnStart: true
        onTriggered: exec.connectSource('cat "${XDG_DATA_HOME:-$HOME/.local/share}/calvista/notes.json" 2>/dev/null #' + Date.now())
    }
    Timer {
        interval: 10000; running: true; repeat: true; triggeredOnStart: true
        onTriggered: exec.connectSource('pgrep -u "$(id -u)" -x calvista >/dev/null && echo yes || echo no #alive' + Date.now())
    }

    compactRepresentation: MouseArea {
        onClicked: root.expanded = !root.expanded
        Kirigami.Icon { anchors.fill: parent; source: "calvista" }
    }

    fullRepresentation: Item {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 9
        Layout.minimumHeight: Kirigami.Units.gridUnit * 8
        Layout.preferredWidth: Kirigami.Units.gridUnit * 14
        Layout.preferredHeight: Kirigami.Units.gridUnit * 13

        Kirigami.ShadowedRectangle {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.smallSpacing
            radius: 4
            color: root.note ? root.note.color : "#fff59d"
            shadow.size: 10
            shadow.yOffset: 2
            shadow.color: Qt.rgba(0, 0, 0, 0.35)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: Kirigami.Units.smallSpacing * 2
                spacing: 4

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 5
                    visible: root.note !== null
                    Repeater {
                        model: root.paper
                        delegate: Rectangle {
                            required property string modelData
                            width: 13; height: 13; radius: 7
                            color: modelData
                            border.color: "#55000000"
                            border.width: root.note && modelData === root.note.color ? 2 : 1
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.run("--note-color " + root.note.id + " " + parent.modelData.replace("#", ""))
                            }
                        }
                    }
                    // Grip: rest the pointer here, then drag to move the note.
                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 18
                        Row {
                            anchors.centerIn: parent
                            spacing: 3
                            opacity: root.overGrip ? 0.7 : 0.3
                            Repeater {
                                model: 6
                                delegate: Rectangle { width: 3; height: 3; radius: 1.5; color: root.ink }
                            }
                        }
                        HoverHandler {
                            cursorShape: Qt.SizeAllCursor
                            onHoveredChanged: root.setMovable(hovered)
                        }
                        QQC2.ToolTip.visible: root.overGrip
                        QQC2.ToolTip.delay: 800
                        QQC2.ToolTip.text: "Drag here to move the note"
                    }
                    QQC2.Label {
                        text: root.confirmDelete ? "Delete?" : "×"
                        font.pixelSize: root.confirmDelete ? 13 : 18
                        font.bold: root.confirmDelete
                        color: root.ink
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (!root.confirmDelete) { root.confirmDelete = true; undoConfirm.restart(); return; }
                                root.run("--note-delete " + root.note.id);
                                const remove = Plasmoid.internalAction("remove");
                                if (remove) remove.trigger();
                            }
                        }
                        Timer { id: undoConfirm; interval: 3000; onTriggered: root.confirmDelete = false }
                    }
                }

                QQC2.TextArea {
                    id: area
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: root.note !== null
                    // Filled in by the Connections below, never while typing,
                    // so a refresh can't jump the text around.
                    wrapMode: TextEdit.Wrap
                    color: root.ink
                    selectionColor: "#33000000"
                    selectedTextColor: root.ink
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
                    Connections {
                        target: root
                        function onNoteChanged() {
                            if (root.note && !area.activeFocus && !editMenu.visible && area.text !== root.note.text) {
                                area.text = root.note.text;
                            }
                        }
                    }
                    Component.onCompleted: if (root.note) text = root.note.text
                    onTextChanged: if (activeFocus || editMenu.visible) pause.restart()
                    onActiveFocusChanged: {
                        root.typing = activeFocus;
                        if (!activeFocus && root.note && text !== root.note.text) root.save(text);
                    }
                    Timer { id: pause; interval: 1200; onTriggered: if (root.note && area.text !== root.note.text) root.save(area.text) }
                }

                // The note was deleted in Calvista.
                ColumnLayout {
                    visible: root.note === null && root.everFound
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    QQC2.Label { text: "This note was deleted in Calvista."; color: root.ink; wrapMode: Text.Wrap; Layout.fillWidth: true }
                    QQC2.Button { text: "Start a new note"; onClicked: { root.everFound = false; Plasmoid.configuration.noteKey = root.newKey(); } }
                    QQC2.Button { text: "Remove this widget"; onClicked: { const r = Plasmoid.internalAction("remove"); if (r) r.trigger(); } }
                    Item { Layout.fillHeight: true }
                }

                // Waiting for Calvista.
                QQC2.Label {
                    visible: root.note === null && !root.everFound
                    text: root.running ? "Making a new note…" : "Calvista isn't running."
                    color: root.ink
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                }
                QQC2.Button {
                    visible: !root.running
                    text: "Start Calvista"
                    onClicked: { root.run("--hidden"); root.running = true; }
                }
            }
        }
    }
}
