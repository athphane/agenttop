"""Read-only Linux agent sampler. Emits one snapshot per line to the Qt client."""
import json
import os
import re
import shlex
import stat
import sys
import time
from collections import defaultdict, deque
from datetime import datetime
from pathlib import Path
from dataclasses import dataclass
from urllib.parse import unquote

TICKS = os.sysconf("SC_CLK_TCK")
PAGE = os.sysconf("SC_PAGE_SIZE")
BOOT = int(next(line.split()[1] for line in Path("/proc/stat").read_text().splitlines()
                if line.startswith("btime ")))

HOME = Path.home()
CLAUDE = Path(os.environ.get("CLAUDE_CONFIG_DIR", HOME / ".claude"))
PROVIDERS = {"codex": "Codex", "claude": "Claude", "claude-code": "Claude",
             "gemini": "Gemini", "opencode": "OpenCode", "aider": "Aider",
             "cursor-agent": "Cursor", "copilot": "Copilot"}
MAX_TAIL = 4 * 1024 * 1024


def epoch(value):
    try:
        return int(datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp())
    except (AttributeError, ValueError, OverflowError):
        return 0


def tool_name(data):
    """Only emit identifiers. Never forward arguments, commands or model messages."""
    name = data.get("name", "")
    if name == "exec":
        inner = re.search(r'\btools\.(\w+)', data.get("input", ""))
        if inner:
            name = inner[1]
    if name in ("Bash", "exec_command", "shell_command"):
        # Show only recognized executable names. Ignore paths, flags and literals.
        args = data.get("input", {})
        if not args and isinstance(data.get("arguments"), str):
            try:
                args = json.loads(data["arguments"])
            except ValueError:
                pass
        if isinstance(args, dict):
            cmd = args.get("cmd") or args.get("command") or ""
            if isinstance(cmd, str) and cmd.strip():
                exe = cmd.split(maxsplit=1)[0]
                if exe in {"ls", "cat", "git", "rg", "grep", "find", "sed", "pwd", "go", "cargo",
                           "php", "composer", "python", "python3", "node", "npm", "pnpm", "bun",
                           "make", "cmake", "pytest", "vim", "curl", "docker", "podman"}:
                    return "Shell · " + exe
    if not re.fullmatch(r"[\w.:-]{1,120}", name):
        return "Tool call"
    aliases = {"exec_command": "Shell", "exec": "Code", "write_stdin": "Terminal",
               "apply_patch": "Apply patch", "view_image": "View image",
               "update_plan": "Update plan", "request_user_input_async": "Ask user"}
    return aliases.get(name, name.removeprefix("mcp__").replace("__", " / "))


SHELLS = {"sh", "bash", "zsh", "fish", "dash", "ksh"}
HEREDOC = re.compile(r"<<-?\s*['\"]?(\w+)['\"]?[^\n]*\n[\s\S]*?^\t*\1[ \t]*$", re.M)
VALUE = r"""(?:"[^"]*"|'[^']*'|[^\s;&|]+)"""
SECRET = re.compile(r"""(?ix)
    (?<![\w.-]) ( (?:[\w.-]*(?:password|passwd|secret|token|api[_-]?key|access[_-]?key|credential|private[_-]?key)
         |--?(?:user|password|token|header|cookie)|(?-i:-u|-H|-b))
       ['"]?\s*(?:[:=]\s*|\s+)
    )""" + VALUE)


def display_command(cmd):
    """Show local commands as plain text. Drop heredoc bodies and common credentials."""
    if isinstance(cmd, list):
        if not cmd:
            return ""
        if Path(cmd[0]).name in SHELLS and len(cmd)>2 and cmd[1].startswith("-") and "c" in cmd[1]:
            cmd = cmd[2]
        else:
            cmd = shlex.join(cmd)
    if not isinstance(cmd, str):
        return ""
    cmd = HEREDOC.sub(r"<<\1  [body hidden]", cmd[:65536])
    cmd = re.sub(r"(?m)<<-?\s*['\"]?\w+['\"]?\s*\n[\s\S]*", "<< [body hidden]", cmd)
    cmd = re.sub(r"(?i)(https?://)[^/\s@]+@", r"\1•••@", cmd)
    cmd = re.sub(r"(?i)(bearer\s+)[^\s'\";]+", r"\1•••", cmd)
    cmd = re.sub(r"(?i)(authorization:\s*(?:basic|bearer)\s+)[^\s'\";]+", r"\1•••", cmd)
    cmd = SECRET.sub(r"\1•••", cmd)
    cmd = re.sub(r"\b(?:sk-|gh[pousr]_|github_pat_)[a-zA-Z0-9_-]{12,}", "•••", cmd)
    cmd = re.sub(r"[\x00-\x08\x0b-\x1f\x7f\u202a-\u202e\u2066-\u2069]", "", cmd).strip()
    return cmd[:4096] + (" …" if len(cmd)>4096 else "")


