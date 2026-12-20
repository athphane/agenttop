pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

Item {
    id: pane
    required property var session
    required property bool files
    required property string home
    property string expanded: ""
    property string filter: ""
    readonly property string sid: String(session?.id || session?.pid || "")
    readonly property var actions: (session?.live || []).concat(session?.actions || [])
    readonly property int eventSeq: session?.event?.seq ?? -1
    readonly property var records: {
        const q=filter.trim().toLowerCase()
        let rows=[]
        for (let a of actions) {
            if (files) {
                for (let f of a.files || []) {
                    if ((f.path+" "+f.operation+" "+a.cwd).toLowerCase().includes(q))
                        rows.push({action:a,file:f})
                }
            } else if (a.command && (a.command+" "+a.cwd).toLowerCase().includes(q)) {
                rows.push({action:a})
            }
        }
        return rows
    }
    function shortPath(s) {
        if (!s) return ""
        return home && (s===home || s.startsWith(home+"/")) ? "~"+s.slice(home.length) : s
    }
    function reset() {
        expanded=""
        search.clear()
        list.positionViewAtBeginning()
    }
    function reveal() {
        let idx=records.findIndex(r=>r.action.seq===eventSeq)
        if(idx>=0) list.positionViewAtIndex(idx,ListView.Beginning)
    }
    onSidChanged: reset()
    onFilesChanged: reset()
    onEventSeqChanged: if(eventSeq>=0) Qt.callLater(reveal)
    ColumnLayout {
        anchors.fill: parent; spacing: 9
        TextField {
            id: search
            objectName: "actionSearch"
            Layout.fillWidth: true; Layout.preferredHeight: 31; leftPadding: 10; rightPadding: 26
            font.pixelSize: 13; color: "#efeff0"; placeholderTextColor: "#a5a5ad"
            placeholderText: pane.files?"Filter paths or operations…":"Filter commands…"
            selectionColor: "#28574a"
            background: Rectangle { color: "#151517"; radius: 5; border.color: search.activeFocus?"#70e3b4":"#39393d" }
            onTextChanged: { pane.filter=text; list.positionViewAtBeginning() }
            Keys.onEscapePressed: { clear(); focus=false }
            LabelText {
                visible: !!search.text; text: "×"; width: 25; height: parent.height
                horizontalAlignment: Text.AlignHCenter; anchors.right: parent.right
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: search.clear() }
            }
        }
        ListView {
            id: list
            Layout.fillWidth: true; Layout.fillHeight: true; clip: true
            model: pane.records.length
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            delegate: Item {
                id: line
                required property int index
                readonly property var rec: pane.records[index] || ({})
                readonly property var a: rec.action || ({})
                readonly property var f: rec.file
                readonly property string keyId: a.seq+"-"+(f?.path || "")
                readonly property bool open: pane.expanded===keyId
                readonly property bool selected: a.seq===pane.eventSeq
                readonly property bool failed: ["Failed","Declined"].includes(a.outcome)
                readonly property bool inferred: f?.inferred || false
                readonly property string outcome: a.outcome || ""
                width: list.width; height: body.implicitHeight+22
                Rectangle { width: parent.width; height: 1; color: "#343438"; anchors.bottom: parent.bottom }
                Rectangle { visible: line.selected; anchors.fill: parent; color: "#15362f" }
                ColumnLayout {
                    id: body
                    width: parent.width-10; y: 10; spacing: 5
                    RowLayout {
                        Layout.fillWidth: true; spacing: 7
                        LabelText {
                            mono: true; font.pixelSize: 11; color: "#a8a8b1"
                            text: Qt.formatDateTime(new Date((line.a.at || 0)*1000),"dd MMM  hh:mm:ss")
                        }
                        Item { Layout.fillWidth: true }
                        LabelText {
                            color: line.failed?"#ff818d":line.inferred?"#f5bd74":line.outcome==="Running"?"#70e3b4":"#bdc7cf"
                            font.pixelSize: 12; font.weight: Font.Medium
                            text: line.f ? line.f.operation+" · "+(line.inferred?"Inferred":line.outcome) :
                                  line.a.code!=null?"Exit "+line.a.code:line.outcome
                        }
                    }
                    LabelText {
                        id: preview
                        Layout.fillWidth: true; Layout.minimumWidth: 0; visible: !line.open
                        mono: true; font.pixelSize: 13; maximumLineCount: 3
                        wrapMode: Text.WrapAtWordBoundaryOrAnywhere; hint: false
                        text: value.text; color: value.color
                    }
                    TextEdit {
                        id: value
                        visible: line.open
                        Layout.fillWidth: true; Layout.minimumWidth: 0
                        Layout.preferredHeight: contentHeight
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.WrapAtWordBoundaryOrAnywhere
                        font.family: "Adwaita Mono"; font.pixelSize: 13
                        text: line.f?pane.shortPath(line.f.path):line.a.command || ""
                        color: line.f?(line.f.operation==="Read"?"#87bfff":"#f5bd74"):"#e4f2ec"
                        readOnly: true; selectByMouse: true; clip: true
                        selectionColor: "#28574a"; selectedTextColor: "white"
                    }
                    LabelText {
                        Layout.fillWidth: true; Layout.minimumWidth: 0
                        visible: line.open && !!line.f && !!line.a.command
                        text: line.a.command || ""; elide: Text.ElideNone; wrapMode: Text.WrapAnywhere
                        color: "#c5d3cd"; font.pixelSize: 12; mono: true
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        LabelText {
                            Layout.fillWidth: true; Layout.minimumWidth: 0
                            mono: true; font.pixelSize: 11; color: "#9e9ea6"
                            text: (line.a.pid?"PID "+line.a.pid+"  ":"")+pane.shortPath(line.a.cwd)
                            elide: line.open?Text.ElideNone:Text.ElideMiddle; wrapMode: line.open?Text.WrapAnywhere:Text.NoWrap
                        }
                        LabelText {
                            objectName: "expand"+line.index
                            text: line.open?"Less":"Details"; font.pixelSize: 12; color: "#70e3b4"
                            MouseArea {
                                anchors.fill: parent; anchors.margins: -4; cursorShape: Qt.PointingHandCursor
                                onClicked: pane.expanded=line.open?"":line.keyId
                            }
                        }
                    }
                    LabelText {
                        Layout.fillWidth: true; Layout.minimumWidth: 0
                        visible: !!line.f && line.inferred && line.open
                        text: "Shell target · "+line.outcome+(line.a.code!=null?" (exit "+line.a.code+")":"")
                        color: "#bdbdc3"; font.pixelSize: 12
                    }
                }
            }
            LabelText {
                anchors.centerIn: parent; width: parent.width-15
                horizontalAlignment: Text.AlignHCenter; wrapMode: Text.WordWrap; color: "#ababaf"
                visible: !list.count; font.pixelSize: 13
                text: pane.filter?"No matches":pane.files?"No file operations in the recent log.":"No commands in the recent log."
            }
        }
    }
}
