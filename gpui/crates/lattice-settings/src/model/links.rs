//! Settings › Editor & builds › Open links in (`gpui/docs/browser.md`).

use serde::Serialize;

use super::Choice;

choice!(
    /// Where a web link a writer follows goes (the Agent's, a PDF's, a
    /// preview's, the terminal's, Papers'): the default browser, as before,
    /// or the Browser panel docked in the window (macOS). An Agent link's
    /// own Open link in choice wins over it for that link.
    LinkDestination {
        External = "external",
        Panel = "panel",
    } default External
);
