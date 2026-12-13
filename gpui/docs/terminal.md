# The Terminal panel

One of the features [the GPUI app](../README.md) has so far.

Has the Tauri app's Terminal panel, on Zed's alacritty-based terminal (`src/terminal.rs` and `crates/lattice-gpui/src/terminal/`): ⌃` (the Panels menu, View ▸ Terminal or the palette) opens it across the foot of the whole workspace with the writer's login shell in the project folder, started with Lattice's environment (lattice-core's `shell_launch`: TeX on the search path, `TERM_PROGRAM=Lattice`; on macOS and Linux the folder holding the `lattice-mcp-bridge` link also comes first on `PATH`, added by `command_with_bin` in `terminal/launch.rs`, so the bridge needs no path there), and hides it again with its shells running.
The screen is drawn as the Tauri app's xterm.js draws it: the code theme's ground, ink, caret and selection, the ANSI colours from the design system's status and file-glyph colours, a program's colours lifted to 4.5:1, the editor's face at 12px, a blinking 1px caret, Lattice's scrollbar, the input method's composition at the caret, ⌘-click on a link, which opens in the browser, or in the Browser panel when Settings chose it ([browser.md](browser.md)).
New terminal (the strip's +, its ⋯ menu) opens another as a tab, renamed by a double-click; ⌘F finds in the scrollback; ⌘W closes the tab in front, and a tab, the panel or a switch to another project asks first while a command still runs there. Run (the tab strip's build chip on a code file, ⌘R) opens a tab named for the file, or reuses the one it opened, and types the file's command into its shell once the prompt shows ([Builds](builds.md) says which files run and how the command is chosen); while that tab's foreground job is the run, the chip reads Stop.
A shell that exits cleanly takes its tab with it, the last one the panel; any other exit says how it ended.

## Settings › Terminal

Settings has a Terminal page after Editor & builds ([settings.md](settings.md)), and every row is found by Settings search and the command palette.
Every default is what the panel did before, and a changed value is kept in `settings.json` (`terminal`) across reopening, restarting and updating.
Appearance:
- The colour scheme follows the code theme by default, with the theme file's `terminal` colours still applying, or is one of VS Code, GitHub, One, Solarized, Catppuccin, Tokyo Night, Dracula, Nord and Monokai.
- Each scheme has a light and a dark form, from its upstream palette where it has both and derived from the dark form where it has none (Monokai and Nord).
- Light or dark follows the app, or is always dark or always light.
- Higher contrast lifts a program's colours to 4.5:1 on the ground, on by default.

Font, cursor and the colours redraw every open terminal at once.
- The face follows the editor's, or is a monospace face installed on this computer: the list holds the well-known monospace faces it finds plus any whose name says mono or code, and Other font lets you type any name.
- Size is 10 to 24 px (12 by default), line height 1.0 to 2.0 (1.2), and ligatures are off.
- The cursor is a bar (default), block or underline, blinking by default.

Shell, start folder and scrollback are read when a terminal starts, so a change reaches new terminals only, and the row says so.
- The shell is the account's login shell by default, a shell listed in `/etc/shells` that is installed, or a path you type with its arguments; on Windows the list is PowerShell 7, Windows PowerShell, cmd and Git Bash.
- Start as a login shell is on by default, and the folder is the project's, the home folder or one you choose (the project's when it is missing).
- Scrollback is 5000 lines by default.
- Copy on select (off) copies as the selection is made, and on macOS Option as Meta (off) sends Option keys as Escape-prefixed keys.
- A program's colour query (OSC 10/11) still answers with the code theme's colours.

## In the e2e scenario

On macOS the `terminal` module (`scenario/e2e/terminal/`, `terminal_focus.rs`, run once with the other modules, not inside the smoke flow; Windows' PowerShell is checked by hand) checks the Terminal panel: ⌃` opening it with the login shell, focused; native keys typed into the shell in the project folder and Tab reaching it; a second terminal's tab strip, a rename and ← → along the tabs; a failed shell saying how it ended; where the keyboard goes as the panel hides, a shell starts or exits on its own, or a tab's rename (a name with a space, typed with Vim's keymap loaded) is left for the document; Space on a tab selecting it at once after Vim is turned off; and the keyboard handed back when the panel hides over its find field. Its Settings steps (`terminal/settings.rs`) set the scheme, size, line height, ligatures, contrast and cursor and check the open terminal is drawn with them, and that bash chosen in Settings starts the next terminal. Rules a unit test settles are not e2e steps: the shell's variables (`lattice-core` `terminal::launch`), a program's colours being the design system's (`lattice-ui` `editor_theme::terminal`), an unfocused caret never blinking (`terminal/screen.rs`) and the choices reading back from `settings.json` (`lattice-settings`). With `LATTICE_TERMINAL_SHOTS=DIR` it saves the window at several looks.
The `run_file` module checks the same Terminal tabs: the tab named for the run file, one tab for repeated runs, the interrupt, and a name full of shell characters typed into the real interactive zsh.
