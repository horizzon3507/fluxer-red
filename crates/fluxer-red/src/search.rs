use crate::{
    app::State,
    chat, glyphs,
    panels::{self, Panel},
    session::Session,
};
use fluxer_red_net::{SearchHit, SearchOutcome, SearchPage, SearchQuery, SearchScope, SearchSort};
use rune::{El, TextEdit, Tx, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextArea};

pub const WIDTH: f32 = 420.;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Scope,
    Sort,
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    input: TextEdit,
    menu: Option<Menu>,
    scope: Option<SearchScope>,
    sort: SearchSort,
    pub request: u64,
    status: Option<Result<SearchOutcome, &'static str>>,
}

pub fn highlights(words: &str, term: &str, k: &Kit) -> Vec<rune::TextHighlight> {
    if term.is_empty() {
        return vec![];
    }
    let color = rune::Color::srgb(0xffcf40).alpha(if k.dark { 0.35 } else { 0.55 });
    let query = term.to_lowercase();
    let mut folded = String::new();
    let mut offsets = Vec::new();
    for (offset, ch) in words.char_indices() {
        folded.extend(ch.to_lowercase());
        offsets.resize(folded.len(), offset);
    }
    offsets.push(words.len());
    folded
        .match_indices(&query)
        .map(|(i, m)| rune::TextHighlight::new(offsets[i]..offsets[i + m.len()], color))
        .collect()
}

impl Search {
    pub fn term(&self) -> &str {
        self.input.text.trim()
    }

    pub fn close(&mut self) -> bool {
        let open = self.open;
        *self = Self {
            request: self.request + 1,
            ..Default::default()
        };
        open
    }
    pub fn receive(&mut self, request: u64, result: Option<SearchOutcome>) {
        if self.open && self.request == request {
            self.status = Some(result.ok_or("Não foi possível buscar. Tente de novo."));
        }
    }
}

impl State {
    fn search_page(&mut self, page: u32) {
        let Some(chat) = &self.chat else { return };
        let input = self.search.input.text.trim();
        self.search.request += 1;
        if input.is_empty() {
            self.search.status = None;
            return;
        }
        let mut query = SearchQuery::new(
            input,
            self.search
                .scope
                .clone()
                .unwrap_or_else(|| SearchScope::Channel(chat.channel.clone())),
        );
        query.sort = self.search.sort;
        query.page = page;
        query.hits_per_page = 4;
        self.search.status = Some(Err("Buscando…"));
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.search(
                self.search.request,
                account.token.clone(),
                account.user.id.clone(),
                query,
            );
        }
    }
}

pub fn button(s: &State, wide: bool, k: &Kit) -> El {
    // The active field occupies this slot but belongs to the results' focus scope.
    if s.search.open {
        return row().w(if wide { 244. } else { 32. }).h(38.);
    }
    let open = |s: &mut State, _: &mut Tx| s.search.open = true;
    if wide {
        rune::row()
            .w(244.)
            .h(38.)
            .px(10.)
            .gap(8.)
            .items_center()
            .radius(12.)
            .fill(k.c.layer_01)
            .border(1., k.c.border_base)
            .role("button")
            .label("Pesquisar mensagens")
            .focusable(true)
            .focus_ring(2., 0., k.c.border_focus)
            .on_press(open)
            .child(rune::icon(&crate::glyphs::MAGNIFYING_GLASS, 18.).color(k.c.text_faint))
            .child(
                rune::text("Pesquisar mensagens")
                    .font(k.ty.ui)
                    .color(k.c.text_faint)
                    .truncate(),
            )
    } else {
        crate::glyphs::button(&crate::glyphs::MAGNIFYING_GLASS, "Pesquisar mensagens", k)
            .on_press(open)
            .build(k)
    }
    .key("search-button")
}

fn page_button(k: &Kit, label: &'static str, page: u32) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, _: &mut Tx| s.search_page(page))
        .build(k)
}

