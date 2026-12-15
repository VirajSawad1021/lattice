//! The Unused images… review: a 560px dialog listing every image no text
//! file mentions, each with a thumbnail, its project path and its size. The
//! images an editor saved and nobody has changed since are ticked; the rest
//! wait for the writer's tick. Confirming hands the ticked paths to the
//! shell, which checks references once more before anything moves.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement, KeyDownEvent, ObjectFit, ParentElement as _, Render, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Task, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use lattice_core::project::UnusedImage;
use lattice_i18n::t;
use lattice_ui::{
    ActiveLattice as _, Elevation, Icon, TextRole, TextRoleStyle as _,
    components::{Button, CheckState, Checkbox, LayerPlacement, ModalLayer, rise_in},
};

use crate::submission::format_size;

/// A file this large is listed without a thumbnail rather than decoded.
const THUMBNAIL_MAX_BYTES: u64 = 8 * 1024 * 1024;
const THUMBNAIL_SIDE: u32 = 96;
const THUMBNAIL_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "svg"];

type Confirm = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

enum Stage {
    Looking,
    Failed(String),
    Listed(Vec<Row>),
}

struct Row {
    image: UnusedImage,
    ticked: bool,
    thumbnail: Option<Arc<RenderImage>>,
}

struct Open {
    stage: Stage,
    confirm: Confirm,
    root: PathBuf,
}

pub struct UnusedImages {
    open: Option<Open>,
    focus: FocusHandle,
    /// Bumped per opening, so each one's dialog enters afresh and a late
    /// answer for an earlier one is dropped.
    serial: usize,
    thumbnails: Option<Task<()>>,
}

struct UnusedImagesGlobal(Entity<UnusedImages>);

impl Global for UnusedImagesGlobal {}

/// The dialog every window's shell draws; made on first use.
pub fn install(cx: &mut App) -> Entity<UnusedImages> {
    if let Some(global) = cx.try_global::<UnusedImagesGlobal>() {
        return global.0.clone();
    }
    let host = cx.new(|cx| UnusedImages {
        open: None,
        focus: cx.focus_handle(),
        serial: 0,
        thumbnails: None,
    });
    cx.set_global(UnusedImagesGlobal(host.clone()));
    host
}

