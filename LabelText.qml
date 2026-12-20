import QtQuick

Text {
    id: label
    property bool mono: false
    font.family: mono ? "Adwaita Mono" : "Adwaita Sans"
    font.pixelSize: 14
    color: "#efeff0"
    textFormat: Text.PlainText
    elide: Text.ElideRight
    verticalAlignment: Text.AlignVCenter
    renderType: Text.NativeRendering
    property bool hint: truncated
    HoverHandler { id: hover; enabled: parent.hint }
    // ToolTip content can be rich text. Keep values plain.
    Rectangle {
        visible: hover.hovered && parent.hint
        z: 20
        color: "#353537"
        radius: 4
        width: Math.min(parent.implicitWidth + 16, 390)
        height: full.implicitHeight + 12
        y: -height
        x: Math.min(0, parent.width - width)
        Text {
            id: full
            width: parent.width - 16
            anchors.centerIn: parent
            font: label.font
            text: label.text
            textFormat: Text.PlainText
            color: "white"
            wrapMode: Text.WrapAnywhere
        }
    }
}