def local_path(path):
    return unquote(path[7:]) if path.startswith("file:///") else path


def file_info(path, operation, inferred=False):
    return dict(path=local_path(path)[:1024], operation=operation, inferred=inferred)


def possible_writes(cmd):
    """Conservative hints from common literal shell destinations, never run the shell."""
    files = {}
    def add(path, op="Write"):
        if path and not path.startswith(("-", "/dev/", "/proc/", "&", "[")) and not re.search(r'[$*?\x00-\x1f`]|•••', path):
            files[path] = file_info(path, op, True)
    for line in cmd.splitlines():
        try:
            lexer = shlex.shlex(line, posix=True, punctuation_chars=";&|<>")
            lexer.whitespace_split = True
            tokens = list(lexer)
        except ValueError:
            continue
        args = []
        for i, word in enumerate(tokens+[";"]):
            if word in (">", ">>", "&>") and i+1<len(tokens):
                add(tokens[i+1])
            if word in (";", "|", "&&", "||", "&"):
                if args:
                    exe = Path(args[0]).name
                    names = [a for a in args[1:] if not a.startswith("-")]
                    if exe in ("tee","touch","rm","unlink"):
                        for path in names:
                            add(path, "Delete" if exe in ("rm","unlink") else "Write")
                    elif names and exe in ("cp","mv"):
                        add(names[-1], "Move to" if exe=="mv" else "Copy to")
                    elif names and exe in ("sed","perl") and any(a.startswith("-i") for a in args):
                        add(names[-1], "Edit")
                args = []
            else:
                args.append(word)
    return list(files.values())[:40]


def patch_files(patch):
    if not isinstance(patch, str):
        return []
    return [file_info(path, op) for op,path in re.findall(
        r"^\*\*\* (Add|Update|Delete|Move to)(?: File)?: (.+)$", patch, re.M)[:80]]


def change_files(changes):
    files = []
    pairs = changes.items() if isinstance(changes,dict) else ((c["path"], c) for c in changes)
    for path, change in pairs:
        kind = change.get("kind", change)
        op = kind.get("type", "edit") if isinstance(kind, dict) else str(kind)
        files.append(file_info(path, op.capitalize()))
        target = kind.get("move_path") if isinstance(kind,dict) else None
        if target:
            files.append(file_info(target, "Move to"))
    return files[:80]


def shell_sample(proc, direct_codex=False):
    """Use the thread tag for shared servers and commands that replaced their shell."""
    shell = proc.name in SHELLS
    if not shell and not direct_codex:
        return None
    base = Path("/proc") / str(proc.pid)
    try:
        cwd = os.readlink(base/"cwd")
        sid = ""
        try:
            with (base/"environ").open("rb") as fp:
                sid = next((x[16:].decode("ascii", "ignore") for x in fp.read(131072).split(b"\0")
                            if x.startswith(b"CODEX_THREAD_ID=")), "")
        except OSError:
            pass
        if not shell and not sid:
            return None
        with (base/"cmdline").open("rb") as fp:
            argv = fp.read(65536).decode(errors="replace").rstrip("\0").split("\0")
        if shell and (len(argv)<3 or not argv[1].startswith("-") or "c" not in argv[1]):
            return None
        cmd = display_command(argv[2] if shell else argv)
        if not cmd:
            return None
        return dict(command=cmd, cwd=cwd, pid=proc.pid, thread=sid,
                    at=int(proc.start), outcome="Running", files=possible_writes(cmd), seq=-proc.pid)
    except OSError:
        return None