impl UnusedImages {
    /// Open the dialog on "Looking…" for the project at `root`; returns the
    /// opening's serial for [`UnusedImages::listed`].
    pub fn begin(
        &mut self,
        root: PathBuf,
        confirm: impl Fn(Vec<String>, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> usize {
        self.release(cx);
        self.serial += 1;
        self.open = Some(Open {
            stage: Stage::Looking,
            confirm: Rc::new(confirm),
            root,
        });
        cx.notify();
        self.serial
    }

    /// The search for opening `serial` ended.
    pub fn listed(
        &mut self,
        serial: usize,
        found: Result<Vec<UnusedImage>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.open.as_mut().filter(|_| serial == self.serial) else {
            return;
        };
        match found {
            Err(message) => open.stage = Stage::Failed(message),
            Ok(images) => {
                let wanted: Vec<(String, u64)> = images
                    .iter()
                    .filter(|image| thumbnail_wanted(image))
                    .map(|image| (image.path.clone(), image.size))
                    .collect();
                open.stage = Stage::Listed(
                    images
                        .into_iter()
                        .map(|image| Row {
                            ticked: image.recorded,
                            image,
                            thumbnail: None,
                        })
                        .collect(),
                );
                let root = open.root.clone();
                self.thumbnails = Some(self.load_thumbnails(serial, root, wanted, cx));
            }
        }
        cx.notify();
    }

    /// Decode the thumbnails one by one off the UI thread, each appearing as
    /// it is ready.
    fn load_thumbnails(
        &self,
        serial: usize,
        root: PathBuf,
        wanted: Vec<(String, u64)>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            for (path, _) in wanted {
                let (root, file, renderer) = (root.clone(), path.clone(), renderer.clone());
                let decoded = cx
                    .background_spawn(async move { thumbnail(&root, &file, &renderer) })
                    .await;
                let Some(decoded) = decoded else { continue };
                let alive = this
                    .update(cx, |this, cx| {
                        if this.serial != serial {
                            return false;
                        }
                        if let Some(Open {
                            stage: Stage::Listed(rows),
                            ..
                        }) = &mut this.open
                            && let Some(row) = rows.iter_mut().find(|row| row.image.path == path)
                        {
                            row.thumbnail = Some(decoded);
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
        })
    }

    /// Close the dialog and give the thumbnails' textures back.
    fn release(&mut self, cx: &mut Context<Self>) {
        self.thumbnails = None;
        if let Some(Open {
            stage: Stage::Listed(rows),
            ..
        }) = self.open.take()
        {
            for thumbnail in rows.into_iter().filter_map(|row| row.thumbnail) {
                cx.drop_image(thumbnail, None);
            }
        }
        cx.notify();
    }

    fn toggle(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        if let Some(Open {
            stage: Stage::Listed(rows),
            ..
        }) = &mut self.open
            && let Some(row) = rows.get_mut(index)
        {
            row.ticked = on;
            cx.notify();
        }
    }

    fn tick_all(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(Open {
            stage: Stage::Listed(rows),
            ..
        }) = &mut self.open
        {
            rows.iter_mut().for_each(|row| row.ticked = on);
            cx.notify();
        }
    }

    fn ticked(&self) -> Vec<String> {
        match &self.open {
            Some(Open {
                stage: Stage::Listed(rows),
                ..
            }) => rows
                .iter()
                .filter(|row| row.ticked)
                .map(|row| row.image.path.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    fn confirm(&mut self, serial: usize, window: &mut Window, cx: &mut Context<Self>) {
        if serial != self.serial {
            return;
        }
        let paths = self.ticked();
        let Some(confirm) = self.open.as_ref().map(|open| open.confirm.clone()) else {
            return;
        };
        self.release(cx);
        if !paths.is_empty() {
            confirm(paths, window, cx);
        }
    }

    fn cancel(&mut self, serial: usize, cx: &mut Context<Self>) {
        if serial == self.serial {
            self.release(cx);
        }
    }
}

fn thumbnail_wanted(image: &UnusedImage) -> bool {
    let extension = image
        .path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase())
        .unwrap_or_default();
    THUMBNAIL_EXTENSIONS.contains(&extension.as_str()) && image.size <= THUMBNAIL_MAX_BYTES
}

/// A small BGRA texture of the image at `relative`, or `None` for a file that
/// does not decode.
fn thumbnail(
    root: &std::path::Path,
    relative: &str,
    renderer: &gpui::SvgRenderer,
) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(root.join(relative)).ok()?;
    if relative.to_lowercase().ends_with(".svg") {
        return renderer.render_single_frame(&bytes, 1.).ok();
    }
    let small = image::load_from_memory(&bytes)
        .ok()?
        .thumbnail(THUMBNAIL_SIDE, THUMBNAIL_SIDE);
    let mut rgba = small.into_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![
        image::Frame::new(rgba)
    ])))
}

impl Render for UnusedImages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else {
            return div().into_any_element();
        };
        let palette = cx.palette().clone();
        let serial = self.serial;
        let editor = cx.lattice().fonts.editor.clone();

        let (body, count): (gpui::AnyElement, usize) = match &open.stage {
            Stage::Looking => (note(t!("Looking for unused images…"), cx), 0),
            Stage::Failed(message) => (
                note(
                    t!(
                        "Could not look for unused images: {message}",
                        message = message
                    ),
                    cx,
                ),
                0,
            ),
            Stage::Listed(rows) if rows.is_empty() => (
                note(
                    t!("Every image in this project is mentioned by a text file."),
                    cx,
                ),
                0,
            ),
            Stage::Listed(rows) => {
                let list = rows.iter().enumerate().map(|(index, row)| {
                    let thumb = div()
                        .flex_none()
                        .size(px(40.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .bg(palette.window)
                        .border_1()
                        .border_color(palette.line)
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|this| match &row.thumbnail {
                            Some(image) => this.child(
                                img(gpui::ImageSource::Render(image.clone()))
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                            None => {
                                this.child(Icon::IMAGE.element(px(16.), palette.text_secondary))
                            }
                        });
                    let detail = if row.image.recorded {
                        t!(
                            "{size} · pasted in the editor",
                            size = format_size(row.image.size)
                        )
                    } else {
                        format_size(row.image.size)
                    };
                    div()
                        .id(("unused-image-row", index))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(6.))
                        .child(
                            Checkbox::new(
                                ("unused-image-tick", index),
                                if row.ticked {
                                    CheckState::On
                                } else {
                                    CheckState::Off
                                },
                            )
                            .on_toggle(cx.listener(
                                move |this, on: &bool, _, cx| this.toggle(index, *on, cx),
                            )),
                        )
                        .child(thumb)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .font_family(editor.clone())
                                        .text_role(TextRole::BodyCompact, cx)
                                        .text_color(palette.text)
                                        .child(row.image.path.clone()),
                                )
                                .child(
                                    div()
                                        .text_role(TextRole::Caption, cx)
                                        .text_color(palette.text_secondary)
                                        .child(detail),
                                ),
                        )
                });
                let ticked = rows.iter().filter(|row| row.ticked).count();
                (
                    div()
                        .id("unused-images-scroll")
                        .max_h(px(340.))
                        .overflow_y_scroll()
                        .children(list)
                        .into_any_element(),
                    ticked,
                )
            }
        };
        let listed = matches!(&open.stage, Stage::Listed(rows) if !rows.is_empty());
        let all_ticked =
            matches!(&open.stage, Stage::Listed(rows) if rows.iter().all(|row| row.ticked));

