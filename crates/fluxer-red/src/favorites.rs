mod icons;
mod inbox;
use crate::{
    app::State,
    chat,
    panels::{self, Panel},
    session::Session,
};
use fluxer_red_net::{SavedPage, SearchHit};
use inbox::{Feed, Tab};
use rune::{El, TextEdit, Tx, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, TextArea};

#[derive(Default)]
pub struct Favorites {
    pub open: bool,
    feed: Feed,
    filter: TextEdit,
    only_files: bool,
    older: bool,
    request: u64,
    page: Option<SavedPage>,
    loading: bool,
    error: Option<&'static str>,
}

impl Favorites {
    pub fn close(&mut self) -> bool {
        let open = self.open;
        *self = Self {
            request: self.request + 1,
            feed: self.feed.reset(),
            ..Default::default()
        };
        open
    }
    pub fn receive(&mut self, request: u64, page: Option<SavedPage>) {
        if self.open && self.request == request {
            self.loading = false;
            if page.is_none() {
                self.error = Some("Não foi possível atualizar os favoritos.");
            }
            self.page = page;
        }
    }
}

impl State {
    pub fn load_favorites(
        &mut self,
        before: Option<String>,
        change: Option<(String, String, bool)>,
    ) {
        self.favorites.request += 1;
        self.favorites.page = None;
        self.favorites.error = None;
        self.favorites.open = true;
        self.favorites.feed = self.favorites.feed.reset();
        self.favorites.feed.tab = Tab::Saved;
        self.favorites.older = before.is_some();
        self.favorites.loading = true;
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.favorites(
                self.favorites.request,
                account.token.clone(),
                account.user.id.clone(),
                before,
                change,
            );
        }
    }
    fn visit_favorite(&mut self, channel: &str, id: &str, tx: &mut Tx) {
        if self
            .directory()
            .and_then(|d| chat::find_channel(d, channel))
            .is_none()
        {
            self.favorites.error = Some("O canal não está disponível.");
            return;
        }
        self.favorites.close();
        self.go_to_channel(channel, tx);
        self.reveal_chat_for_jump(tx);
        self.jump_to_message(id, tx);
    }
}

pub fn button(s: &State, k: &Kit) -> El {
    let color = if s.favorites.open {
        k.c.text_base
    } else {
        k.c.icon_base
    };
    IconButton::from_el(rune::icon(&icons::TRAY, 24.).color(color))
        .variant(IconButtonVariant::Ghost)
        .label("Caixa de entrada")
        .help("Caixa de entrada")
        .pressed(s.favorites.open)
        .on_press(|s: &mut State| s.select_tab(s.favorites.feed.tab))
        .build(k)
        .key("favorites-button")
}

pub fn overlay(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let f = &s.favorites;
    if !f.open {
        return;
    }
    let mut inbox_kit = k.clone();
    let pair = |dark, light| rune::Color::srgb(if k.dark { dark } else { light });
    inbox_kit.c.bg_base = pair(0x2a2730, 0xfbfbfc);
    inbox_kit.c.border_base = pair(0x423f48, 0xd8d9dd);
    inbox_kit.c.layer_03 = pair(0x424048, 0xe5e5e8);
    inbox_kit.c.text_muted = pair(0xc6c5cd, 0x696e7b);
    let k = &inbox_kit;
    let content = if f.feed.tab == Tab::Saved {
        saved(s, k)
    } else {
        inbox::content(s, k)
    };
    let body = row()
        .w_full()
        .h_full()
        .child(inbox::rail(s, k))
        .child(rune::col().w(1.).h_full().fill(k.c.border_base))
        .child(content.grow(1.).min_w(0.).h_full());
    Panel::Favorites.show(k, layer, "Caixa de entrada", None, body);
}

