import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ApplicationWindow {
    id: root
    visible: true
    width: Math.min(1380, Screen.desktopAvailableWidth * 0.94)
    height: Math.min(876, Screen.desktopAvailableHeight * 0.91)
    minimumWidth: 860; minimumHeight: 580
    title: "Agenttop — AI Agent Monitor"
    color: "#151517"
    font.family: "Adwaita Sans"
    property color ink: "#f4f4f5"
    property color muted: "#a5a5ad"
    property color rule: "#303033"
    property color panel: "#1b1b1e"
    property color accent: "#70e3b4"
    property color amber: "#f0ba71"
    property color danger: "#ff808b"
    property bool slim: width < 1120
    property bool compact: height < 730
    property int gutter: slim ? 14 : 22
    property var incoming
    property var dataFrame: ({at:0, sessions:[], hosts:[], home:"", cpu:null, rss:0})
    property var history: []
    property var samples: history.filter(s => s.at > dataFrame.at-span)
    property string problem: ""
    property int span: 60
    property bool paused: false
    property bool orbitView: true
    property string detailTab: "commands"
    property bool processView: false
    function mode(orbit) {
        let prev=selected?.id
        showView("sessions")
        orbitView=orbit
        if(prev) selection=prev
        detailTab=orbit?"commands":"stats"
    }
    property bool activityView: false
    property bool workingOnly: false
    property string selection: ""
    property string sortBy: ""
    property bool ascending: false
    property var sessions: dataFrame.sessions
    property var hosts: dataFrame.hosts
    property int working: sessions.filter(s => s.status==="Working").length
    property int idle: sessions.filter(s => s.status==="Idle").length
    property int procs: hosts.reduce((v,h) => v+h.members.length,0)
    property var rows: {
        let q = search.text.trim().toLowerCase()
        let source = processView ? hosts : sessions
        if (activityView) {
            source = []
            for (let s of sessions) {
                for (let e of s.events) {
                    source.push(Object.assign({}, s, {event:e, eventKey:s.id+"-"+e.seq, time:e.at, label:e.text}))
                }
            }
            source.sort((a,b) => b.time-a.time || b.event.seq-a.event.seq)
        }
        let result = source.filter(s => {
            if (!processView && workingOnly && s.status!=="Working") return false
            return [s.agent, s.origin, s.cwd, s.pid, s.model, s.project, s.sid, s.status, s.branch, s.label].join(" ").toLowerCase().includes(q)
        })
        if (sortBy) result.sort((a,b) => {
            let x=a[sortBy] ?? -1, y=b[sortBy] ?? -1
            return (ascending?1:-1) * (x===y?0:(x>y?1:-1))
        })
        return result
    }
    property var selected: rows.find(s => keyFor(s)===selection) || rows[0] || null
    property var host: selected ? hosts.find(h => h.pid===selected.pid) : null
    property string focusKey: selected ? keyFor(selected) : ""
    onFocusKeyChanged: { inspector.contentY=0; copied.stop() }
    onIncomingChanged: if (!paused && incoming) refresh()
    onPausedChanged: if (!paused && incoming) refresh()
    function showView(view) {
        orbitView=false
        processView=view==="processes"
        activityView=view==="activity"
        selection=""; sortBy=""; workingOnly=false; search.clear(); table.contentY=0
    }
    function refresh() {
        dataFrame=incoming
        history=history.filter(s => s.at > incoming.at-300 && s.at<incoming.at).concat([{at:incoming.at, cpu:incoming.cpu, rss:incoming.rss}])
    }
    function keyFor(s) { return String(processView ? s.pid : activityView ? s.eventKey : s.id) }
    function choose(s) {
        selection=keyFor(s)
        if (activityView) {
            let action=s.actions?.find(a=>a.seq===s.event?.seq)
            if(action) detailTab=action.command?"commands":"files"
        }
    }
    function age(t) {
        if(!t) return "—"
        let n=Math.max(0,dataFrame.at-t)
        return n<60?n+"s":n<3600?Math.floor(n/60)+"m":n<86400?Math.floor(n/3600)+"h":Math.floor(n/86400)+"d"
    }
    function count(n) {
        if(n==null) return "—"
        return n>=1e6?(n/1e6).toFixed(2)+"M":n>=1000?(n/1000).toFixed(1)+"k":String(n)
    }
    function mem(n) { return n>=1073741824?(n/1073741824).toFixed(2)+" GiB":(n/1048576).toFixed(1)+" MiB" }
    function shortPath(s) { return s && dataFrame.home && (s===dataFrame.home || s.startsWith(dataFrame.home+"/")) ? "~"+s.slice(dataFrame.home.length) : s || "—" }
    function stateColor(s) { return s==="Working"?accent:s==="Error"?danger:s==="Idle"?muted:amber }
    function move(n) {
        let idx=Math.min(rows.length-1,Math.max(0,rows.indexOf(selected)+n))
        if(idx<0) return
        choose(rows[idx])
        if(!orbitView) table.positionViewAtIndex(idx,ListView.Contain)
    }
    Shortcut { sequence: "Ctrl+F"; onActivated: {if(orbitView)mode(false);search.forceActiveFocus(); search.selectAll()} }
    Shortcut { sequence: "Up"; enabled: !search.activeFocus && !root.activeFocusItem?.hasOwnProperty("cursorPosition"); onActivated: root.move(-1) }
    Shortcut { sequence: "Down"; enabled: !search.activeFocus && !root.activeFocusItem?.hasOwnProperty("cursorPosition"); onActivated: root.move(1) }
    Shortcut { sequence: "Space"; enabled: !search.activeFocus && !root.activeFocusItem?.hasOwnProperty("cursorPosition"); onActivated: root.paused=!root.paused }
    component Dim: LabelText { color: root.muted; font.pixelSize: 13 }
    component Rule: Rectangle { color: root.rule; Layout.fillWidth: true; implicitHeight: 1 }
    component Divider: Rectangle { color: root.rule; implicitWidth: 1; Layout.fillHeight: true }
    component Dot: Rectangle { implicitWidth: 7; implicitHeight: 7; radius: 4; color: root.accent; Layout.alignment: Qt.AlignVCenter }
    component Click: Button {
        id: b
        property bool marked: false
        property bool flatStyle: false
        implicitHeight: 32
        implicitWidth: label.implicitWidth + 22
        padding: 0
        hoverEnabled: true
        contentItem: LabelText {
            id: label
            text: b.text; font.pixelSize: 13; font.weight: Font.Medium
            horizontalAlignment: Text.AlignHCenter
            color: b.marked?root.accent:b.hovered?root.ink:"#d0d0d4"
        }
        background: Rectangle {
            color: b.down?"#353538":b.hovered?"#2c2c30":"transparent"
            radius: 5
            border.color: b.visualFocus ? root.accent : b.flatStyle ? "transparent" : "#3d3d42"
        }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
    }
    component Tab: Click {
        flatStyle: true
        implicitHeight: 36
        Rectangle {
            anchors.bottom: parent.bottom; anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width-22; height: 2; color: root.accent; visible: parent.marked
        }
    }
    component Box: Rectangle { color: root.panel; border.color: root.rule; radius: 8 }
    component Section: LabelText { font.weight: Font.DemiBold; font.pixelSize: 15 }
    component Field: RowLayout {
        property string caption
        property string value
        Layout.fillWidth: true
        Dim { text: parent.caption }
        LabelText { text: parent.value; mono: true; Layout.fillWidth: true; horizontalAlignment: Text.AlignRight; font.pixelSize: 13 }
    }

    ColumnLayout {
        anchors.fill: parent; anchors.margins: root.gutter
        spacing: root.compact?10:16
        RowLayout {
            Layout.fillWidth: true; spacing: 11
            Image { source: "agenttop.svg"; sourceSize: Qt.size(68,68); Layout.preferredWidth: 34; Layout.preferredHeight: 34 }
            LabelText { text: "Agenttop"; font.pixelSize: 21; font.weight: Font.Bold }
            Dim { text: "/"; font.pixelSize: 18 }
            Dim { text: typeof machine==="undefined"?"Local":machine; mono: true; Layout.maximumWidth: 165 }
            Item { Layout.fillWidth: true }
            Tab { objectName: "orbit"; text: "Orbit"; marked: root.orbitView; onClicked: root.mode(true) }
            Tab { objectName: "monitor"; text: "Monitor"; marked: !root.orbitView; onClicked: root.mode(false) }
            Divider { Layout.fillHeight: false; Layout.preferredHeight: 22 }
            Dot { color: root.problem?root.danger:root.paused?root.amber:root.accent }
            Dim { text: root.problem || (root.paused?"Paused":root.incoming?"Live · 1s":"Connecting…"); color: root.problem?root.danger:root.ink }
            Click {
                objectName: "pause"; text: root.paused?"▶  Resume":"Ⅱ  Pause"
                onClicked: root.paused=!root.paused
                Accessible.name: root.paused?"Resume sampling":"Pause display"
            }
        }
        Box {
            visible: !root.orbitView
            Layout.fillWidth: true; Layout.preferredHeight: root.compact ? 141 : 180
            RowLayout {
                anchors.fill: parent; anchors.margins: root.compact?12:18
                spacing: root.slim?15:24
                ColumnLayout {
                    Layout.preferredWidth: root.slim?180:232; Layout.maximumWidth: root.slim?180:232; Layout.fillWidth: false; Layout.fillHeight: true; spacing: 5
                    RowLayout {
                        LabelText { text: "Sessions"; color: "#c6c6ca"; font.weight: Font.Medium }
                        Item { Layout.fillWidth: true }
                        Dim { text: root.procs+" processes"; font.pixelSize: 12 }
                    }
                    LabelText { text: root.incoming?root.sessions.length:"—"; font.pixelSize: 30; font.weight: Font.DemiBold }
                    Item { Layout.fillHeight: true }
                    Row {
                        visible: root.sessions.length>35
                        Layout.fillWidth: true; Layout.preferredHeight: 7
                        Rectangle { width: parent.width*root.working/Math.max(1,root.sessions.length); height: 7; color: root.accent }
                        Rectangle { width: parent.width*(root.sessions.length-root.idle-root.working)/Math.max(1,root.sessions.length); height: 7; color: root.amber }
                        Rectangle { width: parent.width*root.idle/Math.max(1,root.sessions.length); height: 7; color: "#55555c" }
                    }
                    Row {
                        visible: root.sessions.length<=35
                        Layout.fillWidth: true; Layout.preferredHeight: 7; spacing: 3
                        Repeater {
                            model: root.sessions.length<=35 ? root.sessions.length : 0
                            Rectangle {
                                required property int index
                                width: Math.max(1,(parent.width+3)/Math.min(root.sessions.length,35)-3)
                                height: 7; radius: 1
                                color: root.sessions[index]?.status==="Idle"?"#55555c":root.stateColor(root.sessions[index]?.status)
                            }
                        }
                    }
                    RowLayout {
                        Layout.topMargin: 5; spacing: 6
                        Dot {}
                        Dim { text: root.working+" working"; color: root.ink }
                        Item { Layout.fillWidth: true }
                        Dot { color:"#898991" }
                        Dim { text: root.idle+" idle" }
                    }
                    Dim {
                        visible: !root.compact
                        text: root.hosts.length+" process groups" + (root.sessions.length-root.working-root.idle>0?"  ·  "+(root.sessions.length-root.working-root.idle)+" other":"")
                        font.pixelSize: 12
                    }
                }
                Divider {}
                Graph { Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 400; samples: root.samples; span: root.span; metric: "cpu"; tint: root.accent }
                Divider {}
                Graph { Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 400; samples: root.samples; span: root.span; metric: "rss"; tint: "#85b5fa" }
            }
        }
        RowLayout {
            Layout.fillWidth: true; Layout.fillHeight: true; spacing: root.slim?12:16
            Box {
                visible: root.orbitView
                Layout.fillWidth: true; Layout.fillHeight: true; Layout.minimumWidth: 0
                Orbit {
                    anchors.fill: parent; anchors.margins: 1
                    sessions: root.sessions
                    selectedId: root.orbitView?root.focusKey:""
                    paused: root.paused
                    onPick: sid => { root.selection=sid; search.focus=false }
                }
            }
            Box {
                visible: !root.orbitView
                Layout.fillWidth: true; Layout.fillHeight: true; Layout.minimumWidth: 0
                ColumnLayout {
                    anchors.fill: parent; anchors.margins: 1; spacing: 0
                    RowLayout {
                        Layout.fillWidth: true; Layout.margins: 10; spacing: 2
                        Tab { objectName: "sessions"; text: "Sessions  "+root.sessions.length; marked: !root.processView && !root.activityView; onClicked: root.showView("sessions") }
                        Tab { objectName: "activity"; text: "Activity"; marked: root.activityView; onClicked: root.showView("activity") }
                        Tab { objectName: "processes"; text: "Processes  "+root.procs; marked: root.processView; onClicked: root.showView("processes") }
                        Item { Layout.fillWidth: true }
                        Click {
                            visible: !root.processView && !root.activityView && table.width>575; text: root.workingOnly?"✓ Working":"Working"
                            marked: root.workingOnly; flatStyle: true
                            onClicked: { root.workingOnly=!root.workingOnly; table.contentY=0 }
                        }
                        TextField {
                            id: search; objectName: "filter"
                            Layout.preferredWidth: table.width<600?114:table.width<720?136:190; Layout.preferredHeight: 32
                            font.pixelSize: 13; color: root.ink; leftPadding: 10; rightPadding: 24
                            placeholderText: root.slim?"Filter…":"Filter   Ctrl+F"
                            placeholderTextColor: root.muted; selectionColor: "#28574a"
                            background: Rectangle { color: "#151517"; radius: 5; border.color: search.activeFocus?root.accent:"#39393d" }
                            onTextChanged: table.contentY=0
                            Keys.onEscapePressed: { clear(); focus=false }
                            onAccepted: focus=false
                            Click { visible: !!search.text; text: "×"; flatStyle: true; width: 24; anchors.right: parent.right; onClicked: search.clear() }
                        }
                    }
                    Rule {}
                    RowLayout {
                        Layout.fillWidth: true; Layout.preferredHeight: 37; Layout.leftMargin: 18; Layout.rightMargin: 18; spacing: 12
                        component Header: Dim {
                            required property string sortName
                            required property string caption
                            property bool numeric: false
                            horizontalAlignment: numeric?Text.AlignRight:Text.AlignLeft
                            font.pixelSize: 12; font.weight: Font.Medium
                            color: area.containsMouse?root.ink:root.muted
                            text: caption + (root.sortBy===sortName?(root.ascending?" ↑":" ↓"):"")
                            MouseArea {
                                id: area; anchors.fill: parent; anchors.margins: -4; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    root.ascending=root.sortBy===parent.sortName?!root.ascending:!parent.numeric
                                    root.sortBy=parent.sortName
                                    table.contentY=0
                                }
                            }
                        }
                        Header { Layout.fillWidth: true; Layout.preferredWidth: 1.25; Layout.minimumWidth: 0; caption: root.processView?"Agent / PID":"Project / Agent"; sortName: root.processView?"agent":"project" }
                        Header { Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.minimumWidth: 0; caption: root.processView?"Group":root.activityView?"Event":"Activity"; sortName: root.processView?"origin":root.activityView?"label":"status" }
                        Header { visible: table.width>730; Layout.preferredWidth: 143; caption: root.processView?"Directory":"Model"; sortName: root.processView?"cwd":"model" }
                        Header { visible: !root.activityView; Layout.preferredWidth: 75; numeric: true; caption: root.processView?"CPU":"Tokens"; sortName: root.processView?"cpu":"tokens" }
                        Header { Layout.preferredWidth: root.processView?92:root.activityView?90:64; numeric: true; caption: root.processView?"Memory":root.activityView?"Time":"Last"; sortName: root.processView?"rss":root.activityView?"time":"last" }
                    }
                    Rule {}
                    ListView {
                        id: table; objectName: "table"
                        Layout.fillHeight: true; Layout.fillWidth: true; clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: root.rows.length
                        ScrollBar.vertical: ScrollBar {}
                        delegate: Rectangle {
                            id: row; objectName: "row"+index
                            required property int index
                            property var rec: root.rows[index] || ({})
                            property var ev: rec.event || ({})
                            property bool picked: root.focusKey===root.keyFor(rec)
                            width: table.width; height: root.compact || root.activityView ? 56:66
                            color: picked?"#26292a":pointer.containsMouse?"#222225":"transparent"
                            Rectangle { width: 2; height: parent.height; color: root.accent; visible: row.picked }
                            Rectangle { x: 18; width: parent.width-36; height: 1; anchors.bottom: parent.bottom; color: "#2b2b2e" }
                            MouseArea {
                                id: pointer; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                onClicked: { search.focus=false; root.choose(row.rec) }
                            }
                            RowLayout {
                                anchors.fill: parent; anchors.leftMargin: 18; anchors.rightMargin: 18; spacing: 12
                                ColumnLayout {
                                    Layout.fillWidth: true; Layout.preferredWidth: 1.25; Layout.minimumWidth: 0; spacing: 3
                                    LabelText { Layout.fillWidth: true; Layout.minimumWidth: 0; font.weight: Font.DemiBold; text: root.processView?row.rec.agent || "":row.rec.project || "" }
                                    Dim {
                                        Layout.fillWidth: true; Layout.minimumWidth: 0; font.pixelSize: 12
                                        text: root.processView?"PID "+row.rec.pid:row.rec.agent+"  ·  "+row.rec.origin
                                    }
                                }
                                ColumnLayout {
                                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.minimumWidth: 0; spacing: 3
                                    RowLayout {
                                        spacing: 7; Layout.fillWidth: true
                                        Dot { visible: !root.processView; color: !root.activityView?root.stateColor(row.rec.status):row.ev.kind==="error"?root.danger:row.ev.kind==="tool" || row.ev.kind==="done"?root.accent:"#818188" }
                                        LabelText {
                                            Layout.fillWidth: true; Layout.minimumWidth: 0; font.pixelSize: 13
                                            text: (root.processView?row.rec.origin:root.activityView?row.ev.text:row.rec.status) || ""
                                            color: root.processView || root.activityView?root.ink:root.stateColor(row.rec.status)
                                        }
                                    }
                                    Dim {
                                        Layout.fillWidth: true; Layout.minimumWidth: 0; font.pixelSize: 12
                                        text: root.processView?(row.rec.members?.length===1?"1 process":row.rec.members?.length+" processes"):root.activityView?({tool:"Tool call",return:"Tool result",done:"Complete",note:"Update",start:"New turn",stop:"Stopped",error:"Error"})[row.ev.kind] || "":row.rec.live?.[0]?.command?.split("\n")[0] || row.rec.events?.[0]?.text || "Process only"
                                    }
                                }
                                Dim { visible: table.width>730; Layout.preferredWidth: 143; text: root.processView?root.shortPath(row.rec.cwd):row.rec.model || "—"; elide: root.processView?Text.ElideLeft:Text.ElideRight }
                                LabelText {
                                    visible: !root.activityView; Layout.preferredWidth: 75; font.pixelSize: 13; mono: true; horizontalAlignment: Text.AlignRight
                                    text: root.processView?(root.dataFrame.cpu==null?"—":(row.rec.cpu || 0).toFixed(1)+"%"):root.count(row.rec.tokens)
                                }
                                Dim {
                                    Layout.preferredWidth: root.processView?92:root.activityView?90:64; mono: true; horizontalAlignment: Text.AlignRight
                                    text: root.processView?root.mem(row.rec.rss || 0):root.activityView?Qt.formatDateTime(new Date((row.ev.at || 0)*1000), "hh:mm:ss"):root.age(row.rec.last)
                                    Layout.alignment: Qt.AlignVCenter
                                    bottomPadding: root.activityView?17:0
                                    Dim { visible: root.activityView; anchors.top: parent.top; anchors.topMargin: 20; anchors.right: parent.right; font.pixelSize: 11; text: Qt.formatDateTime(new Date((row.ev.at || 0)*1000), "dd MMM") }
                                }
                            }
                        }
                        Column {
                            anchors.centerIn: parent; spacing: 8; visible: !table.count
                            Section { anchors.horizontalCenter: parent.horizontalCenter; text: !root.incoming?"Reading local processes…":search.text || root.workingOnly?"No matches":root.activityView?"No recent activity":"No open "+(root.processView?"agents":"sessions") }
                            Dim { anchors.horizontalCenter: parent.horizontalCenter; text: search.text || root.workingOnly?"Clear the filters to see all rows.":"Start a local coding agent to see it here." }
                            Click { visible: !!search.text || root.workingOnly; anchors.horizontalCenter: parent.horizontalCenter; text: "Clear filters"; onClicked: {search.clear(); root.workingOnly=false} }
                        }
                    }
                }
            }
            Box {
                Layout.minimumWidth: 0; Layout.maximumWidth: Layout.preferredWidth
                Layout.preferredWidth: root.orbitView?Math.min(470,root.width*.358):root.slim?300:Math.min(422,root.width*.31)
                Layout.fillHeight: true
                ColumnLayout {
                    anchors.fill: parent; anchors.margins: 1; spacing: 0
                    RowLayout {
                        Layout.fillWidth: true; Layout.preferredHeight: 56; Layout.leftMargin: 17; Layout.rightMargin: 12
                        Section {
                            Layout.fillWidth: true; Layout.minimumWidth: 0
                            text: root.processView?"Process inspector":root.selected?.project || "Session inspector"
                        }
                        Click {
                            visible: !!root.selected && (root.processView || !!root.selected.sid)
                            text: copied.running?"Copied":root.processView?"Copy PID":"Copy ID"
                            flatStyle: true
                            onClicked: { copier.text=root.processView?root.focusKey:root.selected.sid; copier.selectAll(); copier.copy(); copied.restart() }
                            Timer { id: copied; interval: 1400 }
                            TextEdit { id: copier; visible: false; textFormat: TextEdit.PlainText }
                        }
                    }
                    Rule {}
                    ColumnLayout {
                        visible: !root.processView && !!root.selected
                        Layout.fillWidth: true; Layout.leftMargin: 13; Layout.rightMargin: 13; Layout.topMargin: 10; spacing: 5
                        RowLayout {
                            Layout.fillWidth: true
                            Dot { color: root.stateColor(root.selected?.status) }
                            Dim {
                                Layout.fillWidth: true; Layout.minimumWidth: 0
                                text: (root.selected?.agent || "")+"  ·  "+(root.selected?.origin || "")+"  ·  "+(root.selected?.status || "")
                            }
                            Dim { text: root.age(root.selected?.last); mono: true; font.pixelSize: 12 }
                        }
                        Dim { Layout.fillWidth: true; Layout.minimumWidth: 0; mono: true; font.pixelSize: 11; text: root.shortPath(root.selected?.cwd); elide: Text.ElideMiddle }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 0
                            Tab { objectName: "commands"; text: "Commands"; marked: root.detailTab==="commands"; onClicked: root.detailTab="commands" }
                            Tab { objectName: "files"; text: "Files"; marked: root.detailTab==="files"; onClicked: root.detailTab="files" }
                            Tab { objectName: "stats"; text: "Stats"; marked: root.detailTab==="stats"; onClicked: root.detailTab="stats" }
                        }
                    }
                    ActionList {
                        id: actionList
                        objectName: "actionList"
                        Layout.fillWidth: true; Layout.fillHeight: true; Layout.margins: 13
                        visible: !!root.selected && !root.processView && root.detailTab!=="stats"
                        session: visible?root.selected:null
                        files: root.detailTab==="files"
                        home: root.dataFrame.home
                    }
                    Flickable {
                        id: inspector
                        visible: root.processView || !root.selected || root.detailTab==="stats"
                        Layout.fillHeight: true; Layout.fillWidth: true
                        contentWidth: width; contentHeight: details.implicitHeight+32
                        boundsBehavior: Flickable.StopAtBounds; clip: true
                        ScrollBar.vertical: ScrollBar {}
                        ColumnLayout {
                            id: details
                            property var s: root.selected || ({})
                            property var h: root.host || ({})
                            x: 17; y: 15; width: parent.width-34; spacing: 10
                            visible: !!root.selected
                            LabelText {
                                visible: root.processView; Layout.fillWidth: true; font.pixelSize: 18; font.weight: Font.DemiBold
                                text: (root.processView ? details.s.agent+" · "+details.s.origin : details.s.project) || ""
                            }
                            Dim {
                                visible: root.processView; Layout.fillWidth: true; Layout.topMargin: -6; mono: true; font.pixelSize: 12
                                text: root.shortPath(details.s.cwd); wrapMode: Text.WrapAnywhere; elide: Text.ElideNone
                            }
                            Field { visible: !root.processView && !!details.s.sid; caption: details.s.agent || ""; value: (details.s.origin || "")+"  ·  "+(details.s.sid || "").slice(-8) }
                            Field { visible: !root.processView; caption: "Model"; value: details.s.model || "—" }
                            Field { visible: !root.processView && !!details.s.branch; caption: "Branch"; value: details.s.branch || "" }
                            Repeater {
                                model: root.processView ? details.h.live?.length || 0 : 0
                                LabelText {
                                    required property int index
                                    Layout.fillWidth: true; Layout.minimumWidth: 0
                                    font.pixelSize: 12; mono: true; color: root.accent
                                    text: (details.h.live?.[index]?.pid || "")+"  "+(details.h.live?.[index]?.command || "")
                                    wrapMode: Text.WrapAnywhere; elide: Text.ElideNone
                                }
                            }
                            Field { visible: root.processView; caption: "Uptime"; value: root.age(details.h.start) }
                            Click {
                                visible: root.processView && details.h.count>0
                                Layout.fillWidth: true
                                text: "View sessions ("+(details.h.count || 0)+")    →"
                                onClicked: {
                                    let pid = details.h.pid
                                    root.showView("sessions")
                                    search.text = String(pid)
                                }
                            }
                            Rule { Layout.topMargin: 4; Layout.bottomMargin: 4 }
                            RowLayout {
                                Layout.fillWidth: true
                                Section { text: "PID "+(details.h.pid || "—"); font.pixelSize: 13; mono: true }
                                Item { Layout.fillWidth: true }
                                Dim { text: (root.dataFrame.cpu==null?"—":(details.h.cpu || 0).toFixed(1)+"% CPU")+"  ·  "+root.mem(details.h.rss || 0); font.pixelSize: 12 }
                            }
                            Click {
                                objectName: "inspectGroup"; visible: !root.processView
                                Layout.fillWidth: true
                                text: (details.h.count>1?"Shared by "+details.h.count+" sessions":"Process group")+"    →"
                                onClicked: {
                                    let pid=details.h.pid
                                    root.showView("processes"); root.selection=String(pid)
                                    table.positionViewAtIndex(root.rows.indexOf(root.selected),ListView.Contain)
                                }
                            }
                            Rule { Layout.topMargin: 4; Layout.bottomMargin: 4 }
                            ColumnLayout {
                                Layout.fillWidth: true; visible: !root.processView; spacing: 9
                                RowLayout {
                                    Layout.fillWidth: true
                                    Section { text: "Last context" }
                                    Item { Layout.fillWidth: true }
                                    Dim { mono: true; text: root.count(details.s.context)+(details.s.limit?" / "+root.count(details.s.limit):"") }
                                }
                                Rectangle {
                                    Layout.fillWidth: true; implicitHeight: 5; radius: 2; color: "#3a3a40"
                                    visible: !!details.s.limit && details.s.context!=null
                                    Rectangle {
                                        width: parent.width*Math.min(1,(details.s.context || 0)/(details.s.limit || 1))
                                        height: 5; radius: 2
                                        color: width>parent.width*.85?root.amber:root.accent
                                    }
                                }
                                Field { caption: "Input tokens"; value: root.count(details.s.input) }
                                Field { caption: "Of which cached"; value: root.count(details.s.cached) }
                                Field { caption: "Output tokens"; value: root.count(details.s.output) }
                                Rule { Layout.topMargin: 5; Layout.bottomMargin: 5 }
                            }
                            Section { text: root.processView?"Processes":"Recent activity" }
                            Dim { visible: !root.processView && !details.s.events?.length; text: "No session activity available." }
                            Repeater {
                                model: root.processView ? details.h.members?.length || 0 : details.s.events?.length || 0
                                RowLayout {
                                    id: eventRow
                                    required property int index
                                    property var e: (root.processView?details.h.members:details.s.events)?.[index] || ({})
                                    Layout.fillWidth: true; spacing: 8
                                    Dim {
                                        mono: true; font.pixelSize: 12
                                        text: root.processView?String(eventRow.e.pid || ""):Qt.formatDateTime(new Date((eventRow.e.at || 0)*1000), "hh:mm:ss")
                                    }
                                    Dot {
                                        visible: !root.processView; implicitWidth: 5; implicitHeight: 5
                                        color: eventRow.e.kind==="error"?root.danger:eventRow.e.kind==="tool" || eventRow.e.kind==="done"?root.accent:"#64646d"
                                    }
                                    LabelText {
                                        Layout.fillWidth: true; Layout.minimumWidth: 0; font.pixelSize: 13
                                        text: root.processView?("  ".repeat(Math.min(3,eventRow.e.depth || 0))+(eventRow.e.name || "")):eventRow.e.text || ""
                                        color: eventRow.e.kind==="return"?root.muted:root.ink
                                    }
                                    Dim {
                                        visible: root.processView; font.pixelSize: 12; mono: true
                                        text: (eventRow.e.cpu || 0).toFixed(1)+"%  "+root.mem(eventRow.e.rss || 0)
                                    }
                                }
                            }
                        }
                        Dim { visible: !root.selected; anchors.centerIn: parent; text: "No selection" }
                    }
                }
            }
        }
        RowLayout {
            visible: root.orbitView; Layout.fillWidth: true
            Dim { text: "Local only   /   "+root.procs+" processes   /   "+(root.dataFrame.cpu==null?"—":root.dataFrame.cpu.toFixed(1)+"% CPU")+"   /   "+root.mem(root.dataFrame.rss); font.pixelSize: 12 }
            Item { Layout.fillWidth: true }
            Dim { text: root.slim?"Up to 48 logged actions per session":"Center shows up to 48 actions for the selected session"; font.pixelSize: 12 }
        }
        RowLayout {
            Layout.fillWidth: true; spacing: 6
            visible: !root.orbitView
            Dim { text: root.slim?"Local  ·  100% CPU = 1 core":"Local only    /    100% CPU = 1 core    /    Shared processes counted once"; font.pixelSize: 12 }
            Item { Layout.fillWidth: true }
            Dim { text: "Chart range"; font.pixelSize: 12 }
            Tab { text: "1 min"; implicitHeight: 25; marked: root.span===60; onClicked: root.span=60 }
            Tab { text: "5 min"; implicitHeight: 25; marked: root.span===300; onClicked: root.span=300 }
        }
    }
}