class Log:
    def __init__(self):
        self.pos = self.ino = 0
        self.data = {"model": "", "branch": "", "origin": "", "cwd": "", "sid": "",
                     "status": "Unknown", "last": 0, "tokens": None, "input": None,
                     "output": None, "cached": None, "context": None, "limit": None}
        self.events = deque(maxlen=60)
        self.calls = {}
        self.actions = deque(maxlen=48)
        self.pending = {}
        self.sequence = 0

    def event(self, when, what, kind, status="Working"):
        self.data.update(status=status, last=when)
        self.sequence += 1
        self.events.append(dict(seq=self.sequence, at=when, text=what, kind=kind))

    def action(self, when, *, command="", files=None, cwd="", outcome="Requested", code=None, call=None):
        if not command and not files:
            return
        result = dict(command=command, files=files or possible_writes(command),
                      cwd=local_path(cwd or self.data["cwd"]), at=when, seq=self.sequence, outcome=outcome, code=code)
        self.actions.append(result)
        if call:
            self.pending[call] = result
            if len(self.pending)>100:
                del self.pending[next(iter(self.pending))]

    def tool(self, when, tool, call):
        name = tool.get("name")
        args = tool.get("input") or tool.get("arguments") or {}
        if name=="apply_patch":
            if isinstance(args,dict):
                args=args.get("patch","")
            self.action(when, files=patch_files(args), call=call)
            return
        if name not in ("Bash","exec_command","shell_command","shell","Read","Edit","MultiEdit","Write","NotebookEdit"):
            return
        if isinstance(args,str):
            args = json.loads(args)
        if name in ("Bash","exec_command","shell_command","shell"):
            command = display_command(args.get("command") or args.get("cmd"))
            self.action(when, command=command, cwd=args.get("workdir") or args.get("cwd"), call=call)
        else:
            path = args.get("file_path") or args.get("notebook_path")
            if path:
                self.action(when, files=[file_info(path,name)], call=call)

    def complete(self, when, item):
        kind = item.get("type")
        call = item.get("id") or item.get("call_id")
        code = item.get("exit_code")
        status = item.get("status") or ("completed" if item.get("success", True) else "failed")
        outcome = {"completed":"Completed", "failed":"Failed", "declined":"Declined",
                   "inProgress":"Running", "in_progress":"Running"}.get(status, "Returned")
        if code is not None:
            outcome = "Failed" if code else "Completed"
        cmd, files = "", []
        if kind in ("CommandExecution", "command_execution", "exec_command_end"):
            cmd = display_command(item.get("command"))
            if not cmd:
                return
            label = "Shell · " + cmd.splitlines()[0][:96]
        elif kind in ("FileChange", "file_change", "patch_apply_end"):
            files = change_files(item.get("changes", {}))
            if not files:
                return
            label = files[0]["operation"] + " · " + Path(files[0]["path"]).name
        else:
            return
        self.event(when, label, "error" if outcome=="Failed" else "tool")
        prev = self.pending.pop(call, None)
        if prev and prev in self.actions:
            self.actions.remove(prev)
        self.action(when, command=cmd, files=files, cwd=item.get("cwd"), outcome=outcome, code=code)

    def ingest(self, obj):
        t = obj.get("type")
        when = epoch(obj.get("timestamp"))
        p = obj.get("payload") or {}
        d = self.data
        if t == "session_meta":
            d.update(sid=p.get("id", ""), cwd=p.get("cwd", ""), origin=p.get("originator", ""),
                     branch=(p.get("git") or {}).get("branch", ""))
            if p.get("thread_source") == "guardian_review":
                d["origin"] = "Auto-review"
            elif isinstance(p.get("source"), dict) and "subagent" in p["source"]:
                d["origin"] = "Subagent"
        elif t in ("turn_context", "token_usage_record"):
            d["model"] = p.get("model") or d["model"]
        elif t == "event_msg":
            kind = p.get("type")
            if kind in ("item_completed", "exec_command_end", "patch_apply_end"):
                self.complete(when, p.get("item") or p)
            elif kind == "token_count":
                info = p.get("info") or {}
                use = info.get("total_token_usage") or {}
                if use:
                    d.update(tokens=use.get("total_tokens"), input=use.get("input_tokens"),
                             output=use.get("output_tokens"), cached=use.get("cached_input_tokens"),
                             context=(info.get("last_token_usage") or {}).get("total_tokens"),
                             limit=info.get("model_context_window"))
            elif kind in ("task_started", "turn_started"):
                self.event(when, "Turn started", "start")
            elif kind in ("task_complete", "turn_complete"):
                self.event(when, "Turn completed", "done", "Idle")
            elif kind == "turn_aborted":
                self.event(when, "Turn stopped", "stop", "Idle")
            elif kind == "error":
                self.event(when, "Agent error", "error", "Error")
            elif kind == "context_compacted":
                self.event(when, "Context compacted", "note")
        elif t == "response_item":
            kind = p.get("type", "")
            if kind in ("function_call", "custom_tool_call"):
                name = tool_name(p)
                if len(self.calls) > 256:
                    self.calls.clear()
                self.calls[p.get("call_id")] = name
                self.event(when, name, "tool")
                self.tool(when, p, p.get("call_id"))
            elif kind in ("function_call_output", "custom_tool_call_output"):
                name = self.calls.pop(p.get("call_id"), "Tool")
                self.event(when, name + " returned", "return")
                action = self.pending.pop(p.get("call_id"), None)
                if action:
                    action["outcome"] = "Returned"
            elif kind == "message" and p.get("role") == "assistant":
                self.event(when, "Assistant message", "note")
            elif kind == "web_search_call":
                self.event(when, "Web search", "tool")
        elif t in ("user", "assistant", "system"):
            d.update(cwd=obj.get("cwd") or d["cwd"], sid=obj.get("sessionId") or d["sid"],
                     branch=obj.get("gitBranch") or d["branch"])
            msg = obj.get("message") or {}
            content = msg.get("content", [])
            blocks = [x for x in content if isinstance(x, dict)] if isinstance(content, list) else []
            if t == "user":
                results = [x for x in blocks if x.get("type") == "tool_result"]
                if results:
                    for result in results:
                        failed = result.get("is_error")
                        action = self.pending.pop(result.get("tool_use_id"), None)
                        if action:
                            action["outcome"] = "Failed" if failed else "Completed"
                        self.event(when, "Tool failed" if failed else "Tool returned",
                                   "error" if failed else "return")
                else:
                    self.event(when, "User message", "start")
            elif t == "assistant":
                d["model"] = msg.get("model") or d["model"]
                u = msg.get("usage")
                if u:
                    d["context"] = sum(u.get(k) or 0 for k in ("input_tokens", "output_tokens",
                                          "cache_creation_input_tokens", "cache_read_input_tokens"))
                for x in blocks:
                    if x.get("type") == "tool_use":
                        self.event(when, tool_name(x), "tool")
                        self.tool(when, x, x.get("id"))
                if msg.get("stop_reason") == "end_turn":
                    self.event(when, "Turn completed", "done", "Idle")
                elif any(x.get("type") == "text" for x in blocks):
                    self.event(when, "Assistant message", "note")
            elif obj.get("subtype") in ("turn_duration", "stop_hook_summary"):
                if d["status"] != "Idle":
                    self.event(when, "Turn completed", "done", "Idle")
        elif t == "cost-state" and obj.get("modelUsage"):
            uses = obj["modelUsage"].values()
            cached = sum(u.get("cacheReadInputTokens", 0) for u in uses)
            inp = cached + sum(u.get("inputTokens", 0) + u.get("cacheCreationInputTokens", 0) for u in uses)
            out = sum(u.get("outputTokens", 0) for u in uses)
            d.update(tokens=inp + out, input=inp, cached=cached, output=out)

    def parse(self, line):
        try:
            self.ingest(json.loads(line))
        except (ValueError, TypeError, AttributeError, KeyError, RecursionError):
            pass  # tolerate torn/malformed records and changes in agent schemas

    def read(self, path):
        def opener(name, flags):
            return os.open(name, flags | os.O_NONBLOCK | os.O_NOFOLLOW)
        with open(path, "rb", opener=opener) as f:
            st = os.fstat(f.fileno())
            if not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid():
                raise OSError("Not a local session")
            if self.ino != st.st_ino or self.pos > st.st_size:
                self.__init__()
                self.ino = st.st_ino
            if st.st_size - self.pos > MAX_TAIL:
                if not self.pos:
                    self.parse(f.readline(MAX_TAIL))
                f.seek(st.st_size - MAX_TAIL)
                f.readline()
            else:
                f.seek(self.pos)
            while line := f.readline(MAX_TAIL):
                if not line.endswith(b"\n"):
                    f.seek(-len(line), 1)
                    break
                self.parse(line)
            self.pos = f.tell()
        return dict(self.data, events=list(reversed(self.events)), actions=list(reversed(self.actions)))


