import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import monitor


class MonitorTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_incremental_and_rotation(self):
        log = monitor.Log()
        path = self.root / "rollout-unit.jsonl"
        path.write_text('{"type":"event_msg","payload":{"type":"task_started"}}\n{"type":')
        self.assertEqual(log.read(path)["status"], "Working")
        self.assertEqual(len(log.read(path)["events"]), 1)
        with path.open("a") as f:
            f.write('"event_msg","payload":{"type":"task_complete"}}\ninvalid\n')
        d = log.read(path)
        self.assertEqual((d["status"], len(d["events"])), ("Idle", 2))
        path.write_text('{}\n')
        self.assertEqual(log.read(path)["events"], [])

    def test_codex_token_usage_and_privacy(self):
        log = monitor.Log()
        log.ingest(dict(type="session_meta", payload=dict(id="a",cwd="/src",originator="codex-tui")))
        log.ingest(dict(type="event_msg", payload=dict(type="token_count", info=dict(
            total_token_usage=dict(total_tokens=250, input_tokens=200, cached_input_tokens=50, output_tokens=50),
            last_token_usage=dict(total_tokens=180), model_context_window=8000))))
        log.ingest(dict(type="response_item", payload=dict(type="function_call", name="exec_command",
                   arguments='{"cmd":"git show --token=private-data"}', call_id="c")))
        log.ingest(dict(type="response_item", payload=dict(type="function_call_output", call_id="c",
                                                          output="private-data")))
        self.assertEqual((log.data["tokens"], log.data["context"]), (250, 180))
        self.assertEqual(log.events[-1]["text"], "Shell · git returned")
        self.assertNotIn("private-data", str(vars(log)))

    def test_codex_completed_items(self):
        log=monitor.Log()
        def complete(**item):
            log.ingest(dict(type="event_msg",payload=dict(type="item_completed", item=item)))
        complete(type="CommandExecution",command=["zsh","-lc","make test > report.txt"],
                 exit_code=1, status="failed", cwd="file:///my%20project", aggregated_output="never-show")
        a=log.actions[-1]
        self.assertEqual((a["code"],a["outcome"],a["command"],a["cwd"]),(1,"Failed","make test > report.txt","/my project"))
        self.assertTrue(a["files"][0]["inferred"])
        self.assertEqual(a["files"][0]["path"],"report.txt")
        complete(type="FileChange",status="completed",changes={
                 "src/a.py":dict(type="update",move_path="src/b.py",unified_diff="never-show"),
                 "src/delete.py":dict(type="delete")})
        a=log.actions[-1]
        self.assertEqual(a["outcome"],"Completed")
        self.assertEqual([f["path"] for f in a["files"]],["src/a.py","src/b.py","src/delete.py"])
        self.assertFalse(any(f["inferred"] for f in a["files"]))
        self.assertNotIn("never-show",str(vars(log)))

    def test_claude_interleaved_results(self):
        log=monitor.Log()
        log.ingest(dict(type="assistant",message=dict(content=[
            dict(type="tool_use",name="Edit",id="a",input=dict(file_path="/a",new_string="hidden-edit")),
            dict(type="tool_use",name="Bash",id="b",input=dict(command="git status -sb"))])))
        self.assertEqual(log.actions[0]["outcome"],"Requested")
        log.ingest(dict(type="user",message=dict(content=[
            dict(type="tool_result",tool_use_id="b",content="hidden-result"),
            dict(type="tool_result",tool_use_id="a",is_error=True)])))
        self.assertEqual(log.actions[1]["command"],"git status -sb")
        self.assertEqual([a["outcome"] for a in log.actions],["Failed","Completed"])
        self.assertNotIn("hidden-",str(vars(log)))

    def test_command_cleanup(self):
        cmd = "API_KEY=qwerty curl -H 'Authorization: Bearer secret' https://me:pass@host; cat > 'new file' <<'TAG'\nprivate\nTAG\ngit status"
        clean = monitor.display_command(cmd)
        for part in ("qwerty","secret","me:pass","private"):
            self.assertNotIn(part,clean)
        self.assertIn("git status", clean)
        self.assertEqual(monitor.possible_writes(clean)[0]["path"],"new file")
        self.assertEqual(monitor.display_command("grep -h hello"),"grep -h hello")
        self.assertEqual(monitor.possible_writes("echo 'foo > bar'"),[])
        self.assertEqual(monitor.patch_files("*** Update File: foo.py\n+x")[0]["path"],"foo.py")

    def test_discovery_and_grouping(self):
        self.assertEqual(monitor.provider("node", ["node","/app/@anthropic-ai/claude-code/cli.js"]), "Claude")
        self.assertIsNone(monitor.provider("node", ["node", "/work/test.js", "codex"]))
        self.assertIsNone(monitor.provider("codex-code-mode", ["codex-code-mode-host"]))
        procs = {i:monitor.Process(i, parent, name, 0, 0, 1, agent) for i,parent,name,agent in [
            (1,0,"node","Codex"),(2,1,"codex","Codex"),(3,2,"helper",None),
            (4,3,"claude","Claude"),(5,4,"bash",None),(6,0,"firefox",None)]}
        groups = dict(monitor.groups(procs))
        self.assertEqual(set(groups), {2,4})
        self.assertEqual(sorted(p for g in groups.values() for p,_ in g), [1,2,3,4,5])

    def test_live_claude_marker_and_exit(self):
        # A harmless named sleeper exercises /proc discovery without invoking an AI.
        p = subprocess.Popen(["claude","-c","import time;time.sleep(15)"], executable=sys.executable)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        (self.root/"sessions").mkdir()
        (self.root/"sessions"/f"{p.pid}.json").write_text(json.dumps(dict(sessionId="abc",cwd="/src")))
        folder = self.root/"projects"/"-src"
        folder.mkdir(parents=True)
        path = folder/"abc.jsonl"
        path.write_text(json.dumps(dict(type="assistant",sessionId="abc",cwd="/src",
            timestamp="2026-01-01T00:00:00Z",message=dict(model="claude-test",
            content=[dict(type="tool_use",name="Bash",input={"command":"ls --password=secret"})])))+"\n")
        with patch.object(monitor, "CLAUDE", self.root):
            sample=monitor.Sampler()
            d=sample.sample()
            row=next(s for s in d["sessions"] if s["pid"]==p.pid)
            self.assertEqual(row["events"][0]["text"], "Shell · ls")
            self.assertEqual(row["agent"], "Claude")
            self.assertNotIn("secret", str(row))
            with path.open("a") as f:
                f.write('{"type":"assistant","message":{"stop_reason":"end_turn"}}\n')
                f.write('{"type":"cost-state","modelUsage":{"test":{"inputTokens":10,"cacheReadInputTokens":3,"outputTokens":5}}}\n')
            d=sample.sample()
            row=next(s for s in d["sessions"] if s["pid"]==p.pid)
            self.assertEqual((row["tokens"],row["status"]),(18,"Idle"))
            p.terminate()
            p.wait()
            self.assertFalse(any(s["pid"]==p.pid for s in sample.sample()["sessions"]))

    def test_shared_host_accounting(self):
        files=[]
        for i in range(2):
            path=self.root/f"rollout-{i}.jsonl"
            path.write_text(json.dumps(dict(type="session_meta",payload=dict(id=str(i),cwd="/src")))+"\n")
            files.append(path)
        pid=os.getpid()
        host=monitor.Process(pid,0,"codex",0,1,1024,"Codex",("codex","app-server"))
        with patch.object(monitor,"processes",return_value={pid:host}), patch.object(monitor,"sessions",return_value=files):
            d=monitor.Sampler().sample()
            self.assertEqual((len(d["sessions"]),d["hosts"][0]["count"],d["rss"]),(2,2,1024))
