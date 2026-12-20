import QtQuick

Item {
    id: graph
    required property var samples
    required property string metric
    required property color tint
    required property int span
    property bool cpu: metric === "cpu"
    property var values: samples.filter(s => s[metric] != null)
    property real end: samples.length ? samples[samples.length-1].at : 0
    property real peak: values.reduce((v,s) => Math.max(v, s[metric]), 0)
    property real ceiling: cpu ? Math.max(5, Math.ceil(peak / 5) * 5) : Math.max(134217728, Math.ceil(peak / 134217728) * 134217728)
    property var current: values.length ? values[values.length-1][metric] : null
    function format(v) {
        if (v === null) return "—"
        if (cpu) return v.toFixed(1) + "%"
        return v >= 1073741824 ? (v / 1073741824).toFixed(2) + " GiB" : (v / 1048576).toFixed(1) + " MiB"
    }
    onValuesChanged: plot.requestPaint()
    onSpanChanged: plot.requestPaint()
    Row {
        x: 0; y: 0; spacing: 9
        LabelText { text: graph.cpu ? "CPU usage" : "Memory · RSS"; font.weight: Font.Medium; color: "#c6c6ca" }
    }
    LabelText {
        y: 20; text: graph.format(graph.current)
        font.pixelSize: 26; font.weight: Font.DemiBold
    }
    LabelText {
        anchors.right: parent.right; y: 6; font.pixelSize: 12
        color: "#a6a6ae"; mono: true
        text: graph.values.length ? "Peak " + graph.format(graph.peak) : "Sampling…"
    }
    LabelText {
        id: high
        y: plot.y-5; font.pixelSize: 11; color: "#a6a6ae"; mono: true
        text: graph.cpu ? graph.ceiling+"%" : graph.format(graph.ceiling)
    }
    LabelText {
        y: plot.y+plot.height-11; font.pixelSize: 11; color: "#a6a6ae"; mono: true
        text: graph.cpu ? "0%" : "0"
    }
    Canvas {
        id: plot
        x: high.width+9; y: 61; width: parent.width-x; height: parent.height - y - 22
        onPaint: {
            let c = getContext("2d")
            c.reset()
            const w = width-8, h = height-7
            c.strokeStyle = "#343438"; c.lineWidth = 1
            for (let i = 0; i < 3; ++i) {
                let y = Math.floor(3 + h*i/2) + .5
                c.beginPath(); c.moveTo(0,y); c.lineTo(width,y); c.stroke()
            }
            c.strokeStyle = graph.tint; c.lineWidth = 2; c.lineJoin = "round"
            let x,y,prev = 0
            c.beginPath()
            for (let s of graph.values) {
                x = 4 + w * (1 - (graph.end - s.at) / graph.span)
                y = 3 + h * (1 - s[graph.metric] / graph.ceiling)
                if (s.at - prev > 2) c.moveTo(x,y)
                else c.lineTo(x,y)
                prev = s.at
            }
            c.stroke()
            if (prev) {
                c.fillStyle = graph.tint
                c.beginPath(); c.arc(x,y,3.3,0,Math.PI*2); c.fill()
            }
        }
        MouseArea {
            id: hover
            anchors.fill: parent; hoverEnabled: true
            property real target: graph.end - graph.span * (1 - (mouseX-4) / Math.max(1,width-8))
            property var point: containsMouse ? graph.values.find(v => Math.abs(v.at-target) <= 0.55) : null
        }
        Rectangle {
            visible: !!hover.point
            x: hover.mouseX; width: 1; height: parent.height; color: "#808084"
            Rectangle {
                width: tip.width + 16; height: 26; radius: 4
                color: "#39393c"; y: -26
                x: Math.max(-parent.x, Math.min(-width/2,plot.width - parent.x - width))
                LabelText {
                    id: tip; anchors.centerIn: parent; font.pixelSize: 12; mono: true
                    text: hover.point ? Qt.formatDateTime(new Date(hover.point.at*1000), "hh:mm:ss") + "  " + graph.format(hover.point[graph.metric]) : ""
                }
            }
        }
    }
    LabelText { anchors.bottom: parent.bottom; color: "#a6a6ae"; font.pixelSize: 12; text: graph.span===60 ? "60s ago" : "5m ago" }
    LabelText { anchors.bottom: parent.bottom; anchors.right: parent.right; color: "#a6a6ae"; font.pixelSize: 12; text: graph.end ? Qt.formatDateTime(new Date(graph.end*1000), "hh:mm:ss") : "—" }
}
