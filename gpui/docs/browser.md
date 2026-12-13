# Browser panel

One of the features [the GPUI app](../README.md) has so far.

Opens the web links a writer follows in the window either in the default browser, as before, or in a Browser panel docked in the window beside the editor and the PDF, which keeps its sites' sign-ins in a website data store of its own.
That covers the Agent's links and those of the window's documents, previews, terminal and Papers (below).
Settings › Editor & builds › Links › Open links in chooses between the two, and a chat link's own Open link in menu (Synara's) overrides the setting for that one link.
The idea and its first design came from a contribution to the Tauri app (lattice#1097); this is its native build, on macOS only (below).

## Where a link goes

The Agent's page asks the window to open a web link in two ways, and both end in `SynaraSurface::open_link` (`agent/surface/invoke.rs`):

- Synara's own links post `synara:open-external` to the host (`src/app/use-synara-host.ts`), with `destination` set to `external` or `panel` when the writer picked one from the link's Open link in menu.
  Synara draws that menu, and sends a plain click on a link to the host with no destination, only for a host whose frame address carries `browserPanel=1`, which the Agent island asks for on macOS for the Agent panel only (`agent:open`'s `browserPanel`, `synaraEmbedUrl`'s `browserPanel`).
  The Git workspace's frames do not ask for it, so their links carry no destination and the setting decides; Synara's settings page never asks.
  The shared host hands the link to the island's bridge (`openLink`, posted as `agent:open-link`, read by `agent/surface/events.rs`); the Tauri app gives its host no `openLink`, so it opens the link in the system browser as before.
- The host's other links (`openUrl`, which the Tauri app's opener plugin serves) arrive as the island's `plugin:opener|open_url` request, with no destination of their own.

