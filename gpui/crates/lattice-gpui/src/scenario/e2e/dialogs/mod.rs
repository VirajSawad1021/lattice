//! Every dialog and sheet on the keyboard and the pointer: Tab and Escape
//! stay inside whichever modal surface is open (`focus_trap.rs`), the
//! confirmation dialog takes clicks and Return where it is drawn
//! (`confirm_clicks.rs`), and the import conflict dialog's exit and Reduce
//! Motion answer (`overlay_exits.rs`). Previously three modules of their own.

use super::registry::{After, Module};

mod confirm_clicks;
mod focus_trap;
mod overlay_exits;

/// This file's registration as the e2e module `dialogs` (`registry.rs`).
pub(super) const MODULE: Module = Module {
    after: After::Build,
    rank: 96,
    needs: &[],
    setup: false,
    covers: &[
        "gpui/crates/lattice-ui/src/components/focus_trap.rs",
        "gpui/crates/lattice-ui/src/components/sheet.rs",
        "gpui/patches/gpui-base/src/focus_trap.rs",
        "gpui/patches/gpui-base/src/root.rs",
        "gpui/crates/lattice-gpui/src/search/sheet.rs",
        "gpui/crates/lattice-gpui/src/shell/palette.rs",
        "gpui/crates/lattice-gpui/src/shell/shortcut_sheet.rs",
        "gpui/crates/lattice-gpui/src/search/quick_open.rs",
        "gpui/crates/lattice-gpui/src/welcome/",
        "gpui/crates/lattice-gpui/src/confirm.rs",
        "gpui/crates/lattice-gpui/src/overleaf/remote_deletes.rs",
        "gpui/crates/lattice-gpui/src/shell/layers.rs",
        "gpui/crates/lattice-gpui/src/shell/render.rs",
        "gpui/crates/lattice-ui/src/components/overlays.rs",
        "gpui/crates/lattice-ui/src/components/popover.rs",
        "gpui/patches/gpui-base/",
    ],
    run: |run, cx, steps, fixture| {
        Box::pin(async move {
            run.focus_trap_checks(cx, steps, fixture).await?;
            run.confirm_clicks(cx, steps, fixture).await?;
            run.overlay_exits(cx, steps, fixture).await
        })
    },
};
