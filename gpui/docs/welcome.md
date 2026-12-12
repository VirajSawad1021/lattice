# The welcome screen

One of the features [the GPUI app](../README.md) has so far.

Opens without a project on the home page: over the lattice field, "Lattice" written in pointed-pen lettering about 400px wide in the ocean gradient (`welcome/lettering.rs`, from the pen's own strokes in `welcome/lettering.json`), once, over about three seconds on one eased clock that moves the pen tip every frame. A click or a key skips the writing; with Reduce Motion the page is finished at once; every visit to the page writes it again. Then the lede, New project (a menu: Blank project, Guided tutorial, Clone Git repository…, Import ZIP…) and Open folder, both in the quiet secondary look, and the three recent projects on ⌘1 to ⌘3 laid on the desk with each one's first page and venue fade in. Install LaTeX tools is in the palette and the Help menu, not here. A launch reopens the project used last, saying so here when its folder has gone; a first launch with nothing to reopen stays on this page and does not make the tutorial.

Help ▸ Replay welcome (and the palette's Replay welcome) writes the page again in a window showing it, else opens a window on it.

## The welcome writing

A new install adds under the buttons "First time? Take the guided tutorial". The first launch after an update adds an "Updated to Lattice 0.30 · See what's new" chip that opens What's new, then the recent projects on the desk; that launch reopens no project and shows no update notice. `welcome/plan.rs` decides which: a pure function over the version last run, whether this is the first launch in place of the classic app, which releases' notes carry `"welcome": true`, and whether the run is scripted. It never shows on the same version, on a downgrade or in a scripted run, and shows a release's welcome at most once: the page counts as seen only when the writing has finished and the writer leaves it (`welcome-seen-version` and `welcome-pending` in the state folder). Only the first window of a launch shows it. A patch release without the flag keeps the single update notice.

New project (⌘⇧N) creates one from any of the Tauri app's venue templates.
Under the venue, My templates lists the templates the writer saved (`welcome/local_templates.rs`), each with its version, source URL, compile root and engine under it and its files folded under Files; choosing one creates the project from it, through lattice-core's `templates::instantiate`, and choosing a built-in venue again leaves it.
Save a local template… opens a dialog over New project (`welcome/save_template.rs`) that reads a folder, a ZIP or the open project with `templates::inspect`, then asks the template's name and version (at most 300 characters each) and source URL, its compile root, engine and preview image, and which reusable files to copy; Save template waits for a name and the compile root ticked, and the template saved joins My templates, chosen.
The GPUI app keeps the templates in its own state folder (`templates/`), apart from the Tauri app's.

## In the e2e scenario

The welcome writing (`scenario/e2e/welcome.rs`): which launch owes the page (first launch, update from 0.20.14, relaunch, 0.30.0 to 0.30.1, the classic app replaced, a scripted run), the pen writing and finishing, and the page seen only after it wrote through and the writer left. `plan.rs`'s unit tests walk every launch history of up to six launches over four versions to check a version's welcome is seen at most once.

My templates (`scenario/e2e/manuscripts/local_templates.rs`): New project with no list while nothing is saved; Save a local template reading the open project, its hidden files left out and Save template held until it is named and its compile root ticked; the saved template joining My templates chosen; and a project created from it holding the compile root and no file left unticked.
With `LATTICE_E2E_SHOTS=DIR` and the `offscreen-shots` feature it saves the window at the save dialog and at New project with the template chosen.