pub fn overlay(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if !s.search.open {
        return;
    }
    let toolbar = controls(&s.search, k);
    let mut title = "Buscar neste canal".to_owned();
    let mut list = Panel::Search.list();
    if let Some(menu) = s.search.menu {
        list = list.child(options(s, k, menu));
    }
    let note = match &s.search.status {
        None => "",
        Some(Err(note)) => note,
        Some(Ok(SearchOutcome::Indexing)) => "Canal em indexação. Tente de novo em instantes.",
        Some(Ok(SearchOutcome::Ready(page))) if page.hits.is_empty() => "Nenhum resultado.",
        Some(Ok(SearchOutcome::Ready(page))) => {
            title = match page.total {
                1 => "1 resultado".into(),
                n => format!("{n} resultados"),
            };
            let mut previous = None;
            for hit in &page.hits {
                let id = hit.message.id.clone();
                let channel = hit.channel_id.clone();
                if previous != Some(&hit.channel_id)
                    && let Some(label) = panels::channel(s, k, &channel)
                {
                    list = list.child(row().pl(8.).child(label));
                }

                previous = Some(&hit.channel_id);
                list = list.child(
                    Panel::Search.card(
                        s,
                        k,
                        &hit.message,
                        row().child(
                            Button::new("Ir")
                                .variant(ButtonVariant::Ghost)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    if s.chat.as_ref().is_none_or(|c| c.channel != channel) {
                                        if s.directory()
                                            .and_then(|d| chat::find_channel(d, &channel))
                                            .is_none()
                                        {
                                            s.search.status =
                                                Some(Err("O canal não está disponível."));
                                            return;
                                        }
                                        s.go_to_channel(&channel, tx);
                                    }
                                    s.search.close();
                                    s.reveal_chat_for_jump(tx);
                                    s.jump_to_message(&id, tx)
                                })
                                .build(k)
                                .key(format!("search-jump-{}", hit.message.id)),
                        ),
                    ),
                );
            }
            let mut nav = row().w_full().items_center().child(
                text(format!("Página {}", page.page))
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .grow(1.),
            );
            if page.page > 1 {
                nav = nav.child(page_button(k, "Anterior", page.page - 1));
            }
            if page.page < 400 && u64::from(page.page) * u64::from(page.hits_per_page) < page.total
            {
                nav = nav.child(page_button(k, "Próxima", page.page + 1));
            }
            if page.page > 1 || page.total > u64::from(page.hits_per_page) {
                list = list.child(nav);
            }
            ""
        }
    };
    if !note.is_empty() {
        list = list.items_center().justify_center().child(
            text(note.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    let panel = Panel::Search.surface(k, &title, Some(toolbar), list);
    let field = TextArea::new(&s.search.input)
        .label("Pesquisar mensagens")
        .placeholder("Pesquisar mensagens")
        .plain()
        .width(None)
        .auto_grow(1, 1)
        .on_edit(|s: &mut State| &mut s.search.input)
        .on_change(|s: &mut State, _| {
            s.search.request += 1;
            s.search.menu = None;
            s.search.status = None;
        })
        .on_submit(|s: &mut State, _| s.search_page(1))
        .build(k)
        .key("search-input");
    let clear = (!s.search.input.text.is_empty()).then(|| {
        IconButton::from_el(text("×").color(k.c.text_muted).font(k.ty.body))
            .size_px(22., 22.)
            .label("Limpar pesquisa")
            .help("Limpar pesquisa")
            .variant(rune_kit::IconButtonVariant::Ghost)
            .on_press(|s: &mut State| {
                s.search.input = TextEdit::default();
                s.search_page(1);
                s.search.menu = None;
            })
            .build(k)
            .key("search-clear")
    });
    let header = row()
        .w_full()
        .h(48.)
        .shrink_by(0.)
        .justify_end()
        .items_center()
        .pr(12.)
        .child(
            row()
                .w(244.)
                .h(38.)
                .px(10.)
                .items_center()
                .radius(12.)
                .fill(k.c.layer_01)
                .border(1., k.c.border_base)
                .child(rune::icon(&glyphs::MAGNIFYING_GLASS, 18.).color(k.c.text_faint))
                .child(field.grow(1.).min_w(0.))
                .children(clear),
        );
    layer.push(
        row()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .pl(32.)
            .justify_end()
            .child(
                rune::col()
                    .w_full()
                    .max_w(WIDTH)
                    .h_full()
                    .key("search-scope")
                    .modal(true, |s: &mut State| {
                        s.search.close();
                        s.mark_read();
                    })
                    .child(header)
                    .child(panel.grow(1.).min_h(0.)),
            ),
    );
}

fn controls(search: &Search, k: &Kit) -> El {
    let button = |menu: Menu, icon: &'static rune::Icon, label: &'static str| {
        IconButton::from_el(rune::icon(icon, 18.).color(k.c.text_base))
            .size_px(30., 30.)
            .label(label)
            .help(label)
            .expanded(search.menu == Some(menu))
            .on_press(move |s: &mut State| {
                s.search.menu = (s.search.menu != Some(menu)).then_some(menu)
            })
            .build(k)
            .fill(if k.dark {
                k.c.layer_03
            } else {
                rune::Color::WHITE
            })
            .radius(6.)
    };
    let scope = match search.scope {
        None => &panels::HASH,
        Some(SearchScope::Community(_)) => &glyphs::USERS,
        Some(SearchScope::Direct) => &glyphs::CHAT_CIRCLE,
        _ => &glyphs::MAGNIFYING_GLASS,
    };
    let sort = match search.sort {
        SearchSort::Newest => &panels::NEWEST,
        SearchSort::Oldest => &panels::OLDEST,
        SearchSort::Relevant => &panels::RELEVANT,
    };
    row()
        .justify_end()
        .gap(8.)
        .child(button(Menu::Scope, scope, "Onde buscar").key("search-location"))
        .child(button(Menu::Sort, sort, "Ordenar").key("search-sort"))
}

fn options(s: &State, k: &Kit, menu: Menu) -> El {
    let mut list = rune::col()
        .w_full()
        .fill(k.c.bg_base)
        .padding(4.)
        .radius(8.);
    match menu {
        Menu::Scope => {
            let mut scopes = vec![("Neste canal", None)];
            if let Some(c) = s.directory().and_then(|d| s.home.community(d)) {
                scopes.push((
                    "Nesta comunidade",
                    Some(SearchScope::Community(c.id.clone())),
                ));
            }
            scopes.extend([
                ("Mensagens diretas", Some(SearchScope::Direct)),
                ("Em todo lugar", Some(SearchScope::All)),
            ]);
            for (label, scope) in scopes {
                list = list.child(
                    Button::new(label)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            s.search.scope = scope.clone();
                            s.search.menu = None;
                            s.search_page(1);
                        })
                        .build(k),
                );
            }
        }
        Menu::Sort => {
            for (label, sort) in [
                ("Mais recentes", SearchSort::Newest),
                ("Mais antigas", SearchSort::Oldest),
                ("Mais relevantes", SearchSort::Relevant),
            ] {
                list = list.child(
                    Button::new(label)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            s.search.sort = sort;
                            s.search.menu = None;
                            s.search_page(1);
                        })
                        .build(k),
                );
            }
        }
    }
    list
}

