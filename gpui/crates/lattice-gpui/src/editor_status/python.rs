//! The status bar's Python item: the interpreter the language server reads
//! packages from ("Python 3.12 · .venv"), which a click lists and changes.
//! When the server's tool is not installed it says so instead, and a click
//! offers the same install as the paper tools.

use gpui::{
    Anchor as Corner, AnyElement, App, IntoElement as _, ParentElement as _, Styled as _,
    WeakEntity, anchored, deferred, div, px,
};
use lattice_editor::lsp::host::Status;
use lattice_i18n::t;
use lattice_ui::components::StatusItem;

use crate::editor_panel::EditorPanel;

/// The item for a Python file's status bar, with its list when open.
pub(super) fn item(panel: &EditorPanel, weak: WeakEntity<EditorPanel>, cx: &App) -> AnyElement {
    let python = panel.project().read(cx).python().clone();
    let status = python.read(cx).host().read(cx).status();
    let current = python.read(cx).current().cloned();
    let (text, tooltip) = match (&status, &current) {
        (Status::Missing(_), _) => (
            t!("Set up Python tools").to_string(),
            t!("Install the tool that runs the Python language server").to_string(),
        ),
        (Status::Failed(message), _) => (t!("Python help is off").to_string(), message.clone()),
        (_, Some(env)) => (env.label(), env.python.to_string_lossy().into_owned()),
        (_, None) => (
            t!("Python · no environment").to_string(),
            t!("No Python environment was found for this project").to_string(),
        ),
    };
    let open = panel.python_menu_open().cloned();
    let base = StatusItem::new("python-environment")
        .tooltip(tooltip)
        .child(text)
        .on_click({
            let weak = weak.clone();
            let (missing, failed) = (
                matches!(status, Status::Missing(_)),
                matches!(status, Status::Failed(_)),
            );
            let python = python.clone();
            move |_, window, cx| {
                if missing {
                    crate::shell::papers::offer_paper_tools_for_python(cx);
                } else if failed {
                    python.update(cx, |python, cx| python.retry(cx));
                } else {
                    weak.update(cx, |panel, cx| panel.toggle_python_menu(window, cx))
                        .ok();
                }
            }
        });
    let mut holder = div().relative().child(base);
    if let Some(menu) = open {
        holder = holder.child(deferred(
            anchored()
                .anchor(Corner::BottomLeft)
                .child(div().mb(px(6.)).child(menu)),
        ));
    }
    holder.into_any_element()
}
