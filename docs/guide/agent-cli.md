# A CLI with Lattice's tools

A coding agent — `claude`, `codex`, `agy`, Cursor, Zed and the others below — keeps its own interface, skills and commands, and that is usually why you run it. What it does not have is your project as Lattice sees it: the open document and its caret, the build's diagnostics, the compiled PDF's page, the bibliography Lattice verifies. **Use your agents with Lattice**, a section at the foot of **Settings › Agent › MCP**, lends it those through [MCP](https://modelcontextprotocol.io), the protocol these agents already speak for tools.

The host is **off** until you connect an agent (or turn it on yourself). Once on, Lattice listens on a socket in its own support folder — mode `0600`, in a folder only you can read, and only while Lattice runs with the host on. Turning it off closes the socket at once and disconnects every agent.
On Windows the host listens on a named pipe instead, which only your own account can open and which refuses connections from other computers.

## Connect an agent

Open **Settings › Agent › MCP**. The section lists the agents it finds on this computer, each with a **Connect** button, and **Connect all** at the top. Pressing Connect is your consent: it registers Lattice with that agent for every folder and turns the host on. **Remove** takes it back out, and nothing else in the agent's configuration changes.

You can get there from where you already are:

- the plug button in the title bar (it shows once an agent is connected) has **Connect another agent…**;
- the command palette (`⌘K`) has **Connect an agent to Lattice…**;
- start an agent such as `claude` or `codex` in Lattice's terminal without it connected, and a line over the terminal offers to connect it: **Connect** does it and **Not now** closes the line (the native app also has **Don't show again**, which stops the offer for that agent). The line appears once per agent each time Lattice starts. Restart the agent after connecting, so it reads its servers again.

Searching Settings for `mcp`, `connect` or an agent's name (`claude`, `codex`) opens the same list.

In Lattice's terminal one command does the same for every agent found:

```
lattice-mcp-bridge setup
```

`lattice-mcp-bridge setup claude codex` connects just those, `lattice-mcp-bridge remove` disconnects, and `lattice-mcp-bridge status` shows where each stands. Outside Lattice's terminal, give the command's full path in quotes, because it contains a space: `"$HOME/Library/Application Support/app.leo1oel.lattice/bin/lattice-mcp-bridge" setup`. The section shows that path under **Another agent**.

How each agent is connected:

| Agent | How Lattice connects it |
| --- | --- |
| Claude Code, Codex, Gemini CLI, Antigravity (`agy`), GitHub Copilot CLI, Factory Droid, Amp, Qwen Code, Devin | the agent's own `mcp add` command, at user scope |
| Claude Desktop, Cursor, Zed, Goose, Cline, Kiro, opencode | an edit of its configuration file: Lattice adds or removes only the `lattice` entry, keeps comments and everything else as it was, and leaves a `.lattice-backup` copy beside the file first |

An app that is already open (Claude Desktop, Cursor, Cline, Kiro, Devin) reads its servers when it starts, so the section tells you to restart it.

Every registration names one fixed program, the bridge link in Lattice's support folder (`…/app.leo1oel.lattice/bin/lattice-mcp-bridge`), which Lattice points at the bridge inside its own app each time it starts. So moving or updating Lattice does not break a registration. The bridge only carries messages: it finds the running Lattice through a session file the host keeps in that folder (mode `0600`), so when Lattice quits and starts again, it connects to the new session by itself.
On Windows and Linux the fixed program is a copy, not a link: a link on Windows needs developer mode, and a Linux AppImage is mounted somewhere new on every start and disappears when it quits. Windows keeps it at `%LOCALAPPDATA%\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe`, Linux at `~/.local/share/app.leo1oel.researchwriter/bin/lattice-mcp-bridge`. An agent keeps the bridge running while it is open, and Windows will not overwrite a running program, so an update renames the old file out of the way, puts the new one in its place and deletes the renamed file at the next start.
The agent list differs by system: Claude Desktop exists on macOS and Windows only. On Windows commands are found through the user's and the system's `PATH` in the registry, plus `%APPDATA%\npm`, `%USERPROFILE%\.local\bin`, scoop's `shims` and `.bun\bin`, trying `.exe` and `.cmd`. Connect registers only agents on Windows itself; an agent inside WSL runs the same bridge by its `/mnt/c/…` path, which **Another agent** shows beside the Windows one.

When Lattice is not running, the bridge answers an agent's start-up at once and lists the tools; a call returns "Lattice isn't running", and the next call after you open Lattice works. An agent that Lattice's own Agent panel starts gets no tools from the bridge, because the panel has them already.

An agent that is not in the list takes the bridge path as its MCP server command, with no arguments, wherever it registers servers. A program with a shell and no MCP can run `lattice-mcp-bridge tools` to list the tools and `lattice-mcp-bridge call <tool> '{"path": "main.tex"}'` to run one; the answer is printed, and the exit status is 1 when Lattice refused the call.

To check it: start `claude` in Lattice's terminal (`⌃\``) and ask it to read a file, or run `/mcp` to see `lattice` connected. The tools appear as `mcp__lattice__read_file` and so on.

