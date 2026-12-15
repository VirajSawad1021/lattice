# Release process

How a Lattice release is actually cut today. Everything below is derived from
`scripts/bump-version.mjs`, `.github/workflows/release.yml`,
`.github/workflows/linux-appimage.yml`, `.github/workflows/macos-intel.yml`,
`.github/workflows/release-cache.yml`,
and `src-tauri/tauri.conf.json`; if you change one of those, change this
document with it.

Releases target **Apple silicon macOS** with the native app only
(`minimumSystemVersion: 14.0`); from 0.30 no classic Tauri app ships for a Mac.
An **Intel-based Mac** build of the native app (`x86_64-apple-darwin`,
[below](#macos-intelyml)), and an **experimental x86_64 Linux AppImage**
([below](#linux-appimageyml)) are added to the release afterwards, each only
when its own checks pass; neither ever delays or blocks the Apple silicon
release.

An independent **experimental Windows x64 NSIS installer** can also be attached
after its own install, native-app and uninstall checks pass. See
[Windows installer](windows.md#installer-implementation) and
`.github/workflows/windows-installer.yml`. It uses open-licensed fonts, is
unsigned, keeps the Agent disabled and provides manual updates only. Its
namespaced installer, checksum, build information and SmartScreen instructions
are public release assets. It never delays the Mac release or edits its assets,
notes or updater metadata. Authenticode and Windows updater work remain separate.

## Cut a release

Every merge into main runs `ci.yml` and `gpui.yml`, which refresh the Rust
caches the tag's jobs read, so nothing needs warming before you push the tag.

Then run the full gate on main: lint, typecheck, unit tests, the full release build and the whole e2e. Run `pnpm ci:local --full` in a checkout of main on the Mac mini, which runs the e2e; the rest can run on any Mac or on GitHub.
Also dispatch **Agent CLI setup (Windows, Linux)** (`agent-cli-e2e.yml`) on main and wait for both its jobs: it runs `lattice-mcp-bridge setup`, `status` and `remove` against the real Claude Code and Codex on a Windows and an Ubuntu machine, which no other job does.
Fix any failure on main before you push the tag; a pull request runs only the fast jobs (lint, typecheck, unit tests, Rust clippy on three platforms), so this gate is the only run of the benchmarks, `cargo test` and the e2e before a release.

```bash
node scripts/bump-version.mjs patch     # or: minor | major | 0.3.0
```

The script only edits files — it does not commit or tag. It bumps the version in
lockstep across `package.json`, `src-tauri/tauri.conf.json`,
`src-tauri/Cargo.toml`, `src-tauri/lattice-core/Cargo.toml`, the
`research-writer` and `lattice-core` entries in `src-tauri/Cargo.lock`, and the
`lattice-core` entry in `gpui/Cargo.lock` (the native Mac app builds on
`lattice-core` with `--locked`), and writes the What's new notes (below), then
prints the exact next commands:

```bash
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/lattice-core/Cargo.toml src-tauri/Cargo.lock gpui/Cargo.lock src/release-notes/X.Y.Z.json
git commit -m "Release vX.Y.Z"
git tag vX.Y.Z
git push origin main
git push origin refs/tags/vX.Y.Z
```

Pushing the **tag** is what triggers the release. The workflow listens on
`push: tags: [v*]`.

## Where the changelog lives

**GitHub Releases is the changelog. There is deliberately no `CHANGELOG.md`.**

<https://github.com/lattice-writer/lattice/releases>

The reasoning, so nobody re-opens this without new information:

- The notes are **generated, not curated** — step 2 below builds them from the
  commit range between the new tag and the nearest released ancestor. That makes
  them complete by construction. A hand-maintained file would be complete only
  as long as somebody remembered, and there is no CI step that could enforce it.
- The cadence makes a hand-written file untenable. There are **192 tags**, mostly
  same-week patch releases. A `CHANGELOG.md` seeded from "the recent tags" would
  either duplicate the generated notes or, worse, imply the ~170 earlier releases
  went undocumented — which is false; every one of them has notes.
- Retro-fitting Keep a Changelog honestly is not possible here. The history has
  no conventional-commit discipline, so categorising 192 releases into
  Added/Changed/Fixed would mean guessing at commit subjects nobody re-verified.
  That is the exact failure mode this documentation pass exists to remove.
- One source of truth beats two. If both existed, the generated one would be
  right and the written one would drift.

The consequence for contributors is real and is stated in
[`../CONTRIBUTING.md`](../CONTRIBUTING.md): **a commit subject is a changelog
entry.** It is what a user reads in the release notes.

The consequence for maintainers is that anything a generated line cannot convey
— a minor version's highlights, a breaking change, a migration, the updater-key
rotation warning below — goes in `.github/release-notes/vX.Y.Z.md`, committed
with the version bump. The workflow puts that file above the generated list, so
the lead is reviewed with the bump instead of being edited into a published
Release. It is per-release, not a running changelog.

The same lead feeds the app's What's new sheet. Write it before running
`bump-version.mjs`, which then writes `src/release-notes/X.Y.Z.json` from its
highlights and fixes (`scripts/release-notes.mjs`) with the Chinese left
empty; a line `<!-- welcome -->` in the lead also writes `"welcome": true`, which makes the native app's home page welcome people updating to this release (leave it out of patch releases); fill in every `zh` before the release commit
(`src/release-notes/release-notes.test.ts` fails on an empty one).
`bump-version.mjs` exits before editing anything when the lead is missing, and
`release.yml` fails a tag without one. `--no-notes` bumps without a lead on
purpose; such a release keeps showing the last What's new that had one, and its
tag still needs the lead file before `release.yml` will publish it.

The release notes say what changed; the [user guide](guide/README.md) says how
to use it. The guide publishes from main, so update it in the pull request
that makes a user-visible change, and before the release commit check that
every change in the release has reached it: a new feature or workflow,
a renamed menu, button or setting, a changed shortcut or default. Change the
English page and its Chinese page under `docs/guide/zh-CN/` together, and
retake a screenshot when the window it shows has changed. Screenshots are the
native app's window at its default 1440 × 900 in light mode, with the Guided
tutorial open, taken under the in-app lock with a scratch `HOME`
(`LATTICE_APPEARANCE=light`), captured with `screencapture -x -o -l <window id>`
and saved as WebP (`cwebp -q 82`) under `images/` as `en-NAME.webp` and
`zh-NAME.webp`; switch Settings › Appearance › Interface language for the
Chinese set. `scripts/user-guide.test.ts` fails when a page has no translation
or a link or image is missing, and `user-guide.yml` (below) publishes the
guide as soon as the change reaches main.

## What `release.yml` does

Three jobs, with `contents: write` so they can create the Release and upload
assets. From 0.30 macOS ships only the native app: the classic Tauri app is
no longer built for any Mac, and keeps building and shipping on Windows and
Linux (`windows-installer.yml`, `linux-appimage.yml`).

**draft** (`ubuntu-latest`) writes the release notes and creates the draft.
**gpui** builds the native app (the GPUI app as Lattice) through
`.github/workflows/gpui-package.yml` with `flavor: main`, beside it.
**publish** runs only when both succeeded and adds the native app to the draft
before publishing it.

1. **Checkout** (draft) with `fetch-depth: 0` — the release notes need the full
   tag history.
2. **Generate release notes and create the draft.** Finds the nearest released
   ancestor tag with `git describe`-style ancestry over the published releases,
   lists every non-merge commit in that range as `- <subject> (<short hash>)`,
   and skips the `Release v…` commit itself. Falls back to "Maintenance
   release." when the range is empty. Puts `.github/release-notes/<tag>.md`
   above that list, and fails when the tag has no such file. Appends the Apple
   silicon install blurb (the native DMG) and a `**Full Changelog**` compare
   link, then runs `gh release create --verify-tag --draft` with them.
3. **Build the native app** (gpui). `gpui-package.yml` fetches the pinned Synara
   source and the licensed interface fonts, imports the Developer ID
   certificate, builds, signs and notarizes the DMG, signs the updater archive
   with `TAURI_SIGNING_PRIVATE_KEY` and writes `latest-native.json`. See
   [`gpui/docs/`](../gpui/README.md).
4. **Upload the native app** (publish). `scripts/check-native-feed.mjs` checks
   the `gpui` job's artifact: the files are all there, the archive's signature
   verifies against `plugins.updater.pubkey`, and `latest-native.json` names
   this tag's archive (under `darwin-aarch64` and `darwin-aarch64-app`) with
   that signature. Then `Lattice-native_<version>_aarch64.dmg`, `.app.tar.gz`
   and `.app.tar.gz.sig` go up with `--clobber`, and `latest-native.json`
   last. A missing or failing native file fails the job, so the release stays
   a draft rather than shipping without the native app. The Typst helper,
   `Lattice-typst_<version>_aarch64.tar.gz` and its `.sig`, goes up after
   `check-native-feed.mjs --typst` verifies it.
5. **Generate `latest.json` from the native feed.**
   `scripts/hand-macs-native.mjs --generate` builds the classic app's feed from
   `latest-native.json` and the draft's notes: `darwin-aarch64` and
   `darwin-aarch64-app` name this tag's signed native archive, and the
   generator refuses a native manifest for another version, one that lacks a
   key, an entry that is not this version's
   `Lattice-native_<version>_aarch64.app.tar.gz` or one without a signature.
   Every darwin key it writes passes the same check (`assertDarwinNative`), so
   a published `latest.json` never names another archive. Copies of the classic app that
   still run on a Mac, 0.19.x and older included, read `latest.json` and are
   offered the native archive as their update: the classic updater installs
   whatever signed `.app.tar.gz` the feed names over `Lattice.app` and
   relaunches the executable the new `Info.plist` names, and the archive is
   signed with the same updater key. `latest.json` is published with every
   release.
6. **Check the release assets for font files.** Downloads the draft's assets
   and runs `node scripts/check-font-leaks.mjs assets <dir>`: only the signed
   artifacts, `latest.json` and `latest-native.json`, none of them a font.
7. **Publish** with `gh release edit "$GITHUB_REF_NAME" --draft=false`. A tag
   with a suffix (`v0.19.0-rc.1`) rehearses the workflow: it uses its
   version's release lead and its draft stays a draft. Delete the draft and
   the tag afterwards.

If any verification step fails, the Release simply stays a draft and nothing
reaches users.

#### Two feeds: the classic app and the native app

Every release carries two updater feeds:

- `https://github.com/lattice-writer/lattice/releases/latest/download/latest.json`,
  the classic app's feed (`plugins.updater.endpoints` in `tauri.conf.json`),
  read by every classic copy. Its Mac entries name the native archive:
  `release.yml` generates it with `darwin-aarch64` and `darwin-aarch64-app`
  from the native entries, `macos-intel.yml` adds `darwin-x86_64` and
  `darwin-x86_64-app` the same way, so a classic copy on either Mac updates
  into the native app (`scripts/hand-macs-native.mjs`). It never lists a
  classic Mac archive.
- `https://github.com/lattice-writer/lattice/releases/latest/download/latest-native.json`,
  the native app's, on Apple silicon from `release.yml` and on Intel from
  `macos-intel.yml`, which merges its `darwin-x86_64` entries in.

Each app asks the lattice-writer address first and then the same path under
`leo1oel/lattice`, the repository's address before the move, so neither
depends on GitHub's redirect from the old name. The archive URLs inside a
feed name the repository the release ran in (`GITHUB_REPOSITORY`).

Every Mac runs the native app. A classic copy of 0.19.x or older installs the
native archive from `latest.json` as its next update, through the signed
updater (same bundle name and identifier). The native app updates from its own
feed and has no way back to the classic version. Windows and Linux never see
the native files. See [`gpui/docs/updater.md`](../gpui/docs/updater.md).

### `linux-appimage.yml`

The Linux AppImage is built after the Mac release, not beside it, so it cannot
change what Mac users get: `release.yml` does not mention Linux, and this
workflow starts from its `workflow_run` event only once a tag's Release run
has **succeeded**, that is, once the Mac release is published. A Release run
that fails starts nothing here; a Linux failure leaves the published release
as it is, without an AppImage, and keeps the Release run (which `web-demo.yml`
waits on) green.

From the release's commit (`workflow_run.head_sha`), on GitHub's runners:

1. **build** (`ubuntu-22.04`, so the AppImage's glibc floor is 22.04's):
   `pnpm tauri build --bundles appimage` with the same pinned Synara source,
   licensed fonts and Firecrawl key as the Mac build, then
   `.github/scripts/unbundle-wayland-client.sh`, which rebuilds the AppImage
   without the `libwayland-client` linuxdeploy bundled from 22.04 (the host's
   Mesa needs the host's own, or WebKit cannot create its EGL display and the
   window stays empty), then
   `check-font-leaks.mjs assets` on the AppImage alone (an allowed asset name,
   not a font) and `check-font-leaks.mjs appdir` on its extracted contents
   (no Timeless file outside the binary, no font outside the bundled
   runtimes under `usr/lib/Lattice/`).
2. **smoke** (Docker guests `ubuntu:22.04`, `ubuntu:24.04`, `ubuntu:26.04`,
   `fedora:45`, with GTK 3, Mesa and Xvfb): `.github/scripts/smoke-appimage.sh`
   extracts the AppImage, requires every bundled ELF to resolve its libraries
   and its glibc/libstdc++ versions, and requires the app to still be running
   20 s after launch under Xvfb, with WebKit's web process still running at
   15 s (when it dies, the app stays up with an empty window). A stand-in
   `latexmk` the app starts must run through `/usr/bin/env` with none of the
   AppImage's folders in its environment (`src-tauri/lattice-core/src/commands/appimage.rs`).
3. **e2e** (four machines, TeX Live from apt): `tauri-driver` with
   WebKitGTK's `WebKitWebDriver` launches the AppImage itself under Xvfb, and
   `scripts/linux-e2e.mjs` checks that the first launch opens the tutorial,
   its build succeeds and the PDF draws page 1, **Build** rebuilds it, the
   Get started list shows the Agent step, and the Agent panel shows the
   Agent. The machines set what the sandbox needs
   (`--expect`): `ubuntu-22.04` as the image ships (either outcome), an
   `ubuntu-24.04` with bubblewrap removed (the panel must say it is not
   installed and what to install), and an `ubuntu-24.04` with bubblewrap and
   `kernel.apparmor_restrict_unprivileged_userns=1` (the panel must name the
   AppArmor setting), and an `ubuntu-24.04` with bubblewrap and the
   restriction off (reduced isolation saved in the fresh home, for a kernel
   before Linux 6.12), where the Agent must start inside its sandbox. A failure uploads a screenshot and the page text as
   `linux-e2e-evidence-<runner>-<expect>`.
4. **attach**, only after all three: `gh release upload --clobber` of the one
   `Lattice_<version>_amd64.AppImage` (a re-run replaces it; the job fails if
   the release then holds anything but exactly one AppImage), then appends an
   "Install (Linux, experimental)" section to the release notes once.

**Linux copies do not update themselves.** The build passes
`--config src-tauri/tauri.linux.conf.json` (which sets `createUpdaterArtifacts: false`
and declares the `.tex` file association), so no updater
artifact is made or signed for Linux, and `latest.json` has no Linux
entry; the release notes tell Linux users to download each
release. The classic app registers no updater plugin on any platform since 0.30
(`src-tauri/src/lib.rs`). A separate notice checks the latest release metadata
for an AppImage and links to GitHub Releases; Settings → App updates also links
to the latest release. Offering in-app updates on Linux would mean bringing the
updater plugin back, signing the AppImage with `TAURI_SIGNING_PRIVATE_KEY` and
merging a `linux-x86_64` entry into `latest.json`.

When a release's Linux checks fail, re-running the failed jobs of that tag's
Linux AppImage run only retries a transient failure (a runner, the network, an
apt mirror). A re-run keeps the workflow file the original run started from
and checks out the tag's commit for the scripts it runs, so a fix to the
workflow or to the code, merged on `main`, takes effect at the next tagged
release; until then that release has no AppImage.
A pull request that changes the packaging (the workflow, the smoke script,
`unbundle-wayland-client.sh`, `scripts/linux-e2e.mjs`, `scripts/check-font-leaks.mjs` or the runtime pruning
in `scripts/lib/runtime-prune.mjs`) runs steps 1–3
with the open-licensed fonts and no baked-in keys, and attaches nothing; so
does a manual `workflow_dispatch` run.

### `macos-intel.yml`

The Intel-based Mac build follows the Linux AppImage's pattern: `release.yml` does
not mention it, and it starts from Release's `workflow_run` event only once a
tag's Release run has **succeeded**. It builds the native app only; the classic
app is not built for any Mac. An Intel failure leaves the published release
without its `_x64` assets and both feeds without `darwin-x86_64`:
Intel copies stay on their version until a release whose Intel build passes,
and nothing changes for Apple silicon. It is a separate app rather than a
universal binary, which would double the Apple silicon download.

From the release's commit, on GitHub's runners:

1. **native**: `gpui-package.yml` with `flavor: main`, `arch: x86_64` and the
   release's commit as `ref`, on `macos-15-intel` so the staged Synara runtime
   is the host's. It makes `Lattice-native_<version>_x64.dmg`, `.app.tar.gz`,
   `.app.tar.gz.sig`, the Typst helper `Lattice-typst_<version>_x64.tar.gz`
   with its `.sig`, and a `latest-native.json` listing `darwin-x86_64` and
   `darwin-x86_64-app`, and checks every Mach-O file in the app, and the
   helper, for x86_64. Its artifact is `lattice-gpui-macos-x86_64-main`.
2. **native-smoke** (a fresh `macos-15-intel`):
   `.github/scripts/smoke-macos-dmg.sh` installs the native app from the DMG,
   checks Gatekeeper accepts it, launches it, and requires a Lattice window on
   screen. Its screenshot and log are uploaded as
   `macos-intel-native-smoke-evidence`.
3. **attach**, only after both: `check-native-feed.mjs --arch x86_64`
   (and `--typst --arch x86_64`) checks the native files and their
   signatures, `check-font-leaks.mjs assets` the files to upload; it stops if
   `latest.json` or `latest-native.json` already lists a `darwin-x86_64`
   archive with a different signature (a full re-run's new build). Then it
   uploads the native and Typst files with `--clobber`.
   `scripts/add-updater-platform.mjs` verifies the native archive's signature
   against `plugins.updater.pubkey` and adds `darwin-x86_64` and
   `darwin-x86_64-app` to the release's `latest-native.json`, and
   `scripts/hand-macs-native.mjs` hands `latest.json` the same entries;
   `latest-native.json` goes up first. The `darwin-aarch64` entries stay as
   they were. Finally it appends an "Install (Intel-based Mac)" section naming
   the native DMG to the release notes once.

The Apple silicon asset names are `Lattice-native_<version>_aarch64.*`; the
website links the `_x64.dmg` separately. As with Linux, a re-run uses the
original workflow file and the tag's code, so a fix merged on `main` takes
effect at the next release.
`macos-intel-retry.yml` re-runs a release's Intel run once when its first
attempt fails: the failed jobs when one failed, or the whole run when GitHub
failed it without creating smoke and attach (v0.16.4's "Internal server
error", which `gh run rerun --failed` refuses). An attempt whose attach
succeeded is left alone, and a second failure stays red.
A manual `workflow_dispatch` run builds and launches the native app as
`gpui-package.yml` does and attaches nothing.

### `web-demo.yml`

Once the Release workflow succeeds, `web-demo.yml` builds the website's interactive demo (`tools/web-demo/`, `node scripts/web-demo.mjs`) from the release's commit and publishes it to the `gh-pages` branch under `demo/`, so <https://lattice-writer.github.io/lattice/demo/> always runs the version people download.
It writes nothing outside `demo/`: the rest of `gh-pages` is the website.
The build is checked before anything is published (no Timeless font, by name or by bytes; no bench code; the startup download within its budget; the app opens in headless Chrome), and a failed check leaves the previous demo up.

### `user-guide.yml`

A push to main that changes `docs/guide/`, `scripts/user-guide.mjs`, `scripts/lib/util.mjs` or the workflow itself makes `user-guide.yml` render the user guide (`node scripts/user-guide.mjs --out DIR`: the pages, a sidebar grouped by the README's `##` headings, and a search index per language) and publish it to the `gh-pages` branch under `guide/`, so <https://lattice-writer.github.io/lattice/guide/>, which Help ▸ User Guide opens in both apps, follows main within minutes.
It writes nothing outside `guide/`, and shares `web-demo.yml`'s publish group so the two never push to `gh-pages` at once.
GitHub keeps only one pending job in that group, so a guide publish that queues while another job holds it can replace a waiting web-demo publish: after a release, check that the demo shows the new version, and run `web-demo.yml` again if it doesn't.
The trigger paths leave out the renderer's `marked` dependency; after a bump that changes its output, run the workflow by hand.
Run it by hand (`gh workflow run user-guide.yml --ref <ref>`) to publish another ref, for example to put back the guide of a release.

### `release-cache.yml`

A separate workflow on `main` warms the prepared Synara runtime cache.
The caches `ci.yml` and `gpui.yml` save from main do not cover it, so the weekly schedule and a manual run (`gh workflow run release-cache.yml --ref main`) warm it; after a Synara pin bump the first release builds the runtime on a miss unless someone runs it first.

The job builds and stages the pinned runtime without a Developer ID certificate, then saves that unsigned directory on the default branch where tag workflows can restore it.
The native app's build re-signs the restored binaries before it packages them.
Changing the Synara pin or preparation script creates a new cache key; the first release can still build on a miss, while later releases restore the warmed result.

## Where the macOS jobs run

`gpui-package.yml`'s **macos** job for
Apple silicon (which `release.yml` calls as **gpui**) runs on the Mac mini, through
[runner-up](https://github.com/kunchenguid/runner-up), instead of waiting in
GitHub's macOS queue. It asks for `runs-on: lattice-mac`, runner-up's pool
label. So does `nightly-e2e.yml`, the nightly full gate on main
(`docs/agent-validation.md`), which the same variable moves;
with one place, a tag pushed while it runs waits for it to finish. **draft** and **publish** stay on `ubuntu-latest`. The
Intel (including `gpui-package.yml` with `arch: x86_64`), Windows and Linux
workflows still run on GitHub.

**Fall back to GitHub's runners** by setting a repository variable, then
re-running the failed jobs or pushing the tag again:

```sh
gh variable set LATTICE_MACOS_RUNNER --body macos-latest -R lattice-writer/lattice   # GitHub's runners
gh variable delete LATTICE_MACOS_RUNNER -R lattice-writer/lattice                    # back to the Mac mini
```

A job that is already waiting for `lattice-mac` keeps waiting after the
change: cancel the run and start it again. The steps are the same either way;
the Mac-only ones check `runner.environment`.

### How the Mac mini is set up

- **runner-up** v0.1.13 in `~/.local/bin`, run by the LaunchAgent
  `~/Library/LaunchAgents/com.github.runner-up.plist` (log:
  `~/Library/Logs/runner-up.log`). The Mac mini is both the coordinator and
  the only machine. The coordinator signs in through `gh auth token` (an admin
  of this repository) and stores no token.
- **The setup** is `~/Library/Application Support/runner-up/config.json`: this
  repository only, one pool `lattice-mac`, and one **host** place, `mini-1`,
  of 8 cores and 10 GB. The Mac's other 4 cores and 6 GB stay its owner's
  (`roomCores`, `roomMemoryMB`), so one job runs at a time and a second one
  waits at GitHub. `allowForkPullRequests` is `false`: runner-up's fork guard
  refuses any job from a fork's pull request.
- **Why a host place, not a tart VM.** A macOS tart image is 25 to 50 GB and the
  system disk has about 23 GB free, so the job runs on the Mac itself, as its
  owner, in a folder runner-up makes for the job and deletes afterwards
  (`~/.local/state/runner-up/agent/places/mini-1/host`). The checkout, both
  Cargo targets, `node_modules` and `$RUNNER_TEMP` all live there, apart
  from the crew's worktrees, `~/.capy/work` and
  `~/Library/Caches/lattice-gpui-build`. It builds cold every time:
  `rust-cache` and the pnpm store cache run on GitHub's runners only, and
  the owner's sccache is turned off for the job.

`runner-up status` shows the place and any waiting job. To stop taking jobs,
`launchctl bootout gui/$(id -u)/com.github.runner-up` (running jobs carry on),
then fall back as above.

### What the job does on the Mac mini

`scripts/release-macos-job.sh` keeps a job on the owner's own Mac from
leaving anything behind:

1. **`begin`** fails the job at once when the disk has under 20 GB free
   (`LATTICE_RELEASE_MIN_FREE_GB`), sets `CARGO_BUILD_JOBS` to fit the
   place, and sets `RUSTC_WRAPPER` empty so no compiled-in key reaches the
   owner's shared sccache. It takes no in-app lock: building, signing,
   notarizing and publishing never open a window, so a release runs beside
   an e2e or a `pnpm ci:local` gate and shares the CPU with it. The native
   app's dmg (`gpui-bundle.mjs`, `hdiutil` alone) opens no Finder window and
   waits on no Automation prompt.
2. **`import-certificate`** and **`api-key`** put the Developer ID
   certificate in a keychain of the job's own and the App Store Connect key in
   a mode-600 file, both under `$RUNNER_TEMP`. The updater key and the
   other secrets stay in environment variables of the steps that need them.
3. **`cleanup`** runs whatever happened (`if: always()`): it deletes the
   keychain and takes it off the search list, deletes the key files, the fonts
   deploy key and the licensed fonts, and fails the job if a signing keychain
   is still listed. runner-up then deletes the job's folder.

Secrets live only in GitHub. They reach the Mac mini only as a job's
environment, and nothing of them is left once the job ends.

## Required GitHub secrets

| Secret | Used for |
| --- | --- |
| `APPLE_CERTIFICATE` | Base64-encoded Developer ID Application `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | Password for that `.p12` |
| `KEYCHAIN_PASSWORD` | Password for the temporary CI keychain (any value) |
| `APPLE_API_KEY` | App Store Connect API **key ID** (also names the `.p8` file) |
| `APPLE_API_ISSUER` | App Store Connect API issuer ID |
| `APPLE_API_PRIVATE_KEY` | Contents of the App Store Connect `.p8` private key |
| `TAURI_SIGNING_PRIVATE_KEY` | Updater signing private key (minisign) |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password for it (empty string for the current key) |
| `LATTICE_FIRECRAWL_KEY` | Shared Firecrawl key baked into release builds |
| `LATTICE_FONTS_DEPLOY_KEY` | Read-only SSH deploy key for the private `leo1oel/lattice-fonts` repository (optional; without it the release ships the open-licensed fonts) |

`GITHUB_TOKEN` is provided automatically by Actions; it does not need to be
created.

## Forks cannot produce signed or notarized builds

None of the Apple secrets are available to a fork, and the updater private key
is not in the repository. A fork that pushes a `v*` tag will fail at the
certificate-import step (`security find-identity` finds no
`Developer ID Application` identity and the `test -n` assertion fails).

What a fork can do instead:

- Build the native app locally (`node scripts/gpui-bundle.mjs`, see
  [`gpui/README.md`](../gpui/README.md)). Without an Apple Developer ID the
  app is ad-hoc signed, which macOS Gatekeeper will quarantine on first open.
  Users must right-click → Open, or clear the flag with
  `xattr -dr com.apple.quarantine /Applications/Lattice.app`.
- Point the native app's updater at your own release host and sign its
  updater archives with your own key pair (see below); the pinned key is
  `plugins.updater.pubkey`. Archives built without `TAURI_SIGNING_PRIVATE_KEY`
  are unsigned and the installed app will refuse them.
- Set your own `LATTICE_FIRECRAWL_KEY`, or ship without one — webpage import
  then asks the user for a key.

## Rotating the updater signing key

**Last rotated 2026-10-25** (new minisign key ID `B984A4F7ACF6F51B`).

The previous key pair (key ID `352AE3E46AE8C892`) was generated in a third
party's temporary environment (this is stated plainly in the setup notes this
document replaces), delivered to the maintainer as a file, never rotated, and
had an empty password. Anyone who still holds a copy of it can sign an artifact
that every install of 0.12.0 or earlier accepts as a legitimate update, which
is why it was replaced. Deleting the old documentation does not remove it from
git history, and the private key's exposure has nothing to do with this
repository's contents anyway; rotation was the only mitigation.

The current private key has a password. The maintainer generated it locally and
keeps the key and its password in `~/.lattice-secrets/updater-2026-10/` on
their Mac (outside every repository), in the `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` GitHub secrets, and in an offline backup.
Nothing else holds a copy.

The first release built after the rotation has to carry the reinstall warning
from step 5 below. A lead that can go into its `.github/release-notes/vX.Y.Z.md`:

> **Please download and install this version manually, once.** This release is
> signed with a new update key. Copies of Lattice 0.12.0 and earlier only
> trust the old key, so they will not offer this update automatically. Download
> the DMG from this page and install it over your current copy; your projects
> and settings are kept, and automatic updates resume from here on.

Runbook:

1. Generate a new pair:

   ```bash
   pnpm tauri signer generate -w ~/.lattice-secrets/updater-YYYY-MM/updater.key
   ```

   Set a strong password, and write the private key outside every repository
   and worktree.

2. Put the **public** key into `src-tauri/tauri.conf.json` under
   `plugins.updater.pubkey`. Commit that; it is meant to be public.

3. Put the **private** key into the `TAURI_SIGNING_PRIVATE_KEY` GitHub secret
   (the full file contents), and its password into
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Never commit it, never paste it into an
   issue, and do not keep it in a shared drive or chat.

4. Cut the next release normally.

5. **Warn users in the release notes.** Installed copies verify updates against
   the *old* public key, which is compiled into the app they are running. They
   will reject every artifact signed with the new key and will silently stop
   updating. Every existing install has to download and reinstall the DMG once,
   after which automatic updates resume. Say this at the top of the release
   notes for the rotating version, and consider keeping it in the notes for a
   release or two afterwards.

Because of step 5, rotate at a moment you are willing to ask everyone to
reinstall — ideally before the user base grows.
