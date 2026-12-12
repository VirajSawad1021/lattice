# Plugins and themes

## Themes

Open **Settings › Appearance**. Under **Theme**:

- **Color theme** picks light, dark or the system's appearance.
- **Palette** picks Lattice's own colors or a theme you installed.
- **Tint**, **Accent** and **Translucency** adjust the colors and the frosted window background.
- **Theme files** has **Browse themes…** (themes others have published: choose **Install** on one, then pick it under **Palette**), **Install from file…** (a theme file you were given), **Show themes folder** (where your installed theme files live) and **Remove theme**.

![Browse themes, listing the Harbor theme with an Install button](images/en-browse-themes.webp)

### Code themes

The editor's syntax colors are set separately under **Code theme** on the same page. The default is **GitHub**; **VS Code** (its Light+ and Dark+ colors), **Weft & Warp** (Lattice's own), **One**, **Solarized**, **Catppuccin**, **Tokyo Night**, **Dracula**, **Nord** and **Monokai** are the others. A code theme you chose stays until you choose another.

**Light or dark** decides which variant shows: **Match app** follows the app's appearance, or fix **Light** or **Dark**; a theme that comes in one variant only says so. Code blocks in the visual editor use the same code theme as source files. An installed theme that sets its own syntax colors wins over the code theme.

![Settings › Appearance › Code theme, with VS Code selected and the other code themes as cards](images/en-code-theme.webp)

## Plugins

Plugins extend Lattice in two ways: they add commands to the command palette (`⌘K`), and from plugin API level 2 (native Mac app) they can add dockable **panels** and **title bar buttons**. Every plugin runs in a sandbox and reaches only what its manifest declares and you allow.

![Lattice plugin sandbox and API level 2 architecture](images/diagram-plugins.svg)

Open **Settings › Plugins**. The page has two views, **Installed** and **Browse**, and one search field for whichever view is showing.

### Panels, title bar buttons and fault isolation

A plugin panel is a sandboxed web page docked on the left, right or bottom of the workspace (and toggleable from the command palette or its own title bar button). It follows your light and dark theme automatically and reads only the live app or project data you approved (such as build status or bibliography entries).

> [!NOTE]
> Panels are isolated from Lattice itself: if a panel crashes or hangs, Lattice replaces only that panel with a **Reload** and **Show error** placeholder while the rest of your window keeps working. Hidden panels hibernate automatically to save memory.

### Custom panels and interface changes from the Agent

In the native Mac app, you don't even have to package a plugin to add a small personal panel or tidy the window. In the [Agent panel](agent.md), ask in plain words — for example:

- *"Add a panel on the right that shows my build status and word count"* — the Agent builds a sandboxed panel with `panel_create` and shows it at once; remove it anytime from **Settings › Plugins** or by asking the Agent.
- *"Hide the Git and history buttons"* or *"Tint the Project tree warm"* — the Agent updates the window immediately, and every change is listed with **Take back** in **Settings › Appearance › Interface**.

### Browse the plugin market

**Browse** lists the plugins in the Lattice plugin market. The list is signed, so Lattice refuses one that has been tampered with, and when you're offline it shows the last list it verified. Sort by most downloaded, recently updated or name, and choose **Refresh** to fetch the list again.

Choose a plugin, or its **Install…** button, to see its details: who made it, its version and licence, what **This plugin can** do and what it can't, and the commands it adds. Then choose:

- **Install and turn on**: installs the plugin and turns it on.
- **Install only**: installs it turned off, to turn on later.

![Settings › Plugins › Browse, listing plugins from the market](images/en-plugins.webp)

### Installed plugins

Each installed plugin shows where it came from: **Reviewed** for a plugin from the market, **Not reviewed** for one installed from a URL, **Developer** for a folder. Turn a plugin on or off with its switch; turning it on asks first (**Turn on Name?**) and lists what it will be able to do. A plugin that needs a key or a token gets a field for it on its card, with **Save** and **Clear**. Remove a plugin from its card.

When an update is available, the card says so with **Update…**. **Update all** applies every update that asks for nothing new. An update that asks for more than you allowed says **Asks for new permissions** and waits on its own card; **Review…** lists only what is new, with **Allow and update**, or **Keep** the version you have (for example **Keep 1.2.0**).

If a plugin is withdrawn from the market, Lattice turns it off and says why on its card (**Learn more**). Plugins run on macOS only for now.

### Install a plugin yourself

- **Install from URL…**: a plugin's `.zip` release over `https`, checked against the SHA-256 its author publishes.
- **Install from folder…**: for developing a plugin; Lattice runs the folder in place, so your edits apply on the next run.

Writing a plugin or a theme? Start with [Your first plugin](plugin-development.md) or [Making a theme](theme-development.md).