def provider(name, argv):
    exe = Path(argv[0]).name if argv else name
    if exe in ("node", "nodejs", "bun", "deno") or exe.startswith("python"):
        script = argv[1] if len(argv) > 1 else ""
        if "@anthropic-ai/claude-code/" in script:
            return "Claude"
        if "@google/gemini-cli/" in script:
            return "Gemini"
        if "@openai/codex/" in script:
            return "Codex"
        return PROVIDERS.get(Path(script).stem)
    return PROVIDERS.get(exe) or PROVIDERS.get(name)


def sessions(proc, agent, cwd, argv):
    if agent not in ("Claude", "Codex"):
        return set()
    paths = set()
    root = Path("/proc") / str(proc.pid) / "fd"
    try:
        for fd in root.iterdir():
            try:
                path = Path(os.readlink(fd))
            except OSError:
                continue
            if path.suffix != ".jsonl":
                continue
            if agent == "Codex" and path.name.startswith("rollout-"):
                paths.add(path)
            if agent == "Claude" and "projects" in path.parts:
                paths.add(path)
    except OSError:
        pass
    if agent == "Claude":
        # Claude may close its transcript between writes. Use only a live PID's session ID.
        ids = set()
        try:
            marker = CLAUDE / "sessions" / f"{proc.pid}.json"
            if marker.stat().st_mtime >= proc.start - 2:
                meta = json.loads(marker.read_bytes()[:65536])
                ids.add(meta.get("sessionId"))
                cwd = meta.get("cwd") or cwd
        except (OSError, ValueError, AttributeError, TypeError):
            pass
        for i, arg in enumerate(argv[:-1]):
            if arg in ("--session-id", "--resume", "-r"):
                ids.add(argv[i+1])
        for sid in ids:
            if isinstance(sid, str) and re.fullmatch(r"[\w-]{1,128}", sid):
                folder = CLAUDE / "projects"
                path = folder / re.sub(r'[^a-zA-Z0-9]', '-', cwd) / (sid + ".jsonl")
                if path.is_file():
                    paths.add(path)
                else:
                    paths.update(folder.glob("*/" + sid + ".jsonl"))
    return paths