pub fn sample_results() -> SearchOutcome {
    let hits = [
        ("15", "A prévia do projeto já está disponível."),
        ("12", "Vamos revisar o projeto amanhã?"),
    ]
    .into_iter()
    .map(|(id, words)| SearchHit {
        channel_id: "102".into(),
        message: chat::sample(id, words),
    })
    .collect();
    SearchOutcome::Ready(SearchPage {
        hits,
        total: 2,
        page: 1,
        hits_per_page: 4,
    })
}

pub fn sample_scene(s: &mut State) {
    let results = sample_results();
    if let SearchOutcome::Ready(page) = &results {
        s.chat = Some(crate::app::sample_chat(
            page.hits
                .iter()
                .rev()
                .map(|hit| hit.message.clone())
                .collect(),
        ));
    }
    s.search.open = true;
    s.search.input = TextEdit::new("projeto");
    s.search.receive(s.search.request, Some(results));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clearing_search_keeps_the_header_open_and_drops_results() {
        let spec = crate::app::spec();
        let (_, set) = spec
            .scenes
            .iter()
            .find(|(name, _)| *name == "chat-search")
            .unwrap();
        let mut state = State::new();
        set(&mut state);
        let mut rt = rune::Runtime::new(state, spec.view, (1080., 720.), rune::Env::new(true, 1.));
        rt.frame(0.);
        let (x, y) = rt.find("search-clear").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert!(rt.state.search.open);
        assert!(rt.state.search.term().is_empty());
        assert!(rt.state.search.status.is_none());
    }
}
