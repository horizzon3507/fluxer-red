//! The files of the next message: chosen, pasted or dropped, and read before it goes.

use std::path::PathBuf;

use fluxer_red_net::Attachment;
use rune::image::{Image, ImageLimits, SurfaceFit};
use rune::{ClipboardContent, El, FileDialogOptions, Tx, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use super::{Compose, FIELD, problem, status};
use crate::{app::State, pictures};

/// How many files the server takes in a message.
pub const MAX: usize = 10;
/// How big a file can be on fluxer.com without a paid plan.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;

static TRASH_FILL: rune::Icon = rune::Icon {
    name: "ph-trash-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M216,48H176V40a24,24,0,0,0-24-24H104A24,24,0,0,0,80,40v8H40a8,8,0,0,0,0,16h8V208a16,16,0,0,0,16,16H192a16,16,0,0,0,16-16V64h8a8,8,0,0,0,0-16ZM112,168a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Zm48,0a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Zm0-120H96V40a8,8,0,0,1,8-8h48a8,8,0,0,1,8,8Z"/></g>"#,
};

/// Why something isn't with the message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Editing,
    TooMany,
    TooBig(String),
    Unreadable(String),
    NoDialog,
}

const IMAGE_EXTENSIONS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "avif"];

impl State {
    pub(super) fn choose_files(tx: &mut Tx, images: bool) {
        let options = FileDialogOptions {
            title: if images {
                "Anexar imagens"
            } else {
                "Anexar arquivos"
            }
            .into(),
            filters: if images {
                vec![("Imagens".into(), IMAGE_EXTENSIONS.map(String::from).into())]
            } else {
                vec![]
            },
            ..Default::default()
        };
        // Another channel can be open when the answer comes.
        tx.open_files(options, |s: &mut State, answer, tx| {
            match answer {
                Ok(Some(paths)) => s.attach(&paths),
                Ok(None) => {}
                Err(error) => {
                    eprintln!("fluxer-red: can't ask for files: {error}");
                    if let Some(compose) = s.compose() {
                        compose.trouble = Some(Trouble::NoDialog);
                    }
                }
            }
            tx.focus(FIELD, false);
        });
    }

    /// Reads these files for the next message.
    pub fn attach(&mut self, paths: &[PathBuf]) {
        if !self.can_write() {
            return;
        }
        let Some(channel) = self.chat.as_ref().map(|c| c.channel.clone()) else {
            return;
        };
        let Some(compose) = self.desk.channels.get_mut(&channel) else {
            return;
        };
        let Some(room) = compose.room(paths.len()) else {
            return;
        };
        let paths = paths[..room].to_vec();
        if let Some(service) = &self.service
            && !paths.is_empty()
        {
            compose.reading += 1;
            service.read_files(channel, paths);
        }
    }

    /// Takes the files or the image of the clipboard. Returns false when it has only text.
    pub fn paste(&mut self, content: &ClipboardContent) -> bool {
        if !content.files().is_empty() {
            self.attach(content.files());
            return true;
        }
        // Some apps copy a picture of the text next to it.
        let Some(image) = content.image().filter(|_| content.text().is_empty()) else {
            return false;
        };
        if let Some(compose) = self.compose()
            && compose.room(1) == Some(1)
        {
            let name = "imagem.png".to_owned();
            if image.png().len() as u64 > MAX_BYTES {
                compose.trouble = Some(Trouble::TooBig(name));
            } else {
                compose.files.push(Attachment {
                    name,
                    bytes: image.png().into(),
                });
            }
        }
        self.refresh_previews();
        true
    }

    pub(super) fn refresh_previews(&mut self) {
        if let Some(channel) = self.chat.as_ref().map(|chat| chat.channel.clone()) {
            self.preview_files(&channel);
        }
    }

