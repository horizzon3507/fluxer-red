//! The files of the next message: chosen, pasted or dropped, and read before it goes.

use std::path::PathBuf;

use fluxer_red_net::Attachment;
use rune::{ClipboardContent, El, FileDialogOptions, Icon, Tx, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use super::{Compose, FIELD, problem, status};
use crate::{app::State, pictures};

/// How many files the server takes in a message.
pub const MAX: usize = 10;
/// How big a file can be on fluxer.com without a paid plan.
pub const MAX_BYTES: u64 = 25 * 1024 * 1024;

static REMOVE: Icon = Icon {
    name: "fluxer-red-remove",
    view: 16.0,
    body: r#"<path d="m4.5 4.5 7 7m0-7-7 7" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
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
                vec![(
                    "Imagens".into(),
                    ["jpg", "jpeg", "png", "webp", "gif", "avif"]
                        .map(String::from)
                        .into(),
                )]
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
        true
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

pub fn button(k: &Kit) -> El {
    IconButton::from_el(icon(&crate::glyphs::PLUS, 22.0).color(k.c.text_muted))
        .variant(IconButtonVariant::Ghost)
        .label("Anexar arquivos")
        .on_press(|_: &mut State, tx: &mut Tx| State::choose_files(tx, false))
        .build(k)
        .on_press_with(rune::Mods::SHIFT, |_: &mut State, tx: &mut Tx| {
            State::choose_files(tx, true)
        })
        .key("attach")
}

/// The files that go with the next message, and why others don't.
pub fn view(compose: &Compose, over: bool, k: &Kit) -> Option<El> {
    let mut out = col().key("attached").w_full().gap(6.0);
    let mut any = false;
    if compose.edit.is_none() && !compose.files.is_empty() {
        any = true;
        let mut chips = row()
            .key("chips")
            .w_full()
            .flex_wrap()
            .gap(6.0)
            .role("list")
            .label("Anexos");
        for (i, file) in compose.files.iter().enumerate() {
            chips = chips.child(chip(i, file, k));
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

fn chip(i: usize, file: &Attachment, k: &Kit) -> El {
    row()
        .key(format!("chip-{i}"))
        .role("listitem")
        .max_w(220.0)
        .items_center()
        .gap(6.0)
        .pl(10.0)
        .radius(k.radius.md)
        .fill(k.c.bg_deep)
        .border(1.0, k.c.border_muted)
        .child(
            text(file.name.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(pictures::bytes(file.bytes.len() as u64))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .shrink_by(0.0),
        )
        .child(
            IconButton::from_el(icon(&REMOVE, 16.0).color(k.c.text_muted))
                .variant(IconButtonVariant::Ghost)
                .label(format!("Tirar {}", file.name))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Some(compose) = s.compose()
                        && i < compose.files.len()
                    {
                        compose.files.remove(i);
                        compose.trouble = None;
                    }
                    tx.focus(FIELD, false);
                })
                .build(k)
                .key("remove"),
        )
}
