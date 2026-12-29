//! The star is a virtual community. Chat, people and notifications still use
//! the channel's actual community, without changing its last selected row.
use super::*;
use crate::session::Session;
use fluxer_red_net::{FavoriteCategory, FavoriteChannel, FavoriteChannels, FavoriteEdit, NetError};
use rune::{Color, TextEdit, icon};
use rune_kit::{
    Button, ButtonVariant, Checkbox, Dialog, Menu, MenuItem, Select, SelectAppearance,
    SelectOption, SelectState, TextArea,
};
use std::collections::VecDeque;

const NAME: &str = "Canais favoritos";
const HIDE: &str = "Ocultar Canais favoritos";

#[derive(Default)]
pub struct Stars {
    pub active: bool,
    pub(super) selected: Option<String>,
    list: FavoriteChannels,
    pending: VecDeque<FavoriteEdit>,
    busy: bool,
    writing: bool,
    confirmed: FavoriteChannels,
    refresh: bool,
    failed: bool,
    header: bool,
    menu: Option<(String, f32, f32)>,
    picker: Option<Picker>,
    category: Option<TextEdit>,
    confirm_hide: bool,
}

#[derive(Default)]
struct Picker {
    parent: Option<String>,
    guild: String,
    select: SelectState,
    input: TextEdit,
    hide_muted: bool,
}

impl Stars {
    pub fn take_unsent(&mut self) -> VecDeque<FavoriteEdit> {
        let mut pending = std::mem::take(&mut self.pending);
        if self.busy && self.writing {
            pending.pop_front();
        }
        pending
    }

    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }

    fn action_label(&self, id: &str) -> &'static str {
        if self.contains(id) {
            "Remover dos Canais favoritos"
        } else {
            "Adicionar aos Canais favoritos"
        }
    }

    fn contains(&self, id: &str) -> bool {
        self.list.channels.iter().any(|ch| ch.id == id)
    }
}

impl State {
    pub fn set_favorites_hidden(&mut self, hidden: bool, tx: &mut Tx) {
        self.change_prefs(|p| p.hide_favorites = hidden, tx);
        self.home.stars.confirm_hide = false;
        if hidden && self.home.stars.active {
            self.home.go_to(None);
            self.follow_home(tx);
        }
    }

    pub fn refresh_favorite_channels(&mut self) {
        self.home.stars.refresh = true;
        self.send_favorites();
    }

    fn send_favorites(&mut self) {
        let (
            Some(service),
            Session::SignedIn {
                attempt, account, ..
            },
        ) = (&mut self.service, &self.session)
        else {
            return;
        };
        let stars = &mut self.home.stars;
        if stars.busy || (stars.pending.is_empty() && !stars.refresh) {
            return;
        }
        stars.busy = true;
        stars.refresh = false;
        stars.writing = !stars.pending.is_empty();
        service.favorite_channels(
            *attempt,
            account.token.clone(),
            stars.pending.front().cloned(),
        );
    }

    pub fn received_favorite_channels(
        &mut self,
        result: Result<FavoriteChannels, NetError>,
        tx: &mut Tx,
    ) {
        let stars = &mut self.home.stars;
        stars.busy = false;
        if stars.writing {
            stars.pending.pop_front();
        }
        stars.failed = result.is_err();
        if let Ok(list) = result {
            stars.confirmed = list;
        }
        stars.list.clone_from(&stars.confirmed);
        for edit in &stars.pending {
            stars.list.apply(edit);
        }
        self.follow_home(tx);
        self.send_favorites();
    }

    fn change_favorite(&mut self, edit: FavoriteEdit, tx: &mut Tx) {
        let stars = &mut self.home.stars;
        stars.list.apply(&edit);
        if self.service.is_some() {
            stars.pending.push_back(edit);
            self.send_favorites();
        }
        self.follow_home(tx);
    }

    fn toggle_channel(&mut self, id: &str, parent: Option<String>, tx: &mut Tx) {
        let Some((place, ch)) = self.directory().and_then(|d| chat::find_channel(d, id)) else {
            return;
        };
        let edit = if self.home.stars.contains(id) {
            FavoriteEdit::Remove(id.into())
        } else {
            if !eligible(ch) {
                return;
            }
            FavoriteEdit::Add(FavoriteChannel {
                id: id.into(),
                guild: place.unwrap_or("@me").into(),
                parent,
                ..Default::default()
            })
        };
        self.change_favorite(edit, tx);
    }