fn saved(s: &State, k: &Kit) -> El {
    let f = &s.favorites;
    let mut body = Panel::Favorites.list();
    let status = |note: &str| text(note.to_owned()).font(k.ty.ui).color(k.c.text_muted);
    if f.loading {
        body = body.child(status("Carregando…"));
    }
    if let Some(error) = f.error {
        body = body.child(status(error)).child(
            Button::new("Recarregar")
                .on_press(|s: &mut State| s.load_favorites(None, None))
                .build(k),
        );
    }
    if let Some(page) = &f.page {
        if page.entries.is_empty()
            && !f.older
            && page.before.is_none()
            && !f.only_files
            && f.filter.text.is_empty()
        {
            body = body.child(panels::notice(
                k,
                &panels::BOOKMARK,
                72.,
                "Nenhuma mensagem salva ainda",
                "Salve uma mensagem para encontrá-la aqui depois.",
            ));
            return body;
        }
        if page.entries.is_empty() && !f.only_files && f.filter.text.trim().is_empty() {
            body = body.child(status("Nenhuma mensagem disponível nesta página."));
        }
        let query = f.filter.text.trim().to_lowercase();
        let mut previous = None;
        let mut visible = false;
        for (id, hit) in &page.entries {
            if f.only_files && hit.as_ref().is_none_or(|h| h.message.files.is_empty()) {
                continue;
            }
            if !query.is_empty()
                && !hit
                    .as_ref()
                    .is_some_and(|h| crate::message::card_matches(s, &h.message, &query))
            {
                continue;
            }
            visible = true;
            let remove = (String::new(), id.clone(), false);
            let remove_button = Button::new("Remover")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| s.load_favorites(None, Some(remove.clone())))
                .build(k)
                .key(format!("remove-{id}"));
            if let Some(hit) = hit {
                if previous != Some(&hit.channel_id) {
                    if let Some(label) = panels::channel(s, k, &hit.channel_id) {
                        body = body.child(
                            row()
                                .w_full()
                                .pl(17.)
                                .pt(if previous.is_some() { 8. } else { 0. })
                                .child(label),
                        );
                    }
                    previous = Some(&hit.channel_id);
                }
                let channel = hit.channel_id.clone();
                let jump = id.clone();
                let actions = row()
                    .gap(4.)
                    .child(
                        Button::new("Ir")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                s.visit_favorite(&channel, &jump, tx)
                            })
                            .build(k)
                            .key(format!("search-jump-{id}")),
                    )
                    .child(remove_button);
                body = body.child(Panel::Favorites.card(s, k, &hit.message, actions));
            } else {
                previous = None;
                body = body.child(
                    row()
                        .w_full()
                        .items_center()
                        .child(
                            status(&format!("Mensagem indisponível · {id}"))
                                .grow(1.)
                                .min_w(0.),
                        )
                        .child(remove_button),
                );
            }
        }
        if !visible && (f.only_files || !query.is_empty()) {
            body = body.child(status("Nenhum resultado nesta página."));
        }
        let mut nav = row().w_full().justify_end().gap(6.);
        if f.older {
            nav = nav.child(
                Button::new("Mais recentes")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.load_favorites(None, None))
                    .build(k),
            );
        }
        if let Some(cursor) = page.before.clone() {
            nav = nav.child(
                Button::new("Mais antigas")
                    .on_press(move |s: &mut State| s.load_favorites(Some(cursor.clone()), None))
                    .build(k),
            );
        }
        if f.older || page.before.is_some() {
            body = body.child(nav);
        }
    }
    let filter = TextArea::new(&f.filter)
        .plain()
        .label("Buscar nos favoritos desta página")
        .placeholder("Buscar nos favoritos")
        .width(None)
        .auto_grow(1, 1)
        .on_edit(|s: &mut State| &mut s.favorites.filter)
        .build(k);
    let clip = IconButton::from_el(rune::icon(&panels::CLIP, 18.).color(if f.only_files {
        k.c.text_accent
    } else {
        k.c.text_muted
    }))
    .variant(IconButtonVariant::Ghost)
    .size_px(30., 30.)
    .pressed(f.only_files)
    .label("Somente com arquivos")
    .help("Somente com arquivos")
    .on_press(|s: &mut State| s.favorites.only_files = !s.favorites.only_files)
    .build(k)
    .key("favorites-files");
    let toolbar = row()
        .items_center()
        .radius(8.)
        .fill(k.c.layer_01)
        .px(4.)
        .child(filter.grow(1.).min_w(0.))
        .child(clip);
    rune::col()
        .child(
            row()
                .w_full()
                .min_h(56.)
                .items_center()
                .px(12.)
                .child(toolbar.grow(1.).min_w(0.)),
        )
        .child(body)
}

pub fn sample_inbox(s: &mut State, mentions: bool, empty: bool) {
    s.select_tab(if mentions { Tab::Mentions } else { Tab::Unread });
    let mut hits = vec![];
    if mentions && !empty {
        let mut message = chat::sample("904", "Até mais tarde, ");
        message.people.push(fluxer_red_net::Person {
            id: "1".into(),
            name: "Marina".into(),
            avatar: String::new(),
            mention: 0,
        });
        message.blocks[0].runs.push(fluxer_red_net::Run {
            text: String::new(),
            style: 0,
            kind: fluxer_red_net::RunKind::User,
            target: "1".into(),
        });
        hits.push(SearchHit {
            channel_id: "102".into(),
            message,
        });
    } else if !empty {
        for (channel, id, words) in [
            ("100", "904", "Novidades da semana"),
            ("106", "903", "Já conferiram a nova versão do projeto?"),
        ] {
            hits.push(SearchHit {
                channel_id: channel.into(),
                message: chat::sample(id, words),
            });
        }
    }
    s.receive_inbox(s.favorites.request, Some(hits));
}

pub fn empty_scene(s: &mut State) {
    s.favorites.open = true;
    s.favorites.page = Some(SavedPage {
        entries: vec![],
        before: None,
    });
}

pub fn sample_scene(s: &mut State) {
    s.favorites.open = true;
    s.favorites.page = Some(SavedPage {
        entries: [
            SearchHit {
                channel_id: "106".into(),
                message: chat::sample("903", "Já conferiram a nova versão do projeto?"),
            },
            SearchHit {
                channel_id: "102".into(),
                message: chat::samples()[0].clone(),
            },
        ]
        .into_iter()
        .map(|hit| (hit.message.id.clone(), Some(hit)))
        .collect(),
        before: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_survive_refresh_until_dismissal() {
        let mut state = State::new();
        state.favorites.filter.text = "projeto".into();
        state.favorites.only_files = true;
        state.load_favorites(Some("123".into()), None);
        assert_eq!(state.favorites.filter.text, "projeto");
        assert!(state.favorites.only_files);
        state.favorites.close();
        assert!(state.favorites.filter.text.is_empty());
        assert!(!state.favorites.only_files);
    }
}