## Several projects

Every window, and every project tab in a window, can be reached. `list_open` lists the windows, their project tabs, which window and tab is in front, each project's folder and the documents open in it, of every kind. Every other tool takes an optional `project` (a folder, or the project's name); without it, a call goes to the window you used last and the project in front there. A project that is not open is refused, and the answer names the ones that are.

A project in a background tab is a name and a folder: its files, annotations and citations can be read and written, but there is no caret or selection to read, because nothing of it is on screen. `read_selection` and `read_document` say so rather than guess.

## What it can do

Reading:

- `list_open` — the windows, project tabs and open documents, and which are in front.
- `read_file` — a text file of a project.
- `read_document` — the document in front, its path, its text and the caret.
- `read_selection` — what you have selected: text in the editor or the PDF, the cells selected in a sheet with their values, the entry selected in a bibliography's form, and the lines it spans.
- `list_annotations` — the annotations of a project, with their notes, status and replies, filtered by status or file.
- `compile_status` — how the last build ended, with each problem's file, line, severity and message.
- `pdf_position` — the page of the compiled PDF on screen and how many pages it has.
- `search_literature`, `cite`, `upgrade_bibliography` — the same literature lookup and bibliography changes the Agent's panel has: a citation is resolved and verified by Lattice, and `upgrade_bibliography` replaces preprints with their published records.

Writing:

- `write_file` — a text file in a project, from scratch or over what is there.
- `create_document`, `edit_document` — a native table (`.lattice-sheet`) or board (`.excalidraw`) in the project: `create_document` makes and opens it, `edit_document` reads or changes it with the Agent's panel's own board and table actions. The project must be on screen, as for `reveal`.
- `reveal` — opens a file of a project on screen at a line, so you see what the CLI is talking about. A project in a background tab is refused: it has no window showing it.

Talking with you in the annotations:

- `comment` — leaves a numbered note on a passage, named by its text or its line. You see a pin on the passage and a card signed with the name the program connected under, and you answer in the card.
- `reply` — replies on an annotation's thread.
- `ask` — puts a question to you on a note, which then shows as needing your answer. You answer it in the card with **Send to** and the program's name: your answer goes to that program, the note then shows as answered, and the card says once the program has received it through `wait_for_activity`.
- `propose` — offers a replacement for a note's passage. Nothing is written until you accept it; accepting is one undo step and adds a round to History. A program that you asked to change a file changes it directly with its own tools instead, so `propose` is for when it wants your opinion first.
- **Send to** a program, from a note — in the native Mac app, beside **Save and revise now** in the note's composer and on an open note's card (in the Annotations panel and on the passage), hands that note to the connected program instead of the in-app Agent. The note is marked as addressed to it and shows that the request is waiting, then that the program received it (its first `wait_for_activity` that returns it), or that it is not connected now; **Send to the Agent instead** takes it back. The in-app Agent's **Revise from annotations** skips a note you sent to a program. Lattice cannot call a program, so it takes the request when it checks `wait_for_activity`; a program that subscribed to the `lattice://requests` resource (below) is told at once.
- **The `lattice://requests` resource** — the notes you sent to this program that it has not been handed yet, for a program that cannot sit inside `wait_for_activity`. Lattice declares the resources capability with `subscribe`; `resources/list` lists it, and `resources/read` returns the waiting requests (project, annotation id, number, path, quote, note, intent, author and when it was sent) for the program that asks, naming itself in `initialize`. After `resources/subscribe`, **Send to** the program makes Lattice send that connection `notifications/resources/updated` for the resource, which the bridge passes on to the client as it arrives, so the program calls `wait_for_activity`, which hands it each request to act on. Reading the resource shows what waits but hands nothing over: only `wait_for_activity` marks a request received, so a program that acts on what it read would act on it again when it gets the request there. The bridge lists the resource and reads it as empty while Lattice is not running. While the program is subscribed, the bridge watches for Lattice to start, restart or update and connects to it within a second, without waiting for the program's next call: it introduces the program and subscribes it again, so the program shows as connected in the title bar and is still told of the notes you send it. A program you disconnected from the title bar stays out until Lattice restarts. The tools and the protocol version are unchanged. The notification goes to a program connected to the native Mac app; a Windows or Linux Lattice sends none.
- `wait_for_activity` — holds the call until you have done something on the notes the program follows (its own, the ones it replied on, asked about or proposed on, and the ones you sent to it): your replies, your answer to its question, your accepting or rejecting its proposal, and a `request`, a note you sent to it (annotation id, number, path, quote, note, intent and author), which it then replies on, proposes on or edits the file for. Each answer carries a `since` mark that the program passes back to get only what came later, so a reconnecting program neither repeats nor misses anything; with nothing new it comes back empty after the timeout (60 seconds by default, 120 at most). A program that has stopped calling it gets your answers the next time it does, and until then the note's card says your answer has not reached it.

These change only your annotation list, never a project file. They stay on your Mac, also in a project linked to Overleaf: nothing is posted there, and you reply to and answer them in the **Local notes** tab of the Overleaf panel. `ask` and `propose` need the project to be on screen, because the revision round that records them belongs to its window; `comment` and `reply` also work for a project in a background tab. A proposal on a `.bib` file is refused, and your answer to a program's question goes to that program, not to Lattice's own Agent.