    fn visible_favorite<'a>(&self, d: &'a Directory, fav: &FavoriteChannel) -> Option<&'a Channel> {
        let (place, ch) = chat::find_channel(d, &fav.id)?;
        (place.unwrap_or("@me") == fav.guild
            && !(self.home.stars.list.hide_muted && self.is_muted(place.unwrap_or(""), ch)))
        .then_some(ch)
    }

    pub fn reconcile_stars(&mut self) {
        let stars = &self.home.stars;
        if !stars.active {
            return;
        }
        let Some(d) = self.directory() else { return };
        let mut available = stars.list.channels.iter().filter(|f| {
            self.visible_favorite(d, f)
                .is_some_and(|ch| ch.kind != LINK)
        });
        let preferred = available
            .clone()
            .find(|f| Some(&f.id) == stars.selected.as_ref());
        self.home.stars.selected = preferred.or_else(|| available.next()).map(|f| f.id.clone());
    }

    fn open_stars(&mut self, tx: &mut Tx) {
        self.social.friends_open = false;
        self.home.members_open = false;
        self.home.exploring = false;
        self.home.stars.active = true;
        self.follow_home(tx);
        if self.home.stars.failed {
            self.refresh_favorite_channels();
        }
    }

    fn pick_favorite(&mut self, parent: Option<String>) {
        self.home.stars.header = false;
        self.home.stars.picker = Some(Picker {
            parent,
            ..Default::default()
        });
    }
}

fn eligible(ch: &Channel) -> bool {
    !matches!(ch.kind, CATEGORY | NOTES | 10..=12)
}

pub fn sample(s: &mut State) {
    let stars = &mut s.home.stars;
    stars.active = true;
    stars.selected = Some("102".into());
    stars.list.channels.push(FavoriteChannel {
        id: "102".into(),
        guild: "10".into(),
        ..Default::default()
    });
}

pub(super) fn button(active: bool, k: &Kit) -> El {
    let accent = Color::srgb(0x413cdd);
    col()
        .key("rail-favorites")
        .w(TILE)
        .h(TILE)
        .shrink_by(0.)
        .center()
        .radius(if active { 13. } else { TILE / 2. })
        .fill(if active { accent } else { k.c.layer_02 })
        .hover_fill(accent)
        .role("listitem")
        .label(NAME)
        .help(NAME)
        .a11y_selected(active)
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .on_press(State::open_stars)
        .children(active.then(|| {
            row()
                .w(8.)
                .h(40.)
                .radius(4.)
                .absolute(-18., 2.)
                .fill(k.c.text_base)
                .a11y_hidden()
        }))
        .child(icon(&glyphs::STAR, 28.).color(if active { k.c.white } else { k.c.text_base }))
}

pub(super) fn header_button(s: &State, ch: &Channel, k: &Kit) -> Option<El> {
    if s.prefs.now.hide_favorites || !eligible(ch) {
        return None;
    }
    let id = ch.id.clone();
    let stars = &s.home.stars;
    let (glyph, key) = if stars.contains(&id) {
        (&glyphs::STAR, "unstar-channel")
    } else {
        (&glyphs::STAR_OUTLINE, "star-channel")
    };
    Some(
        glyphs::button(glyph, stars.action_label(&id), k)
            .build(k)
            .key(key)
            .on_press(move |s: &mut State, tx: &mut Tx| s.toggle_channel(&id, None, tx)),
    )
}

pub(super) fn with_menu(item: El, ch: &Channel, place: String, hidden: bool) -> El {
    let id = ch.id.clone();
    if hidden || !eligible(ch) {
        return item.on_secondary_press(move |s: &mut State, _, _| {
            s.open_loudness(&place, Some(id.clone()))
        });
    }
    item.on_secondary_press(move |s: &mut State, p, _| {
        s.home.stars.menu = Some((id.clone(), p.x, p.y));
    })
}

