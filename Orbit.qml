pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// A stable ring of sessions around the selected session's polar activity plot.
Item {
    id: orbit
    required property var sessions
    required property string selectedId
    required property bool paused
    signal pick(string sid)
    readonly property color mint: "#70e3b4"
    readonly property color blue: "#87bfff"
    readonly property color gold: "#f5bd74"
    readonly property color muted: "#a5a5ad"
    readonly property color red: "#ff818d"
    readonly property int perPage: width<640 || height<505 ? 6 : 8
    readonly property int pages: Math.max(1,Math.ceil(sessions.length/perPage))
    property var order: []
    readonly property var ordered: order.map(key => sessions.find(s=>s.id===key)).filter(Boolean)
    readonly property int page: Math.max(0,Math.floor(ordered.findIndex(s=>s.id===selectedId)/perPage))
    readonly property var shown: ordered.slice(page*perPage,(page+1)*perPage)
    readonly property var current: sessions.find(s=>s.id===selectedId)
    readonly property var recent: current ? actions(current).slice(0,48) : []
    readonly property real tau: 2*Math.PI
    // Animate cached shapes together at a bounded rate, independent of display Hz.
    objectName: "orbitDiagram"
    property real elapsed: 0
    readonly property bool moving: visible && !paused && shown.some(s=>s.status==="Working")
    Timer {
        interval: 60; repeat: true; running: orbit.moving
        onTriggered: orbit.elapsed += interval
    }
    function actions(s) { return (s.live||[]).concat(s.actions||[]) }
    function hue(a) {
        if (!a) return "#707983"
        if (a.outcome==="Failed") return red
        if (a.files?.some(f=>f.operation!=="Read")) return gold
        return a.command ? mint : blue
    }
    function changePage(delta) {
        let s=ordered[(page+delta)*perPage]
        if(s) pick(s.id)
    }
    onSessionsChanged: {
        const ids=sessions.map(s=>s.id)
        const next=order.filter(k=>ids.includes(k)).concat(ids.filter(k=>!order.includes(k)))
        if(next.join()!==order.join()) order=next
    }
    component Caption: LabelText { color: orbit.muted; font.pixelSize: 12 }
    component Step: ToolButton {
        id: step
        visible: orbit.pages>1
        implicitWidth: 30; implicitHeight: 28
        contentItem: LabelText { text: step.text; horizontalAlignment: Text.AlignHCenter; font.pixelSize: 19; color: parent.enabled?orbit.mint:"#696970" }
        background: Rectangle { radius: 4; color: step.hovered?"#303437":"transparent"; border.color: "#3b3b41" }
    }
    RowLayout {
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: 18 }
        spacing: 10
        LabelText { text: "Session orbits"; font.pixelSize: 16; font.weight: Font.DemiBold }
        Caption { text: orbit.sessions.filter(s=>s.status==="Working").length+" working  /  "+orbit.sessions.length+" open" }
        Item { Layout.fillWidth: true }
        Step { text: "‹"; enabled: orbit.page>0; onClicked: orbit.changePage(-1) }
        Caption { visible: orbit.pages>1; text: (orbit.page+1)+" / "+orbit.pages }
        Step { text: "›"; enabled: orbit.page+1<orbit.pages; onClicked: orbit.changePage(1) }
        Caption { visible: orbit.pages===1 && orbit.width>610; text: "Select a session to inspect it" }
    }
    Item {
        id: field
        anchors { fill:parent; topMargin: 52; bottomMargin: 48 }
        readonly property real cx: width/2
        readonly property real cy: height/2
        readonly property real rx: Math.max(1,cx-Math.min(110,width*.16))
        readonly property real ry: Math.max(1,cy-(orbit.shown.length%2?Math.min(82,cy*.36):Math.min(55,cy*.26)))
        readonly property real radius: Math.min(rx*.57,ry*.65,165)
        readonly property real node: Math.max(18,Math.min(38,radius*.29))
        function angle(i) {
            let n=orbit.shown.length
            return orbit.tau*i/n+(n===1?0:n%4===0?Math.PI/n:n%2?-Math.PI/2:0)
        }
        function pos(i,t) {
            let a=angle(i)+.62*(1-t)
            return Qt.point(cx+rx*t*Math.cos(a),cy+ry*t*Math.sin(a))
        }
        Canvas {
            id: network
            anchors.fill: parent
            property string signature: orbit.shown.map(s=>s.id+s.status).join() + orbit.selectedId
            onSignatureChanged: requestPaint()
            onPaint: {
                let c=getContext("2d")
                c.reset()
                const x=field.cx,y=field.cy
                c.fillStyle="#303337"
                for(let i=x%24;i<width;i+=24)
                    for(let j=y%24;j<height;j+=24) c.fillRect(i,j,1.2,1.2)
                if(!orbit.shown.length) return
                function ellipse(k) {
                    c.beginPath()
                    for(let i=0;i<=160;i++){
                        let a=orbit.tau*i/160
                        c.lineTo(x+field.rx*k*Math.cos(a), y+field.ry*k*Math.sin(a))
                    }
                    c.stroke()
                }
                c.lineWidth=1; c.strokeStyle="#292e32"; ellipse(.76); ellipse(1.06)
                c.strokeStyle="#40474c"; ellipse(1)
                for(let i=0;i<orbit.shown.length;i++){
                    let s=orbit.shown[i], hot=s.id===orbit.selectedId
                    c.lineWidth=hot?1.6:1
                    c.strokeStyle=hot?"#69d8b0":s.status==="Working"?"#458f80":"#474e55"
                    c.beginPath()
                    for(let j=0;j<=64;j++){
                        let p=field.pos(i,j/64)
                        c.lineTo(p.x,p.y)
                    }
                    c.stroke()
                }
            }
        }
        LabelText { visible: !orbit.shown.length; anchors.centerIn: parent; text: "Waiting for a local agent" }
        Repeater {
            model: orbit.shown.length
            Item {
                id: satellite
                required property int index
                readonly property var session: orbit.shown[index] || ({})
                readonly property bool selected: session.id===orbit.selectedId
                readonly property bool working: session.status==="Working"
                readonly property var events: orbit.actions(session)
                readonly property real r: field.node
                readonly property point center: field.pos(index,1)
                readonly property color tint: selected || working ? orbit.mint : "#9ca9b7"
                readonly property int sides: 3+Array.from(session.id||"").reduce((n,ch)=>n+ch.charCodeAt(0),0)%5
                readonly property bool above: center.y < field.cy-r*1.3
                property int lastAction: events[0]?.at || 0
                property real pulseStart: -2000
                onLastActionChanged: if (running && lastAction) pulseStart=orbit.elapsed
                readonly property bool running: orbit.visible && working && !orbit.paused
                width: Math.min(176,field.width*.30,orbit.shown.length>6?field.width*.215:176)
                height: r*2+44
                x: center.x-width/2; y: center.y-r
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    readonly property real progress: Math.min(1,(orbit.elapsed-satellite.pulseStart)/1250)
                    y: satellite.r-width/2
                    width: satellite.r*2; height: width; radius: width/2; color: "transparent"
                    border.color: orbit.hue(satellite.events[0])
                    visible: satellite.working && progress<1
                    opacity: 1-progress; scale: 1+.75*progress
                }
                // Packets travel along the same parametric arcs as the spokes.
                Rectangle {
                    property real t: (orbit.elapsed%2600)/2600
                    readonly property point pt: field.pos(satellite.index,1-t*.65)
                    x: pt.x-satellite.x-width/2; y: pt.y-satellite.y-height/2
                    visible: satellite.working
                    width: 6; height: 6; radius: 3
                    color: orbit.hue(satellite.events[0])
                }
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: parent.r*2; height: width; radius: width/2
                    color: satellite.selected?"#15362f":"#1b2025"
                    border.width: satellite.selected?2:1
                    border.color: pointer.containsMouse? "#ffffff":satellite.tint
                    Canvas {
                        id: glyph
                        anchors.fill: parent
                        property string signature: satellite.sides+"-"+satellite.tint+satellite.events.slice(0,16).map(a=>orbit.hue(a)).join()
                        onSignatureChanged: requestPaint()
                        onPaint: {
                            let c=getContext("2d")
                            c.reset()
                            let r=width/2,n=satellite.sides
                            c.translate(r,r)
                            c.lineWidth=1.1; c.strokeStyle=satellite.tint
                            for(let j=0;j<3;j++){
                                c.beginPath()
                                for(let i=0;i<=n;i++){
                                    let a=orbit.tau*i/n+orbit.tau*j/(3*n)
                                    c.lineTo(.62*r*Math.cos(a),.62*r*Math.sin(a))
                                }
                                c.stroke()
                            }
                            c.fillStyle=satellite.tint; c.beginPath(); c.arc(0,0,2,0,orbit.tau); c.fill()
                            c.lineWidth=2.2
                            satellite.events.slice(0,16).forEach((e,i)=>{
                                let a=-Math.PI/2+orbit.tau*i/16
                                c.strokeStyle=orbit.hue(e)
                                c.beginPath(); c.arc(0,0,r-5,a,a+.27); c.stroke()
                            })
                        }
                        rotation: satellite.working ? (orbit.elapsed%24000)*360/24000 : 0
                    }
                }
                Rectangle {
                    width: parent.width; height: 38; y: satellite.above ? -42 : parent.r*2+4
                    color: "#f21b1b1e"; radius: 5
                    LabelText {
                        width: parent.width; horizontalAlignment: Text.AlignHCenter
                        text: satellite.session.project==="~"?"~ / "+satellite.session.origin:satellite.session.project || "—"; font.pixelSize: 13; font.weight: Font.DemiBold
                        color: satellite.selected?orbit.mint:"#eceef0"
                    }
                    Caption {
                        width: parent.width; horizontalAlignment: Text.AlignHCenter; y: 18
                        text: (satellite.session.agent || "")+" · "+(satellite.session.status || "")
                        font.pixelSize: field.width<650?10:11
                    }
                }
                MouseArea {
                    id: pointer
                    objectName: "satellite"+satellite.index
                    anchors.fill: parent; anchors.topMargin: satellite.above?-42:0; anchors.bottomMargin: satellite.above?42:0; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: orbit.pick(satellite.session.id)
                }
            }
        }
        Item {
            id: core
            visible: !!orbit.current
            width: field.radius*2; height: width
            x: field.cx-width/2; y: field.cy-height/2
            Rectangle { anchors.fill: parent; radius: width/2; color: "#151c1d"; border.color: "#394348" }
            Canvas {
                id: trace
                anchors.fill: parent
                property string signature: orbit.recent.map(e=>orbit.hue(e)).join()
                onSignatureChanged: requestPaint()
                onPaint: {
                    let c=getContext("2d"), r=width/2
                    c.reset(); c.translate(r,r)
                    // Newest first, clockwise from 12 o'clock, with a slot per operation.
                    for(let i=0;i<48;i++){
                        let a=-Math.PI/2+orbit.tau*i/48
                        let e=orbit.recent[i]
                        c.strokeStyle=e?orbit.hue(e):"#3e494b"
                        c.lineWidth=e?Math.min(4,r*.035):1
                        c.beginPath();c.arc(0,0,r*.94,a,a+.091);c.stroke()
                    }
                }
            }
            Canvas {
                anchors.fill: parent
                property int petals: 5+orbit.recent.filter(e=>e.files?.length).length%7
                property int density: Math.min(32,12+Math.floor(orbit.recent.length/2))
                onPetalsChanged: requestPaint()
                onDensityChanged: requestPaint()
                onPaint: {
                    let c=getContext("2d"), r=width/2
                    c.reset(); c.translate(r,r)
                    // Project a twisted torus into concentric, phase-shifted harmonic curves.
                    c.lineWidth=Math.max(.65,r*.006)
                    for(let k=0;k<density;k++){
                        let q=orbit.tau*k/density
                        c.strokeStyle=k%3===0?"#7fbcf6":"#65e3b3"
                        c.globalAlpha=.42+.23*Math.cos(q)
                        c.beginPath()
                        for(let i=0;i<=480;i++){
                            let a=orbit.tau*i/480
                            let b=a*petals+q
                            let length=r*(.636+.157*Math.cos(b)+.07*Math.cos(q))
                            let theta=a+.104*Math.sin(b)+.09*Math.cos(q)
                            c.lineTo(length*Math.cos(theta),length*Math.sin(theta))
                        }
                        c.stroke()
                    }
                }
                rotation: orbit.current?.status==="Working" ? (orbit.elapsed%64000)*360/64000 : 0
            }
            Column {
                anchors.centerIn: parent; spacing: 0
                LabelText { anchors.horizontalCenter: parent.horizontalCenter; font.pixelSize: Math.min(34,field.radius*.29); font.weight: Font.DemiBold; text: orbit.recent.length }
                Caption { anchors.horizontalCenter: parent.horizontalCenter; text: "actions"; font.pixelSize: Math.min(13,field.radius*.135) }
            }
        }
    }
    RowLayout {
        anchors { left: parent.left; bottom: parent.bottom; right: parent.right; margins: 17 }
        spacing: 7
        Repeater {
            model: ["Command","Write target","Read","Failed"]
            RowLayout {
                required property string modelData
                required property int index
                spacing: 5
                Rectangle { implicitWidth: 7; implicitHeight: 7; radius: 2; color:[orbit.mint,orbit.gold,orbit.blue,orbit.red][parent.index] }
                Caption { text: parent.modelData; Layout.rightMargin: 6 }
            }
        }
        Item { Layout.fillWidth: true }
        Caption { visible: orbit.width>650; text: "Newest at 12 o’clock  ·  clockwise" }
    }
}
