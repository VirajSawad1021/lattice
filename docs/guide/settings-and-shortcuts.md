# Settings and shortcuts

## Settings

Open **Lattice › Settings…** (`⌘,`). The search box at the top finds any setting by name, and by the words you might use for it: "frosted glass" finds **Translucency**, ".aux" finds **Hide auxiliary files**.

![Settings › Appearance: interface language, size, sounds, notification position, tab style, fonts and themes](images/en-settings.webp)

| Section | Page | What's there |
| --- | --- | --- |
| **General** | **Appearance** | Interface language (**Match system**, English or Simplified Chinese), interface size, sounds, notification position, tab style; font, size and line height for the source editor and the **Visual editor** (the Markdown preview and a `.tex` file's Visual view), and the Visual editor's line width; **Theme** (color theme, palette, theme files, tint, accent, translucency); **Code theme**; **Title bar tools**; **Places**, **Region colors** and **Changes** (the native Mac app only, see below). See [Plugins and themes](plugins-and-themes.md). |
| | **Editor & builds** | **Editor**: keymap (default, Vim or Emacs), the citation command Insert citation writes (see [Citations](citations.md)), your name, **Check spelling** (macOS's checker, which underlines misspellings, in the native Markdown editor too, and never corrects them for you), and for the Markdown editor **Smart punctuation** and **Typewriter mode** (see [Writing](writing.md#the-editor)). **Builds**: automatic build, auxiliary files and **Hide auxiliary files**, Typst support, and with a project open the compile engine, shell escape, **Stop on first error** and Live preview. **App updates**: the version and **Check for updates**. See [Building](building.md). |
| | **Terminal** | Color scheme, font, cursor style, default shell and scrollback length for Lattice's built-in terminal tabs. |
| **Agent** | | Providers, Display (with the folders outside the project the Agent may read), MCP, Skills, Usage & limits, Archived threads, Model endpoint, Environment. See [The Agent](agent.md). |
| **Integrations** | | [Overleaf](overleaf.md), Literature services (keys for literature search), [Plugins](plugins-and-themes.md#plugins). |
| **Diagnostics** | | TeX doctor, Logs. |
| **About** | | Acknowledgements. |

![Settings › Editor & builds: editor keymap, spelling, builds and Hide auxiliary files](images/en-settings-editor.webp)

`⌘+`, `⌘−` and `⌘0` (or **View › Bigger / Smaller / Actual Size**) change the interface size, the same setting as **Appearance › Interface size**, for every window.

The **Source editor** and **Visual editor** groups in **Appearance** set each editor's font, size and line height, and open documents change as you move a slider. The classic Lattice app still calls the second group **Visual Markdown editor**. The **Visual editor** group's settings apply to the Markdown preview and to a `.tex` file's Visual view. **Line width** sets how wide the Visual editor's text column is: **Narrow column** keeps the old 760-pixel column, 60 to 140 characters makes the column a number of characters of the chosen font, so it grows with the font size, and **Full width** uses the whole panel. That helps on a wide display. **Restore defaults**, at the right of each group's title, puts back that editor's font, size, line height and line width and changes nothing else. Choose **Undo** in the notification that follows to bring your choices back.

**Interface (native Mac app).** Under **Appearance**, **Places** hides or shows a title bar item (the project title, the Panels menu, the workspace switcher, the search field, the chips of hidden panels, Track changes, Annotations, Overleaf, Git, history and connected programs), a status bar item or a panel header's buttons. **Region colors** gives the title bar, Project tree, Papers, Agent, editor or PDF background a color of your own for the light and the dark appearance; Lattice nudges it so the text on it stays readable. **Changes** lists every change with who made it (you, an agent or an edit to the config file) and when, a **Take back** for each, and **Reset all**. A hidden button's command stays in the command palette and the menu bar, and the title bar still fits a narrow window.
Settings, the command palette and **View › Reset Interface** are never hidden. **View › Default Interface for This Session**, or holding Shift while Lattice opens, shows the default interface once without changing your settings. The choices live in `interface.json` beside `settings.json`, which Lattice reads again as you edit it, and the history in `interface-history.json`; nothing is read from a project folder.

## Shortcuts

Press `⌘?` (`⌘⇧/`) for **Keyboard shortcuts**, the full list, with a filter by name or key. Shortcuts follow the commands you have, so the list is always current. The ones worth learning first:

| Keys | Action |
| --- | --- |
| `⌘K` | Command palette: every command by name |
| `⌘S` | Save and build |
| `⌘P` | Quick open a file |
| `⌘⇧K` / `⌘⇧L` | Insert citation / reference |
| `⌘⇧J` | Jump to PDF |
| `F8` / `⇧F8` | Next / previous build problem |
| `⌘⇧F` | Find in project |
| `⌘⌥1`, `⌘⌥2`, `⌘⌥3` | Project, Papers, Agent panel |
| `⌘1` … `⌘9` | Switch workspace |
| `⌘⇧D` | Focus mode |
| `⌘W` / `⌘⇧T` | Close tab / reopen it |

![Keyboard shortcuts, with Build, Navigate, Project and LaTeX sections](images/en-shortcuts.webp)

To use Vim or Emacs keys in the editor, set **Settings › Editor & builds › Editor keymap**.