pub(super) fn sidebar(s: &State, d: &Directory, k: &Kit, header_height: f32) -> El {
    let stars = &s.home.stars;
    let header = row()
        .w_full()
        .h(header_height)
        .items_center()
        .px(16.)
        .gap(8.)
        .border_sides([0., 0., 1., 0.], k.c.border_muted)
        .label("Abrir menu dos Canais favoritos")
        .role("button")
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .on_press(|s: &mut State, _: &mut Tx| s.home.stars.header ^= true)
        .on_secondary_press(|s: &mut State, _, _| s.home.stars.header = true)
        .child(icon(&glyphs::STAR, 16.).color(k.c.text_base))
        .child(
            text(NAME)
                .font(k.ty.body_medium)
                .color(k.c.text_base)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(icon(&glyphs::CARET_DOWN, 16.).color(k.c.text_base));
    let header = Menu::new("stars-header")
        .open(stars.header)
        .trigger(header)
        .build_trigger(k);
    let mut list = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .padding(8.)
        .gap(2.)
        .focus_group()
        .role("list")
        .label(NAME);
    let mut count = 0;
    for category in std::iter::once(None).chain(stars.list.categories.iter().map(Some)) {
        let mut collapsed = false;
        if let Some(cat) = category {
            let id = cat.id.clone();
            let parent = id.clone();
            collapsed = stars.list.collapsed.contains(&id);
            list = list.child(
                row()
                    .w_full()
                    .h(32.)
                    .items_center()
                    .child(
                        row()
                            .grow(1.)
                            .min_w(0.)
                            .items_center()
                            .focusable(true)
                            .role("button")
                            .label(cat.name.clone())
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                s.change_favorite(
                                    FavoriteEdit::Collapse(id.clone(), !collapsed),
                                    tx,
                                )
                            })
                            .child(
                                icon(
                                    if collapsed {
                                        &glyphs::CARET_RIGHT
                                    } else {
                                        &glyphs::CARET_DOWN
                                    },
                                    14.,
                                )
                                .color(k.c.text_muted),
                            )
                            .child(
                                text(cat.name.clone())
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_muted)
                                    .truncate(),
                            ),
                    )
                    .child(
                        glyphs::button(&glyphs::PLUS, "Adicionar canal", k)
                            .on_press(move |s: &mut State| s.pick_favorite(Some(parent.clone())))
                            .build(k),
                    ),
            );
        }
        for fav in &stars.list.channels {
            if fav.parent.as_ref() != category.map(|c| &c.id) {
                continue;
            }
            let Some(ch) = s.visible_favorite(d, fav) else {
                continue;
            };
            count += 1;
            let active = stars.selected.as_ref() == Some(&ch.id);
            if collapsed && !active && !s.unread([ch]).0 {
                continue;
            }
            list = list.child(favorite_row(s, d, fav, ch, active, k));
        }
    }
    if count == 0 && stars.list.categories.is_empty() {
        list = list.child(skeleton(k));
    }
    col()
        .w_full()
        .h_full()
        .child(header)
        .child(list)
        .children((stars.failed && stars.selected.is_some()).then(|| retry(k)))
}

