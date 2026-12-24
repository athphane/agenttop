# Agenttop

Agenttop is a desktop monitor for local AI coding agents on Linux, Windows and macOS. See which Codex and Claude Code sessions are busy, inspect their commands and file changes, and track CPU and memory use across projects.

[Build and install](#build-and-test) · [Session monitor](#using-the-window) · [Activity and files](#activity-and-files)

![Archive showing six sessions around a divided ring, with branches of icons for the subagents and processes of every agent](docs/screenshots/orbit.png)

*All screenshots show the desktop app running with sample data (`agenttop --snap out.png --scene demo` in a debug build).*

## Archive and the inspector

**Archive** opens first. Agents stand around the dial. Use the arrows to move through all sessions, including those beyond the current group of eight or twelve. The ring shows up to 48 actions clockwise from twelve, newest first. Click an action to open the corresponding command or file.

Every agent has its own part of the ring, lit while it works, and a cluster of branches that grows from it. Solid discs are subagents, rings are processes, and an icon shows what each one does. Subprocesses branch from the process that started them. Working subagents and processes that use at least 1% of a core light up, and light moves outward along the lines to them. Subagents and busy processes always come first; each agent shows a few idle helpers and counts the rest in one disc. CPU and memory of an agent and everything it started stand under its name. When something new starts, a line runs out to it and its disc opens at the end; when it ends, both fold back. Other nodes keep their places. Hover any disc for its name, the processes above it, its status, CPU and memory. Repeats of one tool share a disc, and helpers are named after the tool they run rather than `node` or `cmd`. Click a disc to open its agent's full tree, or a linked subagent to select it.

Turn the wheel or pinch to zoom at the pointer, up to 400%. Drag an empty part to move around. From 170%, every small disc shows its name. Double-click an empty part, press **0** or click the percentage to see everything again. **+** and **-** also zoom. When you are zoomed in and select another agent, the view moves to it.

An agent that stops working keeps a bright ring, marked **Finished** or **Failed**, until you open it. The badge beside the agent count opens the next one, failures first.

**Details** toggles the inspector and **Esc** closes it when a text field is not focused.

- The two numbers beside each project show CPU as a percentage of one core and RAM in MiB (M) or GiB (G). An asterisk means several sessions share the same process group. The pale arc shows context usage and turns red above 85%. Hover over the agent for details.
- **Tree** opens the selected agent’s subagents and process hierarchy. Click the selected agent again to toggle it. Use + or − to fold a process branch and hover for its PID. Follow linked Codex children and their parent from Archive. Shared processes show group usage.
- **Tasks** shows the selected session's plan and subagents in Archive and Monitor. Click the center label to open it. The inner amber arc on an agent shows completed steps.

![Tasks and subagents in the open inspector](docs/screenshots/tasks.png)

- Plans come from Claude Code and Codex tool calls. A plan outside the initial 4 MiB transcript tail may be missing. Claude subagents come from local metadata, including workflows. Unfinished agents with recent transcript activity appear as Working for five minutes. Codex children appear when their rollouts and the parent are both detected. A missing plan or child record does not establish that no work occurred.
- **Commands** shows sampled running commands first, then recent logged calls, with time, working directory and outcome. Expand **Details** to select and copy the displayed command. The command display is read-only.
- **Files** lists reads, edits, writes, moves and deletes where the tool reported a file. A completed tool result confirms that the tool reported success. **Inferred** marks possible shell targets such as redirections, tee, sed -i and file copies. Open Details for the associated command. Relative paths use the displayed working directory. Shell substitutions, scripts, changing directories within a command and tools that write indirectly can defeat this inference.
- **Stats** shows tokens, events and process group resources. **Monitor** returns to the table and charts. Each inspector has its own filter for commands or file paths.

## Using the window

Launch **Agenttop** from your application menu or run `agenttop`. Close the window to stop its sampler. It runs as your user, with no daemon, browser, account or network listener.

Switch to **Monitor** to see CPU and memory trends alongside the session list. Select a row to inspect its branch, context usage and process group.

![Monitor shows CPU and memory over the last minute, six sessions and the selected session’s token usage](docs/screenshots/monitor.png)

- **Sessions** lists open Codex and Claude Code logs and process-only agents. Select a session to see its model, project, reported branch, context, tokens and recent events. Click a column to sort. **Working** filters active turns.
- **Activity** combines the last 60 observed events per open session, newest first. Filter by tool name, project or provider. Closing a session removes it from the monitor.
- **Processes** groups each agent with its children. Select a group to see individual PIDs, CPU and resident memory. The inspector links sessions and their process group.
- **Ctrl+F** filters the table. **Esc** clears a focused filter. **Up** and **Down** move the selection. **Space** freezes the display while the sampler continues. Resuming jumps to the newest sample.
- The charts cover all detected agent groups, independent of table filters. Hover to read samples. Switch between the last minute and five minutes. History starts when the window opens.

## Activity and files

Open **Activity** to follow events across projects. Select an event and open **Files** to check which paths that session touched and whether the tool reported success.

![Activity shows a timeline across three projects next to a list of completed file operations](docs/screenshots/activity.png)

## What the numbers mean

A background thread checks transcripts every second. It samples the current user's process table every two seconds on Windows after the first two readings, and every second on other platforms. CPU is the change in user and system CPU time. One fully busy logical CPU is 100%. New processes need two samples for a CPU delta. Very short processes may be missed. RSS sums resident pages across processes, so shared library pages can count more than once. A server with multiple sessions contributes its group to totals once. Per-session CPU and memory cannot be separated inside a shared process.

**Working** means a recent turn or tool event with no subsequent completion. **Quiet** means five minutes have passed without another event. **Idle** means a turn completed or stopped. **Running** is a live process without a matched transcript. **Unknown** means the log lacks a recognized state. A dash indicates an unavailable value.

Codex sessions are identified by open rollout files. Claude Code can also be matched by a live PID marker under the Claude configuration directory or an explicit session ID. The sampler reads the first record and up to 4 MiB of recent records initially, then follows new lines. An older model, branch, token count or event may be missing. Context is based on the most recently reported request. Codex totals are cumulative reported usage, including cached input. Claude totals use the latest saved cost-state counters, which can lag an active turn. These are usage figures, not billing estimates.

Gemini CLI, OpenCode, Aider, Cursor Agent and Copilot have process-level detection by executable name. Agent wrappers and alternate configurations can prevent detection. Unrelated desktop apps, IDEs, remote machines and closed logs are outside the scope.

The sampler reads command and file events from Codex and Claude Code. It checks live child shells and directly launched Codex commands in the process table. For Codex it checks the thread ID tag to match running commands to sessions, including on a shared server. Unattributed shared commands appear under Processes. A quick command can finish between samples and only appear in history once the log updates. No file watcher is installed. A tool without a matching result stays Requested or Returned.

Task titles and subagent descriptions are redacted on a best-effort basis and limited to 160 characters. Command arguments, project paths, process names and identifiers are visible locally. Common credentials are masked and typical heredoc bodies are omitted. Commands are clipped at 4,096 characters. Redaction is best effort. Review before screen sharing, exporting a snapshot, copying text or taking screenshots. The app does not display transcript messages, tool output, file contents from edit payloads, or reasoning. It does not persist a separate activity log.

## Platforms

Agenttop is one Rust binary. The window uses [Rune](https://github.com/anomalyco/rune), a GPU-rendered Rust UI. Process data comes from [sysinfo](https://crates.io/crates/sysinfo).

- **Linux** has full support. Codex and Claude Code transcripts are found through the files each agent process holds open in `/proc/<pid>/fd`. Claude sessions also show their terminal (`pts/N`).
- **macOS** finds open transcripts with `libproc`. This path is compiled in CI but has not been tested on a real Mac.
- **Windows** cannot list another process's open files without elevated rights. Claude Code is matched through its PID markers in `~/.claude/sessions`. Codex is matched to the newest rollout in `~/.codex/sessions` whose working directory matches and which changed after the process started. Two Codex sessions in the same directory can be swapped. The Codex desktop app server gets rollouts from the last two hours that no CLI claimed.

## Build and test

Requires a stable Rust toolchain (install from [rustup.rs](https://rustup.rs)). On Linux, the window also needs `libxkbcommon` and `libwayland-client` at runtime. For example, on Debian or Ubuntu run `apt install libxkbcommon0 libwayland-client0 libxkbcommon-x11-0`. On Arch, run `pacman -S libxkbcommon wayland`. Windows builds need the MSVC build tools.

```sh
cargo test
cargo run --release
cargo install --path .
```

`cargo install` puts `agenttop` in `~/.cargo/bin`. To add a Linux menu entry, copy `packaging/agenttop.desktop` to `~/.local/share/applications/` and `packaging/agenttop.svg` to `~/.local/share/icons/hicolor/scalable/apps/`.

Run `agenttop --once` to print one JSON snapshot, including commands and paths. CPU totals need a second sample. Debug builds can render without a window: `agenttop --snap out.png --scene demo|alerts|tree|tasks|monitor|activity|processes|files --size 1320x850`. Screenshots of live data may contain private project names.
