# Builds

One of the features [the GPUI app](../README.md) has so far.

Builds with lattice-core's latexmk build on one click (or ⌘S / Ctrl+S, which saves and builds, as in the Tauri app; ⇧-click rebuilds clean), once when a project is entered (whatever Settings › Editor & builds says), and after each save (the Tauri app's default automatic builds), and reloads the PDF in place.
A build the writer asks for brings a closed, hidden or covered PDF to the front, except over a document docked among the PDF's tabs while the keyboard is in it: that document stays in front with the keyboard, so typing, Vim's `:3` and `:q` after `:w` included, goes on there (`shell/pdfs.rs`).
A write the window's open editors do not own (the Agent, a terminal, another editor, an Overleaf pull) to a build input builds once the writes pause for 1.5 s, and so does an outside edit of an open file; files only a build writes (its aux, log and synctex files, the root document's PDF, bbl, -blx.bib and achemso's acs-<name>.bib, `_minted`/`svg-inkscape`, the atomic-write temporary, `.git`, a `.gitignore` (which the app adds its own lines to as a project opens), and whatever the last pass's recorder named) start no build.
After a build that stalled, automatic builds wait until an input changes; Build still runs on request.
A successful build of an Overleaf-linked project becomes an "Auto-saved version" git commit, at most every 2 minutes.
The Build button's hover card lists the passes latexmk ran; a build can be stopped, a switch to another project asks first while one runs, and the build files cleaned; a quiet (live-preview) build's success shows the chip's check without the flourish.
The build's diagnostics are the Tauri app's card over the PDF (or docked under it, a choice kept for every project and imported from the Tauri app's): TeX's messages in plain words with the failing line quoted, Lattice's own build advice in the interface language (copies and logs stay in English), a typo's one-click fix, a missing package's install, the whole raw log, and errors that jump to their line (F8 / ⇧F8 step through them).
Each open editor underlines the whole line of each of the build's diagnostics while its text is the text the build compiled, so the marks go on an edit and come back on its undo.
A failed build's card offers Fix all, which hands the build log and its errors to the Agent through the compile-repair task relay, under the permission mode the writer chose in the Agent, and each explained error offers Ask the agent for that one error.
While the repair runs, the card shows its progress, every editor of the project is read-only, and Cancel repair stops it (Unlock anyway frees the editors once a cancel has not stopped it within 10 s).
When the Agent is not available (no provider connected), the card says why instead of starting a repair; for an Overleaf collaborator without write access, Fix all and Ask the agent are disabled.
Once a repair has run, the card's footer says whether the build after it still fails and offers View repair, which opens the Agent thread that did it.

## Running a code file

The chip at the right end of the editor's tab strip follows the file in front.
A `.tex` or `.typ` file builds, as above.
A code file runs instead: `.py`, `.sh`, `.bash`, `.zsh`, `.R`, `.jl`, `.js`, `.mjs`, `.ts`, `.go`, `.java`, `.lua`, `.rb`, `.pl`, `.gp`, `.gnuplot`, `.plt`, a Makefile, or any file with a command its writer chose (Edit run command… in the palette, on the chip's hover card, or in the right-click menu of a chip that already runs the file).
The chip then reads Run, and Stop while the file runs.
Pressing Run saves the files with unsaved edits, raises no PDF and asks for no `.tex` file; it opens or reuses a Terminal tab named for the file, waits for the login shell's prompt, and types the command into it, so conda, venv, pyenv and nvm apply as they do by hand.
A shell that has left the project folder is sent back to it first.
Stop sends SIGINT to the tab's foreground process group (Ctrl-C where there are no process groups).
⌘R (Ctrl+R off macOS, where the editor's Vim modes and Emacs keys keep Ctrl+R for themselves) and the palette's Run current file and Stop run do the same, and its Edit run command… works on any file but a document, so a `.c` or `.rs` file can be given a command to become runnable; ⌘S saves and builds as before, whatever file is in front.
The ⌘R key on a document builds it.

The default command comes from the file and the project (lattice-core's `run_file` module): a `.sh`, `.bash` or `.zsh` script that starts with `#!` and is executable runs as `./file`; Python runs `uv run` when the project has a `uv.lock` or the file has a PEP 723 header and the login shell finds `uv`, else the project's `.venv` or `venv` interpreter, else `python3` (`python` on Windows); the other kinds run with their usual interpreter (`bash`, `zsh`, `Rscript`, `julia`, `node` (for `.ts` too, which needs a Node that runs TypeScript, else keep another command), `go run`, `java`, `lua`, `ruby`, `perl`, `gnuplot`, `make`).
The writer's own command is kept in the app's `settings.json` under `runCommands`, by project folder and then path in it, with `{file}` standing for the quoted path (`{path}` for `./path`, `{dir}` for its folder).
No command is ever read from the project folder, so opening a project cannot choose what Run types into a shell.
The path is quoted for the login shell's family (single quotes for zsh, bash and sh, with control characters spelled as `$'\xHH'`; fish's own escapes; PowerShell's `powershell_quote`), and a name that starts with `-` is typed `./-name`, so any file name reaches the program as one argument equal to the name.
A shell that cannot be given a tab or a line break in a name (sh, PowerShell) refuses such a file with a notice.

## In the e2e scenario

The `watched_builds` module (`scenario/e2e/watched_builds.rs`): a write to a file no editor has open building once the writes pause, a burst of such writes building once after the last of them, an outside edit of an open file waiting for the pause too, a file only a build writes starting no build (nor, open in an editor, making the PDF older when it reloads), and the card's docked or floating choice kept in the settings.
The `build_marks` module (`scenario/e2e/build_marks/mod.rs`): the broken build's error underlined in the editor whose text it compiled, gone on an edit and back on its undo.
The `compile_repair` module (`scenario/e2e/build_marks/compile_repair.rs`): Fix all on the broken build locking the editors while the repair starts, and, with no Agent service staged in a scratch run, the card saying why with the editors writable again and Fix all offered once more.
The `run_file` module (`scenario/e2e/run_file.rs`): the chip reading Run on a `.py` file and Build on `.tex`, Run saving the file and typing its command into a tab named for it with no PDF raised and no notice, a second Run reusing the tab, Stop interrupting a sleeping script and the chip returning to Run, a `.sh` and a `.py` file name with spaces, quotes, a dollar sign and backticks running as one argument, a name with `!` and a leading dash, unsaved edits saved by pressing the chip, a shell that left the folder sent back, Edit run command… on a `.c` file, keeping a command in the settings file, refusing a line break, and forgetting it again by an empty field or Restore default; a `.typ` file keeps the chip on Build, and the chip on a `.tex` file builds.
