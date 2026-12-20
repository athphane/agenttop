import QtQuick
import QtTest
import ".."

TestCase {
    name: "Agenttop"
    when: windowShown
    Main { id: win; width: 1050; height: 720 }
    function frame(t) {
        let sessions = ["alpha","beta"].map((name, i) => ({
            id:name, sid:name, project:name, cwd:"/work/"+name, agent:"Codex",
            status:i?"Idle":"Working", origin:"CLI", pid:111, model:"test-model",
            actions:[{seq:1,at:100+i,command:"git diff "+name,cwd:"/work",outcome:"Completed",
                files:[{path:name+".qml",operation:"Edit",inferred:true}]}],
            last:100+i, events:[{seq:1,text:"Shell",kind:"tool",at:100+i}]
        }))
        return {at:t,sessions:sessions,hosts:[{pid:111,cpu:1,rss:10,members:[],count:2,agent:"Codex",origin:"CLI",start:1,cwd:"/work"}],rss:10,cpu:1,home:"/home"}
    }
    function clickOn(name) {
        let item = findChild(win.contentItem,name)
        verify(item!==null, name)
        mouseClick(item)
        wait(30)
    }
    function test_session_flow() {
        win.incoming=frame(101)
        wait(100)
        compare(win.rows.length,2)
        compare(win.selected.project,"alpha")
        verify(win.orbitView)
        let diagram=findChild(win.contentItem,"orbitDiagram")
        tryVerify(()=>diagram.elapsed>0)
        clickOn("pause")
        let before=diagram.elapsed
        wait(120)
        compare(diagram.elapsed,before)
        clickOn("pause")
        tryVerify(()=>diagram.elapsed>before)
        clickOn("satellite1")
        compare(win.selected.project,"beta")
        let list=findChild(win.contentItem,"actionList")
        compare(list.records[0].action.command,"git diff beta")
        clickOn("files")
        compare(list.records[0].file.path,"beta.qml")
        let actionSearch=findChild(win.contentItem,"actionSearch")
        actionSearch.text="no-match"
        compare(list.records.length,0)
        clickOn("commands")
        compare(list.records.length,1)
        clickOn("expand0")
        verify(list.expanded!=="")
        clickOn("monitor")
        verify(!win.orbitView)
        clickOn("row1")
        compare(win.selected.project,"beta")
        win.incoming=frame(102)
        compare(win.selected.project,"beta")
        clickOn("inspectGroup")
        compare(win.processView,true)
        compare(win.selected.pid,111)
        clickOn("activity")
        compare(win.rows.length,2)
        compare(win.selected.project,"beta")
        clickOn("sessions")
        let input = findChild(win.contentItem,"filter")
        input.text="xyz"
        compare(win.rows.length,0)
        input.text="ALPH"
        compare(win.rows.length,1)
        clickOn("pause")
        win.incoming=frame(103)
        compare(win.dataFrame.at,102)
        clickOn("pause")
        compare(win.dataFrame.at,103)
        clickOn("processes")
        compare(win.rows.length,1)
    }
}
