# Windows (classic app)

Windows runs the classic Tauri app, not the native Mac app; this page covers the host, the installer and how it is built and checked.


Windows support currently covers project file operations, PDF reads, process
supervision, a ConPTY terminal and discovery of installed TeX distributions.
It requires Windows 10 version 1809 or later (Windows 11 recommended).

This is an experimental target. Releases whose Windows installer checks pass
also provide a per-user x64 NSIS installer, clearly marked experimental.
Download the `windows-x64-experimental-setup.exe` and its matching `.sha256`
from [GitHub Releases](https://github.com/lattice-writer/lattice/releases). Release
downloads need no GitHub account and have no Actions artifact expiry.
The installer is **unsigned**: SmartScreen may show an unknown-publisher warning.
Check the source and checksum before deciding whether to run it; do not disable
Windows security protections. See the matching `.README.txt` asset for setup.

There is no Windows auto-update: download each new version manually.
Authenticode signing and Windows updater support are separate future work.
The existing macOS/Linux release jobs are unchanged.
The embedded Agent runs, without a sandbox: Windows has none that can refuse
writes to `.bib` files by name, so Lattice keeps them by review instead (see
[The Agent](#the-agent)). One-click setup installs TeX Live for the current user
(no administrator prompt, cancellable) and the managed paper tools, and installs
a missing package with `tlmgr` or MiKTeX's package manager. The optional rtex
live preview is still macOS-only.

## Opening `.tex` files

The per-user NSIS installer registers `.tex` files with Lattice under the current user (`HKCU\Software\Classes\.tex` set to `Lattice.tex`, plus `OpenWithProgids\Lattice.tex`).
Double-clicking a `.tex` file in Explorer opens its project folder in Lattice with that file in front, or brings the already-running Lattice window to the front and reveals the file there.
When you uninstall Lattice, the installer removes `OpenWithProgids\Lattice.tex` and restores your previous `.tex` default handler.
If you previously chose another default `.tex` editor in Windows' **Open with** dialog, Windows preserves your choice and lists Lattice in **Open with**; you can switch the default at any time under **Settings › Apps › Default apps** (search for `.tex`) or **Right-click › Open with › Choose another app › Always**.
See [Panels and workspaces](guide/workspaces.md#opening-a-tex-file-directly) for how Lattice chooses which folder to open for a `.tex` file.

## MCP host

Windows hosts Lattice's tools for outside agents (Claude Code, Codex and others) on a named pipe that only the current account can open.
Settings › Agent › MCP lists the agents found on this computer and connects them; `lattice-mcp-bridge setup` does the same from a terminal.
The host switch is the file `mcp\host.json` in the app's data folder (`%APPDATA%\app.leo1oel.researchwriter`, not the Local AppData folder that holds `bin`), off until an agent is connected, and it keeps its value across updates.
The bridge is copied to `%LOCALAPPDATA%\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe` at each start, because a link needs developer mode, and the terminal's `PATH` begins with that folder.
This app offers 14 of the tools, without the annotation-discussion ones, and no offer to connect an agent over the terminal.
See [A CLI with Lattice's tools](guide/agent-cli.md#the-three-systems) for the differences between the three systems.

## TeX distributions

TeX Live and MiKTeX both work. MiKTeX's `latexmk` and `texcount` are Perl
scripts, and MiKTeX does not ship Perl: install one such as
[Strawberry Perl](https://strawberryperl.com/) or builds fail. MiKTeX also asks
before installing each missing package, and that dialog holds the build until
Lattice stops it after five minutes. In MiKTeX Console, set
**Settings → Always install missing packages on-the-fly**.

## Running from source

`pnpm tauri dev` needs the pinned Synara checkout described in
`CONTRIBUTING.md`. The first run stages Synara, which can take longer than the
180 seconds Tauri waits for the dev server, so stage it once on its own first:

```powershell
pnpm prepare:runtime:dev
pnpm tauri dev
```

## Installer builds and checks

See [the installer implementation](#installer-implementation) below for
triggers, isolated install/uninstall checks, public release assets and limits.
PR/manual builds provide a checked Actions ZIP (GitHub login required, 14-day
retention); only a successful upstream release can publish permanent assets.

To build locally after installing the prerequisites below:

```powershell
pnpm install --frozen-lockfile
pnpm tauri build --bundles nsis --config src-tauri/tauri.windows.conf.json
```

The build stages a SHA-256-verified standalone Node with its redistribution
license, the pinned Synara Agent server and the frozen Open Slide runtime.
Synara needs its pinned source (`scripts/synara-runtime.json`) in
`SYNARA_SOURCE_DIR` with its dependencies installed by Bun 1.4.4, as
`CONTRIBUTING.md` describes; the installer workflow checks it out and installs
it the way `linux-appimage.yml` does. Pandoc and uv are not bundled.
Interface fonts are open-licensed. No private fonts, signing secrets or product-license keys
are loaded by the Windows workflow.

## Host checks

Install the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/),
the repository's pinned Rust toolchain, Node and pnpm. From the repository root:

```powershell
pnpm install --frozen-lockfile
New-Item -ItemType Directory -Force src-tauri/synara-runtime | Out-Null
Set-Content src-tauri/synara-runtime/placeholder.txt 'Compilation checks only'
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

The stub is sufficient for compilation and tests; it does not supply the bundled
Agent or presentation runtime (with only the stub, the Agent panel says the
build has no Agent service). Link tests need Developer Mode or permission to
create Windows symbolic links. The Windows CI job runs these host checks without
packaging or publishing a binary. Its native tests exercise Unicode paths,
reparse-point refusal, atomic writes, file identities, process Job Objects and
ConPTY execution, resizing and window ownership.

## Installer implementation

Status: implementation of the proposal approved in
[#755](https://github.com/leo1oel/lattice/pull/755#issuecomment-6750626845),
following the experimental Windows host merged in #702.

### Downloads

Successful upstream releases receive four public, non-expiring assets:

- `Lattice_<version>_windows-x64-experimental-setup.exe`: unsigned x64 NSIS installer;
- matching `.sha256`, `.build-info.json` and `.README.txt` assets with the
  checksum, source commit, Actions run and installation/SmartScreen notes.

The names and asset labels explicitly say experimental. Users do not need a
GitHub account to download them. The application retains the upstream name,
identifier and release version. No Windows-specific version is introduced.

The installer is per-user and needs no administrator privileges. Microsoft Edge
WebView2 is required; NSIS offers the official bootstrapper if it is missing.
Windows 10 1809 or later is required; Windows 11 is recommended. LaTeX compiles
with a TeX distribution: Lattice's setup dialog installs TeX Live for the current
user (no administrator prompt), or install TeX Live or MiKTeX yourself. The
embedded Agent runs without a sandbox, rtex is unavailable, and updates are manual.

This build is unsigned. SmartScreen may warn about the unknown publisher.
Verify the asset's origin and SHA-256 before deciding whether to run it;
do not disable SmartScreen or antivirus. Authenticode, signed updater artifacts,
Windows update metadata and enabling the updater remain separate future work.

### Independent workflow

`.github/workflows/windows-installer.yml` follows a successful upstream `Release`
workflow using `workflow_run`, checking out that run's exact `head_sha` and
verifying its tag still resolves to the same commit and version. A Windows
failure cannot prevent or retract the already published Mac release.

`workflow_dispatch` and packaging-related `pull_request` runs execute the same
checks without publishing. No `pull_request_target` code execution is used.
All successful builds also keep an Actions ZIP for 14 days; that convenience
download requires a GitHub login and expires. It is not the public release channel.

Builds have read-only repository permissions and no repository secrets. They use
the pinned Rust toolchain, Node/pnpm setup conventions, frozen pnpm lockfiles,
MSVC/Windows SDK on the hosted runner and a separate Windows release cache.
Open-licensed interface fonts are used. There are no private fonts or baked-in
product-license keys.

Only the final `attach` job gets `contents: write`, after all installation and
native checks passed. It downloads the exact artifact ID from that run and
executes publication code from the trusted workflow revision, never code in an
artifact or contributor revision. It checks metadata, executable signature
bytes and checksum again, rejects foreign/failed/manual/non-tag contexts, and
resolves the published release's tag to the tested commit before uploading.
Reruns replace only the four exact versioned Windows names. Mac/Linux assets,
release text and `latest.json` are not edited.

### The Agent

`pnpm prepare:runtime` (Tauri's build hook) stages the same Synara runtime on
Windows as elsewhere (`scripts/prepare-synara-sidecar.mjs`): the pinned server
and client, a standalone `node.exe` with `licenses/Node-LICENSE.txt` from the
SHA-256-verified archive table, and the production dependencies, including
`node-pty` with its ConPTY files. The Open Slide runtime is staged beside it.
Node stays under `synara-runtime/bin`, where the native presentation supervisor
and the Agent supervisor both look. No Pandoc, uv, Word export, ARM64 package or
portable/MSI package is added.

The Agent SDK installs a `claude.exe` of over 200 MB that nothing runs: the
Claude adapter starts the user's own `claude` (or the path chosen in Settings ›
Providers), and the SDK's own copy is only a fallback it resolves for account
metadata. The build replaces it with a small program that runs the `claude` on
`PATH` (`replaceUnusedClaudeBinary`, compiled with the `rustc` the build
already needs, under 512 KiB), so the installer does not grow by it. The
installed-app check fails if any such file is larger than that.

Windows has no sandbox that refuses writes by file name, so the service always
runs as plain `node` with `guard: "review"` (`synara/bibliography_guard.rs`).
Each turn's `.bib` files are recorded when it starts, and what the Agent wrote
to them directly is put back when the turn ends and shown for you to keep or
discard, each reference with its check (`bib_turn_guard.rs`;
`docs/synara-runtime.md`, Without the sandbox). Anything the Agent runs can
still reach whatever you can reach, as `claude` or `codex` in a terminal can; a
turn that is still running can be built from, and the build then reads the
changed `.bib`. The Codex adapter adds no sandbox of its own on Windows. The
Git panel, proofreading, polishing, Fix all and revision rounds run on this
service. Pandoc and uv are absent, so Word export and the managed Python
paper tools stay unavailable.

The Agent needs a provider: Claude Code or Codex installed on `PATH`, or a
model endpoint set in Settings › Agent (Pi, installed on first use from npm).
A saved API key reaches Pi through a helper command quoted for both Git Bash and
`cmd.exe`; the installed-app check saves one that its fake endpoint requires.
Pi looks for Git Bash only under Program Files, then takes the first `bash.exe` on `PATH`,
which with WSL enabled is the WSL launcher, so a saved API key needs Git for Windows
installed for all users on such a PC.

### Gates before a download is published

On a disposable Windows runner, the workflow:

1. Builds exactly one NSIS installer and installs it silently into an isolated
   per-user directory. It refuses an existing Lattice installation/process.
2. Checks the installed application version, Node pin/version/license, the
   Synara revision and server files, the size of every `claude.exe` the Agent
   SDK left (at most 512 KiB), the presentation inventory and loose-font rules.
3. Runs Open Slide's existing module-graph check with the **installed Node**.
4. Starts the **installed executable** from its installation directory and
   drives its real WebView2/IPC through Playwright CDP. On elevated hosted
   runners, WebView2 150+ ignores environment overrides, so a temporary HKLM
   additional-arguments value enables a loopback port for `research-writer.exe`
   only. The test refuses an existing value and removes its own value in
   `finally`; the script refuses to run outside a disposable Windows runner.
   No wildcard policy, application debug hook or installer setting is added.
5. Opens and reads the tutorial, starts the Agent (ready, no sandbox, reviewing
   `.bib` files), opens the Git panel and waits for its Changes list to show an
   edited file, runs one Agent turn against a fake local model endpoint (it
   requires the saved API key) whose reply edits `main.tex` and writes a `.bib`
   file directly, checks that Lattice puts the `.bib` file back and shows it in
   the review sheet, enters and leaves native fullscreen with F11, round-trips Unicode file replacement,
   executes a real ConPTY shell command and resize, starts Open Slide
   through the installed native host's resource paths, verifies the `.tex` registry association, opens two `.tex` files through `Start-Process` confirming the editor displays them in the single running Lattice process, and verifies uninstall restores the previous `.tex` association.
6. Uninstalls and checks that the executable and registration are gone.
7. Only then creates the checksum/metadata/instructions and uploads the checked
   installer. Failures retain diagnostic logs/screenshots, not an installer.

The runner does not install TeX or assert that a LaTeX build succeeds. That
integration check can be added separately once its CI cost is agreed. The
workflow also does not establish consumer SmartScreen reputation.

Before calling Windows support stable, manually test a clean Windows 11 account:
download without signing in, verify SHA-256, inspect publisher/SmartScreen
behavior, install without elevation, test WebView2 bootstrap if absent, open a
project, compile it with separately installed TeX Live, exercise window controls,
terminal and presentations, then uninstall and confirm project files remain.
A hosted-runner check is not a substitute for this clean-machine review.
