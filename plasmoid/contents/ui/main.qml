import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PlasmaComponents
import org.kde.plasma.extras as PlasmaExtras
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root
    property var days: []
    property string updated: ""
    // Plasma doesn't always have ~/.local/bin on its PATH, so look there first.
    readonly property string bin: 'c="$HOME/.local/bin/calvista"; [ -x "$c" ] || c=/usr/bin/calvista; [ -x "$c" ] || c=calvista; "$c"'
    property bool running: true
    function checkRunning() {
        exec.connectSource('pgrep -u "$(id -u)" -x calvista >/dev/null && echo yes || echo no #alive' + Date.now());
    }


    toolTipMainText: "Calvista"
    toolTipSubText: days.length > 0 && days[0].events.length > 0
        ? days[0].label + ": " + days[0].events[0].time + " " + days[0].events[0].title
        : "No upcoming events"

    // Calvista writes this file whenever your calendar changes.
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
            if (source.indexOf("agenda.json") >= 0) {
                try {
                    const j = JSON.parse(data["stdout"]);
                    root.days = j.days || [];
                    root.updated = j.updated || "";
                } catch (e) {
                    root.days = [];
                }
            }
            disconnectSource(source);
        }
    }
    function refresh() {
        exec.connectSource('cat "${XDG_DATA_HOME:-$HOME/.local/share}/calvista/agenda.json" #' + Date.now());
    }
    function openCalvista(arg) {
        exec.connectSource(root.bin + " " + (arg || "") + " >/dev/null 2>&1 & #" + Date.now());
    }
    function run(args) {
        root.openCalvista(args);
    }
    Timer { interval: 30000; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.refresh() }
    Timer { interval: 10000; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.checkRunning() }

    compactRepresentation: MouseArea {
        onClicked: root.expanded = !root.expanded
        Kirigami.Icon { anchors.fill: parent; source: "calvista" }
        PlasmaComponents.Label {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: parent.height * 0.12
            text: new Date().getDate()
            font.pixelSize: parent.height * 0.32
            font.bold: true
            color: "#1b1b1f"
        }
    }

    fullRepresentation: ColumnLayout {
        Layout.minimumWidth: Kirigami.Units.gridUnit * 18
        Layout.minimumHeight: Kirigami.Units.gridUnit * 16
        Layout.preferredWidth: Kirigami.Units.gridUnit * 20
        Layout.preferredHeight: Kirigami.Units.gridUnit * 24
        spacing: Kirigami.Units.smallSpacing

        RowLayout {
            Layout.fillWidth: true
            PlasmaExtras.Heading { level: 3; text: "Agenda"; Layout.fillWidth: true }
            PlasmaComponents.ToolButton { icon.name: "list-add"; text: "New"; onClicked: root.openCalvista("--new") }
            PlasmaComponents.ToolButton { icon.name: "calvista"; text: "Open"; onClicked: root.openCalvista("") }
        }

        // Shown when Calvista isn't running: nothing updates until it is.
        RowLayout {
            Layout.fillWidth: true
            visible: !root.running
            Kirigami.Icon { source: "dialog-warning"; implicitWidth: Kirigami.Units.iconSizes.small; implicitHeight: implicitWidth }
            PlasmaComponents.Label { text: "Calvista isn't running."; Layout.fillWidth: true; wrapMode: Text.Wrap }
            PlasmaComponents.Button { text: "Start it"; onClicked: { root.run("--hidden"); root.running = true; } }
        }
        PlasmaComponents.ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            ListView {
                id: list
                clip: true
                model: root.days
                spacing: Kirigami.Units.largeSpacing
                delegate: ColumnLayout {
                    width: list.width
                    spacing: 2
                    required property var modelData
                    PlasmaComponents.Label {
                        text: modelData.label
                        font.bold: true
                        color: modelData.today ? Kirigami.Theme.highlightColor : Kirigami.Theme.textColor
                    }
                    Repeater {
                        model: modelData.events
                        delegate: MouseArea {
                            required property var modelData
                            Layout.fillWidth: true
                            implicitHeight: row.implicitHeight + 4
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.openCalvista("--event " + modelData.id)
                            RowLayout {
                                id: row
                                anchors.fill: parent
                                spacing: Kirigami.Units.smallSpacing
                                Rectangle { width: 4; Layout.fillHeight: true; radius: 2; color: modelData.color }
                                PlasmaComponents.Label {
                                    text: modelData.time
                                    opacity: 0.7
                                    Layout.preferredWidth: Kirigami.Units.gridUnit * 4
                                }
                                ColumnLayout {
                                    spacing: 0
                                    Layout.fillWidth: true
                                    PlasmaComponents.Label { text: modelData.title; elide: Text.ElideRight; Layout.fillWidth: true }
                                    PlasmaComponents.Label {
                                        visible: modelData.location !== ""
                                        text: modelData.location
                                        opacity: 0.6
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        PlasmaComponents.Label {
            visible: root.days.length === 0
            text: "No upcoming events.\nIs Calvista running?"
            horizontalAlignment: Text.AlignHCenter
            Layout.fillWidth: true
            opacity: 0.7
        }
    }
}