Changing Lattice's own window:

- `interface_map` — every place of the window that can be hidden, with its id, name and whether it is hidden or protected, the regions' light and dark colors, and the latest changes with who made them.
- `interface_change` — hides places, shows them again and recolors regions, as one change that applies at once to every window. A protected place (Settings, the command palette, **Reset Interface**) or an id outside the map refuses the whole call. The answer says what changed and carries a picture of the window when it can be captured, so the program can check its work.
- `interface_undo`, `interface_reset` — take back the latest change, or show everything and remove every color.

The same four tools are the Agent's own, so you can also ask the panel in plain words ("hide the Git and history buttons", "去掉工作区"). Each change is listed in **Settings › Appearance › Changes** under the name of the Agent or of the program that made it, with a **Take back**. These tools exist in the native Mac app only, as do the annotation notes below them: the classic app on Windows and Linux offers the other 14 tools (see [The three systems](#the-three-systems)).

Nothing else is reachable. A path outside the project is refused, and so is a `..` that would leave it. The bibliography's `.bib` file is not writable: entries go in through `cite` and `upgrade_bibliography`, which parse and verify them. There is no tool for a figure, a slide or Overleaf, and no way to open a project that is not already open. Writes need no approval, and none leaves the project or touches a `.bib` file. No tool writes under `.research`; the note tools change only the annotation list, which Lattice itself keeps there.

Several programs can be connected at once, up to 16. Each is listed by the name it gave Lattice in a plug button in the title bar, with a **Disconnect** for each; a program you disconnect stays disconnected until it is started again. The log names the program that made each call.

## The three systems

macOS runs the native app; Windows and Linux run the classic app. Both host the same protocol and the same tools through the same program, `lattice-mcp-bridge`, but they differ in these ways:

| | macOS (native app) | Windows (classic app) | Linux (classic app) |
| --- | --- | --- | --- |
| The host listens on | a Unix socket in the support folder | a named pipe only your account can open | a Unix socket in the data folder, mode `0600` |
| The bridge sits at | `~/Library/Application Support/app.leo1oel.lattice/bin/lattice-mcp-bridge` (a link into the app) | `%LOCALAPPDATA%\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe` (a copy) | `~/.local/share/app.leo1oel.researchwriter/bin/lattice-mcp-bridge` (a copy) |
| The host switch is | a setting | the file `mcp/host.json` in the data folder | the file `mcp/host.json` in the data folder |
| Tools | all 19, and the window and panel tools of the native app | 14: the 19 without `comment`, `reply`, `ask`, `propose` and `wait_for_activity` | 14, the same |
| The terminal offer to connect a just-started agent | yes | no | yes |

The classic app keeps its host switch in a file, not in its Settings storage, because `lattice-mcp-bridge setup` has to turn the host on from outside Lattice and a web page's storage is out of its reach. The file holds `{"enabled": true}` or `false`; it is **off** until an agent is connected or you turn it on, a running Lattice notices a change within a second, and the choice stays across restarts and updates. Both the Connect button and `lattice-mcp-bridge setup` write it.

In the classic app every window is a web page, so on each call Lattice asks every window for what it shows: its document and caret, the selection, the build, the PDF page and the documents open. A window that has not answered within two seconds is named by its project tabs alone, as a background tab is, and `read_document` and `read_selection` say so. The window used last is the one a call without a `project` goes to. `write_file`, the three literature tools and `list_annotations` run in Lattice's Rust core, the code the native app runs; `reveal`, `create_document` and `edit_document` are handed to the page showing the project and use the Agent panel's own board and table actions. A workspace shown in a browser tab (`--browser-host`) is asked like any other window, through the page the host relays to; a headless run with no tab open has no window to ask, so it lists no project.

The terminal's `PATH` starts with the bridge's folder in the classic app too, so `lattice-mcp-bridge setup` works in it without a path. The offer over the terminal exists on Linux only: Windows reports the shell's child process, which for most agents is `node` or a launcher, and Lattice makes no offer rather than a wrong one.

When Lattice is closed, `lattice-mcp-bridge tools` and an agent's start-up still list the tools from `offline.json`, a copy of the catalog Lattice writes into its data folder each time it starts.

## What is logged

Every call goes into Lattice's log (**Settings › Logs**, or **Open log** in the section of **Settings › Agent › MCP**) as a line with the tool's name and the path it touched, and whether it was refused. The log holds no file contents.

## Where Lattice's own tools differ from the Agent's

The Agent's panel gets its tools from Synara, and Synara declares them in its own source, which Lattice ships as a pinned build. This host declares its tools in Lattice, so the two catalogs are written twice: the bibliography tools run the same code (Lattice resolves and verifies every citation either way), but a tool added to one list is not automatically in the other. A native CLI gets the writing surface above; the panel keeps the slide, figure and Overleaf tools it had; the board and table tools are the panel's own code behind `create_document` and `edit_document`.