fn favorite_row(
    s: &State,
    d: &Directory,
    fav: &FavoriteChannel,
    ch: &Channel,
    active: bool,
    k: &Kit,
) -> El {
    let guild = d.communities.iter().find(|c| c.id == fav.guild);
    let name = fav.nickname.clone().unwrap_or_else(|| {
        channel_name(ch, guild.is_some())
            .trim_start_matches("# ")
            .to_owned()
    });
    let avatar = if let Some(guild) = guild {
        avatars::face(s, avatars::community_asset(guild), &guild.name, 24., k)
    } else {
        avatars::face(
            s,
            ch.people.first().and_then(avatars::person_asset),
            &name,
            24.,
            k,
        )
    };
    let id = ch.id.clone();
    let url = ch.url.clone();
    let link = ch.kind == LINK;
    let (unread, mentions) = s.unread([ch]);
    let mut item = row()
        .key(format!("favorite-{id}"))
        .w_full()
        .h(k.text_size(36.))
        .px(8.)
        .gap(8.)
        .radius(6.)
        .items_center()
        .role("listitem")
        .a11y_selected(active)
        .label(name.clone())
        .help(guild.map_or("Mensagens diretas", |g| &g.name).to_owned())
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if link {
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = tx.open_url(&url);
                }
                return;
            }
            s.home.stars.selected = Some(id.clone());
            s.home.pane.end_peek();
            s.follow_home(tx);
        })
        .child(col().w(24.).h(24.).child(avatar).children(guild.map(|_| {
            col()
                .w(16.)
                .h(16.)
                .radius(8.)
                .absolute(12., 10.)
                .fill(k.c.page)
                .center()
                .child(icon(channel_icon(ch.kind), 12.).color(k.c.text_base))
        })))
        .child(
            text(name)
                .font(if unread || active {
                    k.ty.body_medium
                } else {
                    k.ty.body
                })
                .color(if active || unread {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .children((mentions > 0).then(|| {
            text(count(mentions))
                .font(k.ty.small_medium)
                .color(k.c.white)
                .fill(k.c.danger.icon)
                .px(5.)
                .radius(8.)
        }));
    if active {
        item = item.fill(Color::srgb(if k.dark { 0x313035 } else { 0xd5d6da }));
    } else {
        item = item.hover_fill(k.c.layer_02);
    }
    with_menu(
        item,
        ch,
        guild.map_or(String::new(), |g| g.id.clone()),
        false,
    )
}

fn skeleton(k: &Kit) -> El {
    let block = |width: f32, height: f32| {
        col()
            .w(width)
            .h(height)
            .radius(4.)
            .fill(Color::srgb(if k.dark { 0x27252c } else { 0xd8dadf }))
            .a11y_hidden()
    };
    let mut rows = col().w_full().px(8.).a11y_hidden();
    let sections: &[(f32, &[f32])] = &[
        (112., &[145., 162., 211.]),
        (96., &[115., 114., 132., 128., 152.]),
        (100., &[201., 117., 176., 164.]),
        (90., &[114., 155., 151., 122., 192., 169.]),
    ];
    for &(width, channels) in sections {
        rows = rows.child(
            row()
                .w_full()
                .h(34.)
                .items_center()
                .child(block(width, 10.))
                .child(col().grow(1.))
                .child(block(12., 12.)),
        );
        for w in channels {
            rows = rows.child(
                row()
                    .h(34.)
                    .gap(6.)
                    .items_center()
                    .child(block(20., 20.))
                    .child(block(*w, 12.)),
            );
        }
    }
    rows
}

fn retry(k: &Kit) -> El {
    Button::new("Falha ao sincronizar. Recarregar")
        .on_press(|s: &mut State, _: &mut Tx| s.refresh_favorite_channels())
        .build(k)
}

pub(super) fn welcome(s: &State, k: &Kit) -> El {
    let center = |label: &str, font| {
        text(label.to_owned())
            .font(font)
            .color(k.c.text_base)
            .w_full()
            .wrap()
            .align(rune::Align::Center)
    };
    let heading = rune::TextStyle {
        size: k.text_size(24.),
        ..k.ty.body_medium
    }
    .lh(k.text_size(30.));
    let body = rune::TextStyle {
        size: k.text_size(18.),
        ..k.ty.body
    }
    .lh(k.text_size(28.));
    let page = col()
        .key("favorites-welcome")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .padding(32.)
        .center()
        .scroll(ScrollSpec::default());
    if s.home.stars.failed {
        return page.child(retry(k));
    }
    let description = concat!(
        "Seu espaço pessoal para acessar rapidamente os canais, mensagens diretas e conversas ",
        "em grupo que você ama. Selecione Adicionar aos Canais favoritos em qualquer canal ",
        "ou conversa para adicioná-lo aqui."
    );
    let hide = row()
        .key("hide-stars")
        .h(36.)
        .px(12.)
        .items_center()
        .radius(6.)
        .fill(Color::srgb(if k.dark { 0x2a2730 } else { 0xfbfbfc }))
        .hover_fill(k.c.layer_03)
        .border(1., k.c.border_base)
        .role("button")
        .label(HIDE)
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .on_press(|s: &mut State, _: &mut Tx| s.home.stars.confirm_hide = true)
        .child(text(HIDE).font(k.ty.ui_medium).color(k.c.text_base));
    page.child(
        col()
            .w(80.)
            .h(80.)
            .radius(40.)
            .fill(Color::srgb(if k.dark { 0x29262f } else { 0xeaebee }))
            .center()
            .child(icon(&glyphs::STAR, 48.).color(Color::srgb(if k.dark {
                0xb1acbb
            } else {
                0x6e7686
            }))),
    )
    .child(
        col()
            .w_full()
            .max_w(540.)
            .pt(32.)
            .items_center()
            .gap(16.)
            .child(center("Boas-vindas aos Canais favoritos", heading))
            .child(center(description, body))
            .child(
                center("Não é para você? Desative a qualquer momento.", k.ty.ui)
                    .color(k.c.text_muted),
            )
            .child(col().pt(16.).child(hide)),
    )
}

pub fn overlays(s: &State, d: &Directory, k: &Kit, layer: &mut Vec<El>) {
    let stars = &s.home.stars;
    if stars.active && stars.header {
        Menu::new("stars-header")
            .open(true)
            .min_width((s.home.pane.width() - RAIL - 32.).max(190.))
            .on_close(|s: &mut State| s.home.stars.header = false)
            .item(
                MenuItem::new("Adicionar canal")
                    .key("add-channel")
                    .icon(&glyphs::PLUS)
                    .on_select(|s: &mut State| s.pick_favorite(None)),
            )
            .item(
                MenuItem::new("Criar categoria")
                    .key("create-category")
                    .on_select(|s: &mut State| {
                        s.home.stars.header = false;
                        s.home.stars.category = Some(TextEdit::default());
                    }),
            )
            .item(
                MenuItem::new("Ocultar canais silenciados")
                    .checked(stars.list.hide_muted)
                    .on_select_tx(|s: &mut State, tx: &mut Tx| {
                        s.home.stars.header = false;
                        s.change_favorite(
                            FavoriteEdit::HideMuted(!s.home.stars.list.hide_muted),
                            tx,
                        )
                    }),
            )
            .build_overlay(k, layer);
    }
    if let Some((id, x, y)) = &stars.menu
        && let Some((place, _)) = chat::find_channel(d, id)
    {
        let at = place.unwrap_or("").to_owned();
        let label = stars.action_label(id);
        let target = id.clone();
        let id = id.clone();
        Menu::new("channel-actions")
            .at(*x, *y)
            .open(true)
            .on_close(|s: &mut State| s.home.stars.menu = None)
            .item(
                MenuItem::new(label)
                    .icon(&glyphs::STAR)
                    .key("toggle-channel-star")
                    .on_select_tx(move |s: &mut State, tx: &mut Tx| {
                        s.home.stars.menu = None;
                        s.toggle_channel(&target, None, tx);
                    }),
            )
            .item(
                MenuItem::new("Configurações de notificação")
                    .icon(&glyphs::BELL)
                    .on_select(move |s: &mut State| {
                        s.home.stars.menu = None;
                        s.open_loudness(&at, Some(id.clone()));
                    }),
            )
            .build_overlay(k, layer);
    }
    if let Some(picker) = &stars.picker {
        picker_dialog(s, picker, d, k, layer);
    }
    if let Some(input) = &stars.category {
        Dialog::new("new-star-category", "Criar categoria")
            .width(440.)
            .fit()
            .open(true)
            .close_label("Fechar")
            .on_close(|s: &mut State| s.home.stars.category = None)
            .child(
                col()
                    .w_full()
                    .padding(16.)
                    .gap(12.)
                    .child(
                        TextArea::new(input)
                            .label("Nome da categoria")
                            .placeholder("Nome da categoria")
                            .auto_grow(1, 1)
                            .width(None)
                            .on_edit(|s: &mut State| s.home.stars.category.as_mut().unwrap())
                            .build(k),
                    )
                    .child(
                        Button::new("Criar categoria")
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                let Some(input) = &s.home.stars.category else {
                                    return;
                                };
                                let name = input.text.trim().to_owned();
                                if !name.is_empty() {
                                    s.home.stars.category = None;
                                    let id = format!(
                                        "favorite-category-{}",
                                        jiff::Timestamp::now().as_millisecond()
                                    );
                                    s.change_favorite(
                                        FavoriteEdit::Category(FavoriteCategory {
                                            id,
                                            name,
                                            position: 0,
                                        }),
                                        tx,
                                    );
                                }
                            })
                            .build(k),
                    ),
            )
            .build(k, layer);
    }
    if stars.confirm_hide {
        let note = concat!(
            "Seus canais favoritos não serão removidos. Você pode reativar ",
            "a lista nas configurações de aparência."
        );
        Dialog::new("confirm-hide-stars", HIDE)
            .width(440.)
            .fit()
            .open(true)
            .close_label("Fechar")
            .on_close(|s: &mut State| s.home.stars.confirm_hide = false)
            .child(
                col()
                    .w_full()
                    .padding(16.)
                    .gap(16.)
                    .child(
                        text(note)
                            .font(k.ty.body)
                            .color(k.c.text_base)
                            .w_full()
                            .wrap(),
                    )
                    .child(
                        Button::new(HIDE)
                            .on_press(|s: &mut State, tx: &mut Tx| s.set_favorites_hidden(true, tx))
                            .build(k),
                    ),
            )
            .build(k, layer);
    }
}

