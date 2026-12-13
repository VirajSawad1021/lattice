# Not yet

What the Tauri app has that the GPUI app does not port yet, one item per line.
A feature that lands deletes its own line (only that line, so features landing side by side merge cleanly), and a gap found adds one.

- [ ] Settings: App updates' automatic installs ("Install automatically"); the GPUI app has Beta updates and Check for updates.
- [ ] Agent: the review sheet for the Agent's own `.bib` changes (`src/agent/agent-bib-review-sheet.tsx`) and settling a turn a quit cut short when the project opens; only a platform where the Agent runs without the bibliography sandbox needs them, and macOS always has it.
