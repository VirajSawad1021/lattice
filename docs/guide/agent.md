# The Agent

The Agent panel runs a coding agent that reads your project and papers, fixes build errors and edits files. Every change it makes shows as a diff you can review or undo, and lands in [History](history.md). Lattice includes no model or AI subscription of its own: you bring one.

![How the built-in Agent panel and external MCP CLIs share Lattice](images/diagram-agent-mcp.svg)

> [!TIP]
> You can also ask the Agent how Lattice features work — it receives a pointer to this User Guide (`https://lattice-writer.github.io/lattice/guide/`) in its host context, so it can look up `.overleafignore`, `bibcite`, plugins or shortcuts for you.

## Connect an agent

Open the **Agent** panel (`⌘⌥3`). Then use one of:

- **Claude Code** or **Codex** on your Mac, signed in as you. Install the CLI, sign in once in Terminal (for example `claude auth login`), and pick it in the model menu under the message box.
- **Another agent CLI** you have installed, such as Cursor, Antigravity (`agy`), OpenCode or Droid. A signed-out Antigravity shows **Sign in** in the model menu, which starts only when you click it.
- **Your own API**: **Settings › Agent › Model endpoint** takes an **OpenAI-compatible** or **Anthropic-compatible** address (**More protocols** has others), a key (kept in your Keychain) and the **Models to offer**; **Test connection** checks it. The Agent runs it through Pi, a one-time download of about 150 MB that you install under **Settings › Agent › Providers**; no command-line tool is needed. Proofread, Polish and revision requests use the endpoint only once you choose one of its models as the proofreading model under **Providers**.

The rest of **Settings › Agent**:

- **Providers** sets the default provider and the models Lattice uses for its own small tasks (proofreading, commit messages, compile repair), and each task's **reasoning effort** and **speed**. Leave either at **Model default** to use the model's own setting, or give compile repair High effort while commit messages run Low with **Fast**. Only what the chosen model supports is offered, and a task whose model has no such choice (no Fast speed, say) runs at the model's own setting, which its row says. An Antigravity model can do these tasks too; it only reads the text it is given, and while `agy` is signed out its tasks answer that it isn't signed in instead of opening a sign-in.
- **Display** sets the Agent's font size, from 11 to 20 px, apart from the editors' sizes.
- **MCP** adds tools such as Zotero to the Agent; **Skills** manages the skills it can use; **Usage & limits** shows what you have used.
- **Archived threads**: see [below](#threads-and-background-project-tabs).
- **Environment** shows the variables the Agent receives, read from your login shell and macOS's proxy settings, with **Restart agent** to pick up a change.

Providers, MCP, Skills, Usage & limits and Archived threads need a project open.

## Work with it

![The Agent panel: New thread, with Polish, Revise, Proofread and Check references, and the message box](images/en-agent.webp)

- Type what you want in the message box and press Return. Mention a file to point it there.
- To attach files to a message, choose **+ › Files and folders**, or drop them from the Finder on the Agent panel. Any kind of file works, such as a Word document or a spreadsheet; the Agent gets the file, and it isn't added to your project.
- **Polish**, **Revise**, **Proofread** and **Check references** start common tasks. To work on one passage, select it in the editor first.
- In the editor, select text to **Proofread** (`⌘⌥P`), **Polish** or **Rewrite with an instruction** in place (**Rewrite selection…** in the command palette), with a reason for each edit.
- **Annotate** a passage (select it, choose **Annotate**, write what should change), then **Save and revise now**: the Agent proposes an edit for each annotation and you accept or reject it in place. In a paper split into section files, the Agent also reads the main document's preamble and, near a file's start or end, the text that comes just before or after it in the paper, but it changes only the annotated passage. **Revise from annotations** in the command palette does every open annotation in rounds.
- A failed build's **Ask the agent** sends that problem straight here.
- The permission menu in the panel's header decides when the Agent asks first: **Never ask**, **Ask for risky actions**, or **Ask before outside edits and network**.
- Long lines in the Agent's diffs wrap. The wrap button in a diff's toolbar, or `⌥Z`, turns wrapping off and on again, and Lattice remembers the choice.
- In the native app, a web link the Agent opens can go to your default browser or to a Browser panel docked beside the editor and the PDF, which keeps its own site sign-ins. **Settings › Agent › Display › Open links in** chooses, and a link's own **Open link in** menu overrides it for that link.

## Folders outside the project

The Agent reads a file outside the project that you name in the conversation or attach to a message, or that your sources reference by path. In the native Lattice, to let it read a whole folder elsewhere, such as your Zotero storage or a sibling project, add it under **Settings › Agent › Display › Outside this project** with **Add Folder…**; **Remove** takes it off the list. When the Agent needs a folder that isn't listed, it asks first: **Allow Once**, **Always Allow** (kept for this project until you remove it in Settings) or **Don't Allow**. The list is kept per project on this Mac, so a cloned project brings none with it, and the home folder or anything above it, its hidden folders, the keychains and Lattice's own files can't be added. This guides the Agent; it isn't a sandbox.

## Threads and background project tabs

Threads are kept per project; the clock next to the thread name lists earlier ones. To rename a thread, click the pencil on its row there, type a new name and save; the thread you click isn't opened. **Settings › Agent › Archived threads** lists archived threads, such as ones archived after a while unused, and can restore one to the history or delete it for good.

In the native Mac app, each project tab keeps its Agent running in the background when you switch to another project tab. A status light on the tab shows when a background Agent is working or waiting on you, and clicking its notification brings that project tab forward.

Threads you had in the classic version show up as well. Each time the Agent starts, it adds the classic version's threads it doesn't have yet and says how many in a short notice. When you continue one, the Agent's first reply gets a condensed recap of it: the last few messages in more detail, older ones shortened, and the oldest left out of a long thread. It doesn't get the classic version's tool calls, checkpoints or session.

## A window of its own

**Open in separate window** in the Agent panel's header (or **Open the Agent in a separate window** in the command palette) moves the Agent into its own window, with the thread, your draft and a running reply intact. **Return the Agent to the workspace** in the command palette, or closing the window, puts it back. The window keeps its place and size for each project, and opens again with the project.