    fn preview_files(&mut self, channel: &str) {
        let (Some(service), Some(compose)) = (&self.service, self.desk.channels.get_mut(channel))
        else {
            return;
        };
        let cache = service.preview_cache();
        let pending = compose.files.iter().skip(compose.previews.len());
        compose.previews.extend(pending.map(|file| {
            let ext = extension(file);
            IMAGE_EXTENSIONS
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&ext))
                .then(|| {
                    cache.load_scaled_with_limits(
                        file.bytes.clone(),
                        184.,
                        2.,
                        ImageLimits::new()
                            .with_first_frame_only(true)
                            .with_max_source_pixels(4096 * 4096),
                    )
                })
        }));
    }

    pub fn on_files_read(
        &mut self,
        channel: &str,
        files: Vec<Attachment>,
        refused: Option<Trouble>,
    ) {
        // After signing out, there is nothing waiting for them.
        let Some(compose) = self.desk.channels.get_mut(channel) else {
            return;
        };
        if compose.reading == 0 {
            return;
        }
        compose.reading -= 1;
        let room = MAX.saturating_sub(compose.files.len());
        if files.len() > room {
            compose.trouble = Some(Trouble::TooMany);
        }
        compose.files.extend(files.into_iter().take(room));
        if refused.is_some() {
            compose.trouble = refused;
        }
        self.preview_files(channel);
    }
}

impl Compose {
    /// How many of these files fit in the message, or none at all while it edits another one.
    fn room(&mut self, count: usize) -> Option<usize> {
        self.trouble = None;
        if self.edit.is_some() {
            self.trouble = Some(Trouble::Editing);
            return None;
        }
        let room = MAX.saturating_sub(self.files.len());
        if count > room {
            self.trouble = Some(Trouble::TooMany);
        }
        Some(count.min(room))
    }
}

fn why(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Editing => "Para anexar, termine a edição.".into(),
        Trouble::TooMany => format!("Uma mensagem leva até {MAX} arquivos."),
        Trouble::TooBig(name) => {
            format!("{name} passa do limite de {} MB.", MAX_BYTES / 1024 / 1024)
        }
        Trouble::Unreadable(name) => format!("Não deu para ler {name}."),
        Trouble::NoDialog => "Não deu para abrir a escolha de arquivos.".into(),
    }
}

pub fn button(open: bool, k: &Kit) -> El {
    let mut popup_kit = k.clone();
    popup_kit.radius.md = 8.;
    rune_kit::Popover::new("attachments")
        .surface_fill(if k.dark {
            k.c.layer_02
        } else {
            rune::Color::srgb(0xfbfbfc)
        })
        .open(open)
        .trigger(
            IconButton::from_el(icon(&crate::glyphs::PLUS, 22.0).color(k.c.text_muted))
                .variant(IconButtonVariant::Ghost)
                .label("Anexar arquivos")
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.desk.attachment_menu = !s.desk.attachment_menu;
                    if s.desk.attachment_menu {
                        tx.focus("upload-file", false);
                    }
                })
                .build(k)
                .on_press_with(rune::Mods::SHIFT, |_: &mut State, tx: &mut Tx| {
                    State::choose_files(tx, true)
                })
                .key("attach"),
        )
        .build_trigger(k)
}

pub fn menu(k: &Kit, layer: &mut Vec<El>) {
    let mut popup_kit = k.clone();
    popup_kit.radius.md = 8.;
    rune_kit::Popover::new("attachments")
        .surface_fill(if k.dark {
            k.c.layer_02
        } else {
            rune::Color::srgb(0xfbfbfc)
        })
        .open(true)
        .close_on_escape(true)
        .label("Anexos")
        .placement(rune_kit::Placement::TopStart)
        .padding(0.)
        .width(208.)
        .on_close(|s: &mut State| s.desk.attachment_menu = false)
        .child(
            col().w_full().padding(6.).child(
                row()
                    .key("upload-file")
                    .role("button")
                    .label("Enviar arquivo")
                    .focusable(true)
                    .focus_ring(2., -2., k.c.border_focus)
                    .w_full()
                    .h(34.)
                    .px(8.)
                    .items_center()
                    .radius(4.)
                    .hover_fill(k.c.surface_hover)
                    .child(
                        text("Enviar arquivo")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .grow(1.),
                    )
                    .child(icon(&super::emoji::PAPERCLIP, 16.).color(k.c.text_base))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.desk.attachment_menu = false;
                        State::choose_files(tx, false);
                    }),
            ),
        )
        .build_overlay(&popup_kit, layer);
}