Only `http` and `https` links are taken; anything else is refused there, as before.
Settings › Providers (Synara's settings page, in the Settings dialog) opens its links in the system browser whatever the setting says, since the dialog stands over the window the panel would open in, and so does a project's Agent working behind another project's tab (`agent_flow/projects.rs`): the window's panel is the front project's.

The Agent panel and the Git workspace send the link to their window (`SurfaceEvent::OpenLink`), and the window decides where it opens (`shell/browser_flow.rs`): the link's own destination, else the setting, and the system browser wherever the panel is not offered.

The window's other web links follow the same setting through `browser_flow::open_link`, which loads an `http` or `https` link in the panel of the window it was followed in when the panel is chosen, and hands every other link to the system as before:

- a PDF's link (`pdf/view/links.rs`), in the preview, a PDF tab or a paper's PDF, and a citation card's source (`shell/pdf_citations.rs`);
- a web link in a Markdown file's Preview (`structured/markdown.rs`) or an HTML file's preview (`html_preview.rs`);
- a link ⌘-clicked in the terminal (`terminal/screen.rs`);
- Papers' links (`papers/model/reading.rs`: a row's, the inspector's, the reader's, a citation's source, a paper with nothing to download but its page) and a source on the submission checklist (`shell/tools_flow.rs`).

These carry no destination of their own, so the setting alone decides.
The window they were followed in is the window in front when it is a workspace window, else the frontmost one that is, so a link in a PDF moved into a window of its own opens in its workspace window's panel, as the Agent's window's links do.
A link `mailto:`, `zotero:` or any other scheme goes to the system whatever the setting, since the panel loads only `http` and `https`.

Links in a sheet or dialog over the window open in the default browser whatever the setting, since the panel would load behind it: Settings, Add reference and Add papers' found records, Check references' review queue.
So do links that lead to an account the writer keeps in their own browser or to Lattice itself: Overleaf's project and invitation pages, a report sent as a GitHub issue, Help's website, repository and release notes, Get started's guides, and a plugin's own actions.

## The panel

The panel is a window part (`shell/browser_flow.rs`) with a view of kind `browser`, a known view type (`shell/trellis_layout.rs`), so a saved layout keeps it where the writer left it.
The first time it opens it docks right of the documents, so the editor, the Browser and the PDF stand side by side (`home_of`, `shell/arrange.rs`); after that it comes back where it was, like every panel.
It resizes, tabs, floats, closes and reopens like the others, and the Panels menu's Browser row and the palette's Show or hide the Browser bring it back with the page it last showed.

Each window has one panel.
A link opens in the panel of the window whose Agent sent it; the Agent in a window of its own (`agent/window.rs`) still belongs to its project's window, so its links open there.
A second link loads in the same panel and brings it forward.
Like every island, the panel's page is let go once it has been hidden or closed for a while (`HIBERNATE_AFTER`), and showing the panel again loads the address it last showed, still signed in, since the sign-in is in the store, not in the page.

Its bar (`browser_panel/bar.rs`) has Back, Forward, Reload, the page's address, Open in Default Browser and Close.
Back and Forward follow WebKit's own history (`canGoBack`, `canGoForward`, `goBack`, `goForward`), which a page's script cannot replace, and the address is the page's own after each load.
The bar is drawn with the design system's tokens (`lattice_ui`'s icon buttons, the panel's surface and its hairline, the caption text role), and each control's label is its tooltip and its accessible name, in English and Chinese.

## Its website data

On macOS the panel's pages keep their cookies, local storage and caches in a WebKit website data store of their own, named by an identifier (`WKWebsiteDataStore dataStoreForIdentifier:`, macOS 14, the native app's minimum).
Lattice and Lattice Beta each have a fixed identifier (`browser_panel/store.rs`), so every window's panel shares one sign-in, and nothing is shared with any other web view: every island built from Lattice's own pages (the Agent, the HTML preview, boards, sheets, decks, Markdown and plugins' panels) and the Overleaf sign-in window run in a store that keeps nothing (`with_incognito`).
WebKit keeps the store in the app's own WebKit folder, `~/Library/WebKit/<bundle identifier>/WebsiteDataStore/<identifier>`, and it outlives quitting, relaunching and updating the app.

A scripted run (`--scenario`) uses an identifier derived from its `HOME`, so a run never reads or writes a writer's store, and a relaunch with the same `HOME` finds what the first launch kept.

Settings › Editor & builds › Links › Website data has Clear Website Data, which empties the store: WebKit removes every kind of website data from it (`removeDataOfTypes:modifiedSince:`, through the same `dataStoreForIdentifier:`), whether a page has it open or not, and each panel showing a page loads it again, signed out (`clear_web_data`, `lattice-webview/src/island/web.rs`).

## Outside pages

The panel is an island, `lattice_webview::Island`, made for outside content (`Island::web`, `island/web.rs`) rather than from a bundle of Lattice's own pages:

- No bridge, IPC handler, island protocol, locale, sandbox or probe script: nothing of Lattice runs in its pages, and the host posts them nothing (`Island::deliver`).
- Only `http` and `https` load, with `about:`, `data:` and `blob:` for a page's own frames; `file:`, `javascript:` and the island protocol are refused.
- A link to any other scheme (`mailto:`, an app's own) does not open in the page.
  A notice asks the writer first, and its Open hands the link to the system's handler (`crate::opener`), as browsers ask: a page can follow such a link from a script or a frame with no click of the writer's, and WebKit's handler does not say which.
  A newer ask replaces one still showing, a page asks at most once a second, and when no app on the computer takes the link a notice says so.
- A popup (`window.open`, `target="_blank"`) is refused as a window and its address loads in the same panel, so a sign-in that opens one still signs in by its redirect; a popup that talks back to its opener cannot, since it replaced it.
- WebKit saves a download in the Downloads folder, under a name no other file there has, with the page's own cookies, so a file behind a sign-in downloads as the page sees it; a file the page made itself (a `blob:` or `data:` download) is saved the same way.
  A notice says where it went, with Show in Finder, or that it could not be saved; a page starts at most one download a second.

An outside page has no bridge, so it relays none of the app's shortcuts while it holds the keyboard; a click outside the page gives them back.

## Above and below

The panel's page is drawn as every island's is: gpui-webview places its WKWebView between GPUI's base content and its overlay surface (gpui-fast's window composition), so the app's menus, popovers, tooltips, the command palette, dialogs and toasts, all drawn deferred, stay above the page wherever they overlap it.
The bar is GPUI's, above the page's area, so its own controls need nothing more.
The page steps aside while a panel is dragged, so the drop targets under it work, and hides when its panel is not drawn (a maximized neighbour, a zoomed group), as every island does ([Webview islands](../README.md#webview-islands)).

## Platforms

macOS only.
Its persistent store is WebKit's identifier store; on Windows and Linux, Wry keeps a web view's data only in a `WebContext`'s data folder, which the islands do not carry, so there the setting, its Settings search rows and the panel are not offered, and every link goes to the default browser.
The island kind itself builds on every platform but keeps nothing there.

## In the e2e scenario

The `browser` module (`scenario/e2e/browser/`, macOS) serves its pages from a test site of its own on `127.0.0.1` (`site.rs`), started and stopped by the module, and puts a stand-in in the system's place for what the panel hands on (`opener::stand_in`).
A scratch run has no Synara runtime, so the Agent's page posts `agent:open-link` itself, as its bridge's `openLink` does.
The module checks that:

- Settings › Editor & builds offers Open links in, with the default browser chosen, and Website data, and Settings search reveals the choice;
- with the panel chosen, an Agent link opens in a Browser panel docked right of the editor and left of the PDF, kept in the layout the window saves, and a second link (the host's `openUrl`) loads in the same panel;
- a link sent to the default browser by its own menu goes there, and one sent to the panel loads there whatever the setting, and the test site sees the sign-in cookie it set;
- the page has no bridge, message handler or IPC, and the bar's Back, Forward and Reload move it;
- a `mailto:` link the page follows asks first and reaches the stand-in only once the ask's Open is answered, a download is saved in `HOME`'s Downloads with the page's sign-in and a notice says where, and a popup loads in the same panel with no window opened;
- the command palette opened over the page takes the pointer there (AppKit's own hit test, `native::hits_web_page`), its Show or hide the Browser hides the panel, the toggle shows it again on its page, and the bar's Close hides it in its place;
- a link Papers opens (`papers::model::open_link`, which goes through `browser_flow::open_link` as the window's other links do) loads in the panel and brings it back with the panel chosen, and goes to the default browser with that chosen.

Then, when the run checked the panel, `script/e2e` launches the app again with the same `HOME` (the `browser-relaunch` scenario, `relaunch.rs`), which finds the page still signed in to the test site, finds Clear Website Data through Settings search and checks it signs the page out, and deletes the run's store.
With `LATTICE_E2E_SHOTS` set, it saves the window as the screen shows it, pages included: `browser-setting.png`, `browser-docked.png`, `browser-palette-over.png` and, after the relaunch, `browser-signed-in.png`.
