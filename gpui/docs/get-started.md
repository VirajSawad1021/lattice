# Get started

One of the features [the GPUI app](../README.md) has so far.

Walks a first paper with Get started, as the Tauri app does: opening the guided tutorial shows the checklist beside Project (the palette's Show Get started panel brings it back), its six steps in the order a first paper needs them, each with its one sentence of why and the keys it names drawn as keys, the current one open with its actions (Install LaTeX or Recheck, Show me, Skip, New project, Open folder, From Overleaf, and how to connect Claude Code or Codex).
Opened from a window that already shows a project, the tutorial comes up in a window of its own, never as a project tab beside the writer's work; a window already showing the sample comes forward with the checklist, and a window without a project takes it in place.
A step is done where it really happens: LaTeX when the TeX check finds it, the build when the sample builds under a title of the writer's own, the jump at a SyncTeX jump either way, the Agent step when an Agent turn starts, the last step when another project opens; the progress is the writer's, kept as `get-started.json` in the app's state folder. While the checklist is on screen, a build that finds no TeX is its first step's to report, from a fresh check, not the setup dialog's. Show me brings the step's place forward and rings it (following it as panels move, with its hint), until a press anywhere, Escape or eight seconds; another project's layout leaves the checklist out.
The cite step is done when a citation goes in at the caret, as the Tauri app's `insertCitation` marks it: picked in Insert citation (⌘⇧K, Ctrl+Shift+K) or written by Papers' Insert cite.

## In the e2e scenario

Get started (`scenario/e2e/get_started.rs`): the palette's Show Get started panel bringing the checklist up beside the documents, the fixture having marked its last step, Skip passing a step over, Show me bringing main.tex forward with the ring drawn over it, Escape and a press each taking the ring down, a SyncTeX jump marking its step, the tutorial, opened from the fixture's window, coming up in a window of its own with the checklist shown while the fixture's window keeps its one project, and the fixture, opened again, leaving the checklist out. With `LATTICE_E2E_SHOTS=DIR` and the `offscreen-shots` feature it saves the window with the checklist up and with the Show me ring drawn.