        let mut footer = div().flex().items_center().gap(px(8.)).pt(px(16.));
        if listed {
            footer = footer.child(
                Button::new(
                    ("unused-images-all", serial),
                    if all_ticked {
                        t!("Select none")
                    } else {
                        t!("Select all")
                    },
                )
                .ghost()
                .on_click(cx.listener(move |this, _, _, cx| this.tick_all(!all_ticked, cx))),
            );
        }
        footer = footer.child(div().flex_1()).child(
            Button::new(
                ("unused-images-cancel", serial),
                if listed { t!("Cancel") } else { t!("Close") },
            )
            .ghost()
            .on_click(ModalLayer::closing(
                ("unused-images", serial),
                cx,
                move |this, _, cx| this.cancel(serial, cx),
            )),
        );
        if listed {
            footer = footer.child(
                Button::new(
                    ("unused-images-move", serial),
                    t!("Move {count} to Trash", count = count),
                )
                .primary()
                .disabled(count == 0)
                .on_click(ModalLayer::closing(
                    ("unused-images", serial),
                    cx,
                    move |this, window, cx| this.confirm(serial, window, cx),
                )),
            );
        }

        let card = div()
            .w(px(560.).min(window.viewport_size().width - px(40.)))
            .flex()
            .flex_col()
            .pt(px(20.))
            .px(px(20.))
            .pb(px(16.))
            .rounded(px(14.))
            .bg(palette.raised)
            .shadow(Elevation::Dialog.shadows(&palette))
            .child(
                div()
                    .text_role(TextRole::Title, cx)
                    .text_color(palette.text)
                    .mb(px(4.))
                    .child(t!("Unused images")),
            )
            .child(
                div()
                    .text_role(TextRole::Body, cx)
                    .text_color(palette.text_secondary)
                    .mb(px(12.))
                    .child(t!(
                        "No text file in this project mentions these images. Ticked ones move to the Trash, where you can take them back."
                    )),
            )
            .child(body)
            .child(footer);
        let keys = div()
            .id(("unused-images-keys", serial))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                // Enter never confirms a removal; only the button does.
                if event.keystroke.key == "enter" {
                    cx.stop_propagation();
                }
            }))
            .child(rise_in(("unused-images-rise", serial), card));
        let view = cx.entity().downgrade();
        ModalLayer::new(
            ("unused-images", serial),
            LayerPlacement::UpperThird,
            keys,
            move |_, cx| {
                view.update(cx, |this, cx| this.cancel(serial, cx)).ok();
            },
        )
        .initial_focus(self.focus.clone())
        .into_any_element()
    }
}

fn note(text: impl Into<SharedString>, cx: &mut Context<UnusedImages>) -> gpui::AnyElement {
    let palette = cx.palette().clone();
    div()
        .py(px(24.))
        .text_role(TextRole::Body, cx)
        .text_color(palette.text_secondary)
        .child(text.into())
        .into_any_element()
}
