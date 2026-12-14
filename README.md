<div align="center">

<a href="https://lattice-writer.github.io/lattice/">
  <img src="./src-tauri/icons/app-icon.svg" alt="Lattice" width="80" />
</a>

<h1>Lattice</h1>

A local-first native LaTeX and Typst workspace for macOS, with your papers, your co-authors and an AI agent in the same window

[Download](https://github.com/lattice-writer/lattice/releases/latest)&emsp;[Try it in your browser](https://lattice-writer.github.io/lattice/demo/)&emsp;[User guide](https://lattice-writer.github.io/lattice/guide/)&emsp;[Website](https://lattice-writer.github.io/lattice/)&emsp;[Watch the film](https://lattice-writer.github.io/lattice/#film)&emsp;[Release notes](https://github.com/lattice-writer/lattice/releases)&emsp;[Developer docs](docs/README.md)&emsp;[Issues](https://github.com/lattice-writer/lattice/issues)&emsp;[中文](README.zh-CN.md)&emsp;[Türkçe](README.tr.md)

[![Release](https://img.shields.io/github/v/release/lattice-writer/lattice?style=flat-square&label=release&color=556324)](https://github.com/lattice-writer/lattice/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/lattice-writer/lattice/ci.yml?branch=main&style=flat-square&label=checks)](https://github.com/lattice-writer/lattice/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0%20%2F%20GPL--3.0-556324?style=flat-square)](#license)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp" />
    <img src="docs/images/hero-light.webp" alt="Lattice with a LaTeX paper open: the Project tree and Papers library on the left, main.tex in the middle, and the compiled PDF on the right" width="900" />
  </picture>
</p>

## Why Lattice

A paper is more than a `.tex` file: it is the PDF you check, the papers you cite, the comments your co-authors leave, the code and figures behind your results, and an agent that edits with you.
Lattice keeps all of them in one native Mac app built on GPUI and Zed's editor.
Your project stays an ordinary folder on disk, so it works offline, opens in any other editor and fits under Git; Overleaf is a sync target, not the place your paper lives.

## Write

Source and PDF sit side by side (or the PDF opens in a window of its own, for a second screen), with completion and diagnostics as you type, SyncTeX jumps both ways, and one-click builds with your own TeX Live.
For LuaLaTeX projects, **LuaLaTeX live preview** paints the paragraph you are typing over the PDF within moments via `rtex`, without waiting for a full TeX compile.
Switch a `.tex` tab from **Source** to **Visual** to read and edit it with its headings, emphasis, equations, lists and figures drawn in place, in the same editor.
Lattice also writes and compiles [Typst](docs/guide/typst.md) (`.typ`) documents with compile-as-you-type preview, diagnostics and Typst Universe packages, using a one-time ~22 MB Typst support download and no TeX installation.

An outline rail follows your sections, `\cite` keys show their reference on hover, and six highlighters with meanings mark what still needs work.
Start a project from a NeurIPS, ICML, ICLR, ACL, CVPR (including rebuttal), AAAI, IEEE, ACM, Tsinghua or USTC thesis, or Blank Typst template—or add a paper inside an existing code repository with **New manuscript from template…** so your analysis scripts, data and manuscripts share one workspace and Agent context.
**Export for arXiv** writes one ZIP that builds on its own.
Open the built-in **Terminal** panel (`⌃\``) to run your login shell in the project folder, search scrollback, or run code files with `⌘R`.
Dock any panel anywhere, switch between Writing, Reading and Bibliography layouts, or save your own workspaces.
Web links you follow open in your default browser, or in a **Browser panel** docked beside the editor and PDF, which keeps its own sign-ins (Settings › Editor & builds › Open links in).

## Revise

<img src="docs/images/review.webp" alt="Annotations panel in round 2 with three proposals to review; the agent's rewrite of the abstract's opening line is open inline in main.tex with Accept, Reject and Try again" width="900" />

Select text to **Proofread** or **Polish** it in place, with a reason for each edit.
Annotate the source or the PDF, then revise from your annotations in rounds: the agent proposes an edit for each one and you accept or reject it in place.
Annotations and Overleaf comments also line up in a column beside the PDF, each level with its mark on the page, where you read, reply to and resolve them.
**Export review PDF** writes the annotations you tick into a copy of the compiled PDF as standard PDF comments, so collaborators can read them in Preview, Acrobat or Zotero.

### Bring your own agent

The Agent panel runs [Claude Code](https://github.com/anthropics/claude-code) or [Codex](https://github.com/openai/codex), or another agent CLI on your Mac such as Cursor, Antigravity (`agy`), OpenCode or Droid, signed in as you.
Or connect your own OpenAI- or Anthropic-compatible API in Settings › Agent › Model endpoint: an address, a key (kept in your Keychain) and model names, which the agent runs through Pi with no command-line tool to install.
Lattice comes with no model and no AI subscription of its own.
The agent reads your project and papers, fixes build errors and edits files; every change shows as a diff you can review or undo.
It can also use the MCP servers you add to that CLI, such as Zotero or Heptabase: see [Zotero, Heptabase and the Agent panel](docs/zotero-and-notes.md).
Going the other way, one click in Settings › Agent › MCP connects any external agent on your Mac, Windows or Linux computer—such as Claude Code, Codex or Cursor—to Lattice's own tools over MCP (Windows and Linux offer 14 of the tools): see [A CLI with Lattice's tools](docs/guide/agent-cli.md).

## Research

<img src="docs/images/papers.webp" alt="Papers library on the left, Attention Is All You Need open as a readable paper in the middle, and the compiled draft PDF on the right" width="900" />

Add papers by arXiv ID, DOI, title, link, BibTeX or local PDF, or straight from your Zotero library, and read each as a blog, the paper or the PDF beside your draft.
Cite in one step, with the reference on hover.
The library sorts, filters and groups by what you cite.
**Check references** checks all or selected entries in your bibliography against their published records (Semantic Scholar first, then other sources for what it cannot answer), groups findings by action (To fix, To review, Incomplete, Not checked, Kept, Verified), applies fixes one by one or with **Apply all**, and keeps the report between runs.

## Collaborate with Overleaf

<img src="docs/images/collab.webp" alt="main.tex with Overleaf comment highlights and a co-author's live cursor, beside the Overleaf panel's Comments tab" width="900" />

Two-way Overleaf sync with live presence, chat, comments and tracked changes.
Your co-authors stay on Overleaf and their edits arrive as they type; nobody else needs Lattice.
Comments read as conversations with one colour per person, and margin review sets comments and suggestions beside their lines.

## Every format

<img src="docs/images/formats.webp" alt="notes.md open as a formatted Markdown document beside the compiled PDF; the Project tree lists the same project's .excalidraw whiteboard, HTML page, spreadsheet and slides" width="900" />

Markdown notes edited in blocks, Excalidraw whiteboards (`.excalidraw`), interactive HTML pages and spreadsheets with formulas live in the same project as the paper.
Slides are React decks powered by [Open Slide](https://github.com/open-slide/open-slide): edit them, comment on them, let the agent revise them, and present from Lattice.
**Import files…** brings in anything else from your Mac.

## History

<img src="docs/images/history.webp" alt="History panel with an agent edit to main.tex expanded to its diff and Restore this file, alongside earlier edits and the compiled PDF on the right" width="900" />

One timeline for saved versions, every edit from you or the agent, and Overleaf's history.
Open any entry to see its diff and restore a file, or **Compare…** any two versions and export the PDF with the changes marked (via `latexdiff` from your TeX Live).
**Track changes** turns on review mode: your edits since then are marked in the source as you type, the PDF can show them marked too, and you accept or reject each change, or all at once, without an Overleaf plan.
The Git panel shows changes and pull requests when the project is a repository.

## Install

Lattice's native Mac app runs on macOS 14 or later, Apple silicon or Intel, and builds LaTeX with your own [MacTeX](https://tug.org/mactex/) or TeX Live (Typst needs no TeX).
No TeX yet? Lattice offers to install BasicTeX for you: it is the first step of the Get started checklist, and a build that finds no TeX offers it too.

1. Download the `.dmg` from the [latest release](https://github.com/lattice-writer/lattice/releases/latest) and drag Lattice into Applications: `Lattice-native_<version>_aarch64.dmg` for Apple silicon, or `Lattice-native_<version>_x64.dmg` for Intel Macs (Apple menu → About This Mac shows **Chip** on Apple silicon and **Processor** on Intel).
   Or install it with Homebrew: `brew install --cask lattice`.
   The app updates itself, so Homebrew leaves upgrades to it.
2. Open a folder, start from a template, or connect an Overleaf project.
   **Guided tutorial** in the project menu opens a sample paper beside Get started, a six-step checklist from building the PDF to letting the Agent revise a paragraph.

Official Mac builds are signed, notarized by Apple, and update themselves.

**Linux (experimental, classic app).** Linux builds run the classic Tauri app.
Releases that pass their Linux checks carry an x86_64 `.AppImage` (`Lattice_*.AppImage`) for Ubuntu 22.04 or later, Fedora 45 and similar distributions.
Make it executable (`chmod +x Lattice_*.AppImage`) and run it; it builds with the TeX Live from your distribution's packages.
On Linux, Lattice checks for new releases and links to GitHub Releases, but does not update itself; download each new release yourself.
The built-in Agent keeps its hands off `.bib` files in a sandbox that needs `bubblewrap` and FUSE (`fuse3`) from your distribution, on a system that lets bubblewrap start a sandbox (unprivileged user namespaces), and Linux 6.12 or later; where one is missing the Agent runs without the sandbox (its panel says which, and what to install or change to restore it; on Ubuntu 24.04 that includes the AppArmor setting `kernel.apparmor_restrict_unprivileged_userns`), and Lattice puts back any change it makes to a `.bib` file at the end of a turn, for you to keep or discard.
On an older kernel a setting runs it in the sandbox anyway, with reduced isolation (Settings › Agent › Environment).

**Windows (experimental, classic app).** Windows builds run the classic Tauri app.
Releases that pass their Windows checks carry an unsigned x64 `windows-x64-experimental-setup.exe`, with a SHA-256 checksum and setup instructions.
SmartScreen may warn about the unknown publisher.
The built-in Agent runs without a sandbox there: it works with Claude Code or Codex installed, or with a model endpoint from Settings, and Lattice puts back any change it makes to a `.bib` file at the end of a turn and asks you before keeping it. Automatic updates are unavailable. Lattice can install TeX Live for you from its setup dialog, or you can install it yourself.
See the [Windows guide](docs/windows.md) for requirements and limitations.

## Contributing

To build from source, see [CONTRIBUTING.md](CONTRIBUTING.md), [gpui/README.md](gpui/README.md) for the native Mac app, and the [developer docs](docs/README.md).
Bug reports and pull requests are welcome; please open an [issue](https://github.com/lattice-writer/lattice/issues) before a large refactor.

## Acknowledgements

Lattice stands on many open-source projects.
The major ones:

- [Zed](https://github.com/zed-industries/zed), whose editor, search, Vim mode and terminal crates power the native Mac app.
- [GPUI](https://www.gpui.rs/) (with [gpui-fast](https://github.com/longbridge/gpui-fast) and GPUI Kit), the GPU-accelerated UI framework behind the native Mac app.
- [PDFium](https://pdfium.googlesource.com/pdfium/), the PDF rendering engine in the native Mac app.
- [Typst](https://github.com/typst/typst), the typesetting system for `.typ` documents.
- [Univer](https://github.com/dream-num/univer), the spreadsheet engine.
- [Open Knowledge](https://github.com/inkeep/open-knowledge) (`inkeep/open-knowledge`) by Inkeep, the original basis of Lattice's earlier visual Markdown editor.
  Lattice has since replaced it with its own engine, but the editor began there, and we are grateful.
- [Trellis](https://github.com/DanFessler/trellis) by Dan Fessler, the dockable panel layout of Lattice's workspace.
  Uses Trellis by DanFessler - github.com/DanFessler/trellis.
- [Synara](https://github.com/Emanuele-web04/synara) by T3 Tools Inc. and Emanuele Di Pietro, the agent runtime behind Lattice's AI assistant.
- [Open Slide](https://github.com/open-slide/open-slide), which powers presentations.
- [Excalidraw](https://github.com/excalidraw/excalidraw), the whiteboard.
- [Tiptap](https://github.com/ueberdosis/tiptap) and [CodeMirror](https://codemirror.net/), the visual Markdown editor and the classic app's source editor.
- [PDF.js](https://github.com/mozilla/pdf.js), the PDF viewer in the classic app.
- [Tauri](https://github.com/tauri-apps/tauri), the desktop shell for the classic Windows and Linux builds.

## License

The repository outside `gpui/` (including the shared `lattice-core` backend and the classic Tauri app) is licensed under the [Apache License 2.0](LICENSE) (see also [NOTICE](NOTICE)), with the MIT-licensed [Synara](https://github.com/Emanuele-web04/synara) agent runtime by T3 Tools Inc. and Emanuele Di Pietro.
Releases up to and including 0.1.341 were GPL-3.0-or-later and remain available under those terms.
See [third-party notices](THIRD_PARTY_NOTICES.md) for component licenses and [Synara integration notes](docs/synara-runtime.md) for the runtime details.

The native Mac app in [`gpui/`](gpui/) is licensed under **GPL-3.0-or-later** ([`gpui/LICENSE`](gpui/LICENSE)), because it links Zed's GPL-3.0-or-later crates; `gpui/compat/` and `gpui/patches/` remain Apache-2.0, as [`gpui/README.md`](gpui/README.md#license) details.
Everything outside `gpui/` stays Apache-2.0.

The workspace's dockable panel layout, Trellis (`@danfessler/trellis` and `@danfessler/trellis-react` in the classic app, and the Rust/GPUI port in [`gpui/crates/trellis/`](gpui/crates/trellis/README.md)), is under the **Trellis Public License v1.0 (Non-Commercial)**, which has a separate commercial tier for for-profit or commercial use: see [`public/licenses/trellis-LICENSE.md`](public/licenses/trellis-LICENSE.md), [`public/licenses/trellis-LICENSE-NONCOMMERCIAL.md`](public/licenses/trellis-LICENSE-NONCOMMERCIAL.md), [`public/licenses/trellis-LICENSE-COMMERCIAL.md`](public/licenses/trellis-LICENSE-COMMERCIAL.md), and the corresponding files in `gpui/crates/trellis/`.
See [`gpui/README.md`](gpui/README.md#trellis-and-the-gpui-app) for the full licensing facts of the combined native app.
Uses Trellis by DanFessler - github.com/DanFessler/trellis.