fn picker_dialog(s: &State, p: &Picker, d: &Directory, k: &Kit, layer: &mut Vec<El>) {
    let guild = d
        .communities
        .iter()
        .find(|g| g.id == p.guild)
        .or_else(|| d.communities.first());
    let search = TextArea::new(&p.input)
        .label("Pesquisar canais")
        .placeholder("Pesquisar canais")
        .auto_grow(1, 1)
        .width(None)
        .on_edit(|s: &mut State| &mut s.home.stars.picker.as_mut().unwrap().input)
        .build(k);
    let mut popups = vec![];
    let select = Select::options(
        "star-guild",
        d.communities
            .iter()
            .map(|g| SelectOption::new(g.id.clone(), g.name.clone())),
    )
    .label("Selecione uma comunidade")
    .appearance(SelectAppearance::Field)
    .fill()
    .current(guild.map(|g| g.id.as_str()))
    .open_state(&p.select, |s: &mut State| {
        &mut s.home.stars.picker.as_mut().unwrap().select
    })
    .on_choose(|s: &mut State, id, _| s.home.stars.picker.as_mut().unwrap().guild = id.into())
    .build(k, &mut popups);
    let mut body = col()
        .w_full()
        .padding(16.)
        .gap(12.)
        .child(search)
        .child(
            text("Selecione uma comunidade")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(select)
        .child(
            Checkbox::new(p.hide_muted)
                .label("Ocultar canais silenciados")
                .on_toggle(|s: &mut State| s.home.stars.picker.as_mut().unwrap().hide_muted ^= true)
                .build(k),
        );
    let mut rows = col()
        .w_full()
        .max_h(320.)
        .scroll(ScrollSpec::default())
        .gap(4.);
    let query = p.input.text.trim().to_lowercase();
    let mut any = false;
    if let Some(g) = guild {
        let mut parent = "";
        for ch in &g.channels {
            if !eligible(ch)
                || !ch.name.to_lowercase().contains(&query)
                || (p.hide_muted && s.is_muted(&g.id, ch))
            {
                continue;
            }
            any = true;
            if parent != ch.parent {
                parent = &ch.parent;
                if let Some(cat) = g.channels.iter().find(|c| c.id == parent) {
                    rows = rows.child(
                        text(cat.name.clone())
                            .font(k.ty.ui_medium)
                            .color(k.c.text_muted),
                    );
                }
            }
            let saved = s.home.stars.contains(&ch.id);
            let id = ch.id.clone();
            let category = p.parent.clone();
            rows = rows.child(
                row()
                    .w_full()
                    .h(44.)
                    .gap(8.)
                    .items_center()
                    .child(icon(channel_icon(ch.kind), 20.).color(k.c.text_muted))
                    .child(
                        text(ch.name.clone())
                            .grow(1.)
                            .min_w(0.)
                            .font(k.ty.body)
                            .color(k.c.text_base)
                            .truncate(),
                    )
                    .child(
                        Button::new(if saved { "Remover" } else { "Adicionar" })
                            .variant(if saved {
                                ButtonVariant::Ghost
                            } else {
                                ButtonVariant::Submit
                            })
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                s.toggle_channel(&id, category.clone(), tx)
                            })
                            .build(k)
                            .key(format!("pick-{}", ch.id)),
                    ),
            );
        }
    }
    if !any {
        rows = rows.child(
            text("Nenhum canal disponível")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    body = body.child(rows);
    if s.home.stars.failed {
        body = body.child(retry(k));
    }
    Dialog::new("pick-stars", "Adicionar aos Canais favoritos")
        .width(480.)
        .fit()
        .open(true)
        .close_label("Fechar")
        .on_close(|s: &mut State| {
            s.home.stars.picker = None;
            s.mark_read();
        })
        .child(body)
        .build(k, layer);
    layer.extend(popups);
}