@dataclass
class Process:
    pid: int
    parent: int
    name: str
    start: float
    cpu: float
    rss: int
    agent: str | None = None
    argv: tuple = ()


def processes():
    """One stat read per user process, no shell calls or system-wide argument dump."""
    rows = {}
    uid = os.getuid()
    with os.scandir("/proc") as entries:
        for entry in entries:
            if not entry.name.isdigit() or int(entry.name) == os.getpid():
                continue
            try:
                if entry.stat().st_uid != uid:
                    continue
                with open(entry.path+"/stat", "rb") as fp:
                    raw = fp.read()
                # comm is parenthesized and can itself contain spaces and parentheses.
                left, _, rest = raw.rpartition(b") ")
                name = left.partition(b"(")[2].decode(errors="replace")
                f = rest.split()  # field 3 (state) onwards
                if not f or f[0] == b"Z" or name == "agenttop":
                    continue
                p = Process(int(entry.name), int(f[1]), name, BOOT + int(f[19])/TICKS,
                            (int(f[11])+int(f[12]))/TICKS, int(f[21])*PAGE)
                if name in PROVIDERS or name.startswith(("node", "bun", "python", "MainThread", "deno")):
                    with open(entry.path+"/cmdline", "rb") as fp:
                        p.argv = tuple(os.fsdecode(a) for a in fp.read(8192).split(b"\0")[:16])
                    p.agent = provider(name, p.argv)
                rows[p.pid] = p
            except (OSError, ValueError, IndexError):
                continue  # vanished or changed during sampling
    return rows


def groups(rows):
    children = defaultdict(list)
    agents = {}
    for pid, p in rows.items():
        children[p.parent].append(pid)
        if p.agent:
            agents[pid] = p.agent
    wrappers = {rows[pid].parent for pid, agent in agents.items()
                if agents.get(rows[pid].parent) == agent
                and rows[rows[pid].parent].name in ("node", "bun", "MainThread")}
    for pid in sorted(agents.keys() - wrappers):
        family, stack = [], [(pid, 0)]
        while stack:
            child, depth = stack.pop()
            family.append((child, depth))
            stack.extend((c, depth+1) for c in children[child] if c not in agents)
        parent = rows[pid].parent
        if parent in wrappers:
            family.append((parent, 0))
            wrappers.remove(parent)
        yield pid, family