/// The files that go with the next message, and why others don't.
pub fn view(compose: &Compose, over: bool, show_cards: bool, k: &Kit) -> Option<El> {
    let mut out = col().key("attached").w_full().gap(6.0);
    let mut any = false;
    if compose.edit.is_none() && !compose.files.is_empty() {
        any = true;
        let mut chips = row()
            .key("chips")
            .w_full()
            .scroll_x()
            .h(if show_cards { 232. } else { 40. })
            .pt(if show_cards { 20. } else { 4. })
            .pb(if show_cards { 12. } else { 4. })
            .px(16.)
            .gap(24.)
            .radius(8.)
            .fill(k.c.layer_01)
            .role("list")
            .label("Anexos");
        for (i, file) in compose.files.iter().enumerate() {
            if !show_cards {
                chips = chips.child(
                    row()
                        .key(format!("chip-{i}"))
                        .role("listitem")
                        .label(file.name.clone())
                        .items_center()
                        .shrink_by(0.)
                        .gap(4.)
                        .child(
                            text(file.name.clone())
                                .font(k.ty.small)
                                .color(k.c.text_base)
                                .max_w(144.)
                                .truncate(),
                        )
                        .child(remove_button(i, file, k)),
                );
                continue;
            }
            chips = chips.child(chip(
                i,
                file,
                compose.previews.get(i).and_then(Option::as_ref),
                k,
            ));
        }
        out = out.child(chips);
    }
    if let Some(trouble) = &compose.trouble {
        any = true;
        out = out.child(problem(&why(trouble), k).key("attach-problem"));
    }
    let doing = if over {
        Some("Solte para anexar.")
    } else {
        (compose.reading > 0).then_some("Lendo os arquivos…")
    };
    if let Some(words) = doing {
        any = true;
        out = out.child(status(words, k).key("attach-status"));
    }
    any.then_some(out)
}

fn extension(file: &Attachment) -> String {
    std::path::Path::new(&file.name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_uppercase()
}

static FILE_TEXT_FILL: rune::Icon = rune::Icon {
    name: "ph-file-text-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,176H96a8,8,0,0,1,0-16h64a8,8,0,0,1,0,16Zm0-32H96a8,8,0,0,1,0-16h64a8,8,0,0,1,0,16Zm-8-56V44l44,44Z"/></g>"#,
};

static FILE_FILL: rune::Icon = rune::Icon {
    name: "ph-file-fill",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM152,88V44l44,44Z"/></g>"#,
};

fn chip(i: usize, file: &Attachment, preview: Option<&Image>, k: &Kit) -> El {
    let media = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center()
        .radius(4.)
        .fill(k.c.page);
    let media = if let Some(image) = preview.filter(|image| image.is_ready()) {
        media.pixels_fit(image.pixels(), SurfaceFit::Fill)
    } else {
        let glyph = match extension(file).as_str() {
            "TXT" | "MD" | "CSV" => &FILE_TEXT_FILL,
            _ => &FILE_FILL,
        };
        media.child(icon(glyph, 100.).color(k.c.border_focus))
    };
    let mut filename = k.ty.ui;
    filename.size *= 13. / 14.;
    filename.weight = 500.;
    let mut details = k.ty.small;
    details.size *= 11. / 12.;
    col()
        .key(format!("chip-{i}"))
        .role("listitem")
        .label(file.name.clone())
        .w(200.)
        .h(200.)
        .shrink_by(0.)
        .padding(8.)
        .gap(8.)
        .radius(4.)
        .fill(k.c.bg_base)
        .child(media)
        .child(
            col()
                .w_full()
                .min_h(40.)
                .px(4.)
                .gap(2.)
                .child(
                    text(file.name.clone())
                        .font(filename)
                        .color(k.c.text_base)
                        .w_full()
                        .truncate(),
                )
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(4.)
                        .child(
                            text(pictures::bytes(file.bytes.len() as u64))
                                .font(details)
                                .color(k.c.text_faint)
                                .shrink_by(0.),
                        )
                        .child(
                            row().grow(1.).min_w(0.).justify_end().child(
                                text(extension(file))
                                    .font(details)
                                    .color(k.c.border_focus)
                                    .truncate(),
                            ),
                        ),
                ),
        )
        .child(
            remove_button(i, file, k)
                .absolute(174., -8.)
                .fill(k.c.layer_01)
                .border(1., k.c.border_base)
                .radius(8.),
        )
}

fn remove_button(i: usize, file: &Attachment, k: &Kit) -> El {
    IconButton::from_el(icon(&TRASH_FILL, 18.0).color(k.c.danger.icon))
        .variant(IconButtonVariant::Ghost)
        .label(format!("Tirar {}", file.name))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(compose) = s.compose()
                && i < compose.files.len()
            {
                compose.files.remove(i);
                if i < compose.previews.len() {
                    compose.previews.remove(i);
                }
                compose.trouble = None;
            }
            tx.focus(FIELD, false);
        })
        .build(k)
        .key("remove")
}