class Sampler:
    def __init__(self):
        self.logs, self.prev = {}, {}
        self.last_time = None

    def sample(self):
        rows = processes()
        now = time.monotonic()
        elapsed = now - self.last_time if self.last_time else 0
        current, logs, hosts, items = {}, {}, [], []
        for pid, family in groups(rows):
            p = rows[pid]
            parent, agent, argv = p.parent, p.agent, p.argv
            try:
                cwd = os.readlink(f"/proc/{pid}/cwd")
            except OSError:
                continue
            try:
                stdin = os.readlink(f"/proc/{pid}/fd/0")
                tty = stdin.removeprefix("/dev/") if stdin.startswith("/dev/pts/") else ""
            except OSError:
                tty = ""
            members, live = [], []
            for child, depth in family:
                proc = rows[child]
                shell = shell_sample(proc, direct_codex=agent=="Codex" and depth==1)
                if shell:
                    live.append(shell)
                key = child, proc.start
                current[key] = proc.cpu
                cpu = max(0, (proc.cpu - self.prev.get(key, proc.cpu)) * 100 / elapsed) if elapsed else 0
                members.append(dict(pid=child, depth=depth, name=proc.name, cpu=round(cpu, 1), rss=proc.rss))
            t3 = parent in rows and rows[parent].name == "t3"
            server = "app-server" in argv[1:3]
            daemon = argv[1:3] == ("app-server", "daemon")
            origin = "Daemon" if daemon else "T3 Code" if t3 else tty or ("App server" if server else "CLI")
            host = dict(pid=pid, agent=agent, cwd=cwd, start=int(p.start), origin=origin, server=server,
                        cpu=round(sum(m["cpu"] for m in members), 1),
                        rss=sum(m["rss"] for m in members), members=members, live=live, count=0)
            hosts.append(host)
            for path in sorted(sessions(p, agent, cwd, argv)):
                if path in logs:
                    continue
                log = self.logs.get(path, Log())
                try:
                    d = log.read(path)
                except OSError:
                    continue
                logs[path] = log
                d["cwd"] = d["cwd"] or cwd
                if d["origin"] == "codex-tui":
                    d["origin"] = "Codex CLI"
                d["origin"] = d["origin"] or origin
                d["sid"] = d["sid"] or path.stem
                if d["status"] == "Working" and time.time()-d["last"] > 300:
                    d["status"] = "Quiet"
                items.append(dict(d, agent=agent, pid=pid))
                host["count"] += 1
        # Connected terminal clients have no transcript of their own. Preserve their
        # resources in Hosts, without inventing a second session for the same project.
        for h in hosts:
            if h["count"] or h["server"]:
                continue
            if h["agent"] == "Codex" and h["origin"].startswith("pts/") and any(s["cwd"] == h["cwd"] and s["origin"] == "Codex CLI" for s in items):
                continue
            items.append(dict(Log().data, agent=h["agent"], pid=h["pid"], cwd=h["cwd"],
                              origin=h["origin"], events=[], actions=[], status="Running"))
        self.logs, self.prev, self.last_time = logs, current, now
        by_pid = {h["pid"]:h for h in hosts}
        for d in items:
            host = by_pid[d["pid"]]
            d["live"] = [a for a in host["live"] if
                         (a["thread"] == d["sid"] if a["thread"] and d["agent"]=="Codex" else host["count"]<=1)]
            if d["live"]:
                commands = {a["command"] for a in d["live"]}
                d["actions"] = [a for a in d["actions"] if not (
                    a["outcome"]=="Requested" and a["command"] in commands)]
                d.update(status="Working", last=max(d["last"], max(a["at"] for a in d["live"])))
            d["id"] = d["sid"] or str(d["pid"])
            d["project"] = "~" if d["cwd"] == str(HOME) else Path(d["cwd"]).name or "/"
            if "/.t3/scratch/" in d["cwd"]:
                d["project"] = "Scratch · " + d["project"].rsplit("-", 1)[-1]
        for h in hosts:
            for shell in h["live"]:
                shell.pop("thread", None)
        items.sort(key=lambda d: (d["status"] != "Working", -d["last"], d["id"]))
        hosts.sort(key=lambda h: -h["rss"])
        return dict(at=int(time.time()), home=str(HOME), hosts=hosts, sessions=items,
                    cpu=round(sum(h["cpu"] for h in hosts), 1) if elapsed else None,
                    rss=sum(h["rss"] for h in hosts), cores=os.cpu_count())


if __name__ == "__main__":
    sampler = Sampler()
    try:
        while True:
            tick = time.monotonic()
            print(json.dumps(sampler.sample()), flush=True)
            if "--once" in sys.argv:
                break
            time.sleep(max(0.05, 1 - (time.monotonic() - tick)))
    except (BrokenPipeError, KeyboardInterrupt):
        pass
