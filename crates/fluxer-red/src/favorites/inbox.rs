use super::icons::*;
use crate::{
    alerts::compare,
    app::State,
    avatars, chat, home,
    panels::{self, Panel},
    session::Session,
};
use fluxer_red_net::{Channel, InboxRequest, MENTION_LIMIT, MentionFilters, SearchHit};
use rune::{El, Icon, Key, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit};
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    Unread,
    #[default]
    Saved,
    Mentions,
}

#[derive(Default)]
pub(super) struct Feed {
    pub(super) tab: Tab,
    filters: MentionFilters,
    menu: bool,
    collapsed: HashSet<String>,
    channels: Vec<String>,
    hits: Vec<SearchHit>,
    before: Option<String>,
    removing: Vec<String>,
}

impl Feed {
    pub(super) fn reset(&mut self) -> Self {
        Self {
            tab: self.tab,
            filters: self.filters.clone(),
            collapsed: std::mem::take(&mut self.collapsed),
            ..Default::default()
        }
    }
}

impl State {
    fn unread_channels(&self) -> Vec<&Channel> {
        let Some(d) = self.directory() else {
            return vec![];
        };
        let mut channels: Vec<_> = d
            .communities
            .iter()
            .filter(|g| g.available)
            .flat_map(|g| &g.channels)
            .chain(&d.direct)
            .filter(|c| home::can_open(c) && !self.sees(&c.id) && (c.unread || c.mentions > 0))
            .collect();
        channels.sort_by(|a, b| compare(&b.last, &a.last));
        channels
    }

    pub(super) fn select_tab(&mut self, tab: Tab) {
        if tab == Tab::Saved {
            self.load_favorites(None, None);
            return;
        }
        self.favorites.close();
        self.favorites.open = true;
        self.favorites.feed.tab = tab;
        self.load_more();
    }

    fn load_more(&mut self) {
        let feed = &self.favorites.feed;
        let query = if feed.tab == Tab::Unread {
            let channels: Vec<_> = self
                .unread_channels()
                .into_iter()
                .filter(|c| !feed.channels.contains(&c.id))
                .take(10)
                .map(|c| (c.id.clone(), c.seen.clone()))
                .collect();
            if channels.is_empty() {
                return;
            }
            self.favorites
                .feed
                .channels
                .extend(channels.iter().map(|(id, _)| id.clone()));
            InboxRequest::Unread(channels)
        } else {
            InboxRequest::Mentions {
                filters: feed.filters.clone(),
                guild: self
                    .directory()
                    .and_then(|d| self.home.community(d))
                    .map(|g| g.id.clone()),
                before: feed.before.clone(),
            }
        };
        self.ask_inbox(query);
    }

    fn ask_inbox(&mut self, query: InboxRequest) {
        let f = &mut self.favorites;
        f.request += 1;
        f.loading = true;
        f.error = None;
        f.feed.menu = false;
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.inbox(
                f.request,
                account.token.clone(),
                account.user.id.clone(),
                query,
            );
        }
    }

    pub fn receive_inbox(&mut self, request: u64, hits: Option<Vec<SearchHit>>) {
        let f = &mut self.favorites;
        if !f.open || f.request != request || f.feed.tab == Tab::Saved {
            return;
        }
        f.loading = false;
        let feed = &mut f.feed;
        let removed = std::mem::take(&mut feed.removing);
        let Some(mut hits) = hits else {
            f.error = Some("Não foi possível atualizar a caixa de entrada.");
            return;
        };
        if !removed.is_empty() {
            feed.hits.retain(|h| !removed.contains(&h.message.id));
            return;
        }
        if feed.tab == Tab::Mentions {
            feed.before = hits
                .last()
                .filter(|h| {
                    hits.len() == MENTION_LIMIT && Some(&h.message.id) != feed.before.as_ref()
                })
                .map(|h| h.message.id.clone());
        } else {
            hits.sort_by(|a, b| compare(&a.message.id, &b.message.id));
        }
        let existing: HashSet<_> = feed.hits.iter().map(|h| &h.message.id).collect();
        hits.retain(|h| !existing.contains(&h.message.id));
        feed.hits.extend(hits);
    }

    fn read_mentions(&mut self) {
        let mut latest: HashMap<String, String> = HashMap::new();
        let mut ids = Vec::new();
        for h in &self.favorites.feed.hits {
            let Some((_, c)) = self
                .directory()
                .and_then(|d| chat::find_channel(d, &h.channel_id))
            else {
                continue;
            };
            ids.push(h.message.id.clone());
            let last = latest.entry(c.id.clone()).or_insert_with(|| c.seen.clone());
            if compare(&h.message.id, last).is_gt() {
                last.clone_from(&h.message.id)
            }
        }
        if ids.is_empty() {
            return;
        }
        if let Some(service) = &self.service {
            for (channel, id) in latest {
                service.mark_read(channel, id)
            }
        }
        self.favorites.feed.removing = ids.clone();
        self.ask_inbox(InboxRequest::Read(ids));
    }
}

fn action(k: &Kit, glyph: &'static Icon, label: &'static str, size: f32) -> IconButton {
    IconButton::from_el(icon(glyph, 16.).color(k.c.text_muted))
        .variant(IconButtonVariant::Ghost)
        .size_px(size, size)
        .label(label)
        .help(label)
}

pub(super) fn rail(s: &State, k: &Kit) -> El {
    let feed = &s.favorites.feed;
    let tabs = [
        (Tab::Unread, "Não lidas", &BELL, "inbox-unread"),
        (Tab::Saved, "Favoritos", &panels::BOOKMARK, "inbox-saved"),
        (Tab::Mentions, "Menções", &AT, "inbox-mentions"),
    ];
    let mut rail = col().w(45.).h_full().py(8.).gap(8.).items_center();
    for (i, (tab, label, glyph, key)) in tabs.into_iter().enumerate() {
        let active = tab == feed.tab;
        let mut item = IconButton::from_el(icon(glyph, 16.).color(if active {
            k.c.text_base
        } else {
            k.c.text_muted
        }))
        .variant(IconButtonVariant::Ghost)
        .size_px(30., 30.)
        .label(label)
        .help(label)
        .pressed(active)
        .on_press(move |s: &mut State| {
            if !active {
                s.select_tab(tab)
            }
        })
        .build(k)
        .key(key)
        .on_key(move |s: &mut State, event, tx| {
            let index = match event.key {
                Key::Up | Key::Left => (i + 2) % 3,
                Key::Down | Key::Right => (i + 1) % 3,
                Key::Home => 0,
                Key::End => 2,
                _ => return false,
            };
            s.select_tab(tabs[index].0);
            tx.focus(tabs[index].3, true);
            true
        });
        if active {
            item = item.fill(k.c.layer_03).radius(6.)
        }
        rail = rail.child(item);
    }
    rail = rail.child(col().grow(1.));
    match feed.tab {
        Tab::Saved => rail,
        Tab::Unread => rail.child(
            action(k, &CHECK, "Marcar tudo como lido", 30.)
                .disabled(s.unread_channels().is_empty())
                .on_press(|s: &mut State| s.favorites.feed.menu = !s.favorites.feed.menu)
                .build(k)
                .key("inbox-all"),
        ),
        Tab::Mentions => rail.child(
            action(k, &MORE, "Filtrar menções", 32.)
                .on_press(|s: &mut State| s.favorites.feed.menu = !s.favorites.feed.menu)
                .build(k)
                .key("inbox-filter"),
        ),
    }
}

fn menu(s: &State, k: &Kit) -> El {
    let f = &s.favorites;
    let mut menu = col()
        .pin(Some(4.), None, None, Some(8.))
        .px(8.)
        .py(8.)
        .radius(8.)
        .fill(k.c.layer_01)
        .border(1., k.c.border_base);
    if f.feed.tab == Tab::Unread {
        return menu
            .child(
                text("Marcar tudo como lido?")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                Button::new("Confirmar")
                    .on_press(|s: &mut State| {
                        if let Some(service) = &s.service {
                            for c in s.unread_channels() {
                                if !c.last.is_empty() {
                                    service.mark_read(c.id.clone(), c.last.clone())
                                }
                            }
                        }
                        s.favorites.feed.menu = false;
                    })
                    .build(k),
            )
            .child(
                Button::new("Cancelar")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.favorites.feed.menu = false)
                    .build(k),
            );
    }
    menu = menu.child(
        Button::new("Marcar como lidas")
            .disabled(f.loading || f.feed.hits.is_empty())
            .on_press(State::read_mentions)
            .build(k),
    );
    let filters = &f.feed.filters;
    for (i, (label, off)) in [
        ("Incluir @everyone", filters.exclude_everyone),
        ("Incluir @cargo", filters.exclude_roles),
        ("Todas as comunidades", filters.current_only),
    ]
    .into_iter()
    .enumerate()
    {
        menu = menu.child(
            Button::new(format!("{} {label}", if off { "☐" } else { "✓" }))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    let filters = &mut s.favorites.feed.filters;
                    match i {
                        0 => filters.exclude_everyone = !off,
                        1 => filters.exclude_roles = !off,
                        _ => filters.current_only = !off,
                    }
                    s.select_tab(Tab::Mentions);
                })
                .build(k),
        )
    }
    menu
}

fn heading(s: &State, k: &Kit, c: &Channel, jump: Option<&str>) -> El {
    let d = s.directory().unwrap();
    let guild = d
        .communities
        .iter()
        .find(|g| g.channels.iter().any(|ch| ch.id == c.id));
    let title = home::channel_name(c, guild.is_some()).trim().to_owned();
    let subtitle = guild.map_or("Mensagens diretas", |g| &g.name);
    let asset = guild
        .and_then(avatars::community_asset)
        .or_else(|| c.people.first().and_then(avatars::person_asset));
    let mut source = row()
        .grow(1.)
        .min_w(0.)
        .items_center()
        .gap(8.)
        .child(avatars::face(s, asset, subtitle, 32., k))
        .child(
            col()
                .min_w(0.)
                .child(
                    text(title)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        );
    if let Some(jump) = jump {
        let (channel, id) = (c.id.clone(), jump.to_owned());
        source =
            source.on_press(move |s: &mut State, tx: &mut Tx| s.visit_favorite(&channel, &id, tx));
    }
    let mut header = row().w_full().h(56.).items_center().gap(10.);
    if s.favorites.feed.tab == Tab::Unread {
        let id = c.id.clone();
        let collapsed = s.favorites.feed.collapsed.contains(&id);
        header = header
            .child(
                action(
                    k,
                    if collapsed { &RIGHT } else { &DOWN },
                    if collapsed { "Expandir" } else { "Recolher" },
                    22.,
                )
                .on_press(move |s: &mut State| {
                    let set = &mut s.favorites.feed.collapsed;
                    if !set.remove(&id) {
                        set.insert(id.clone());
                    }
                })
                .build(k)
                .key(format!("collapse-{}", c.id)),
            )
            .child(source);
        if c.mentions > 0 {
            header = header.child(
                text(c.mentions.to_string())
                    .font(k.ty.small_medium)
                    .color(rune::Color::srgb(0xffffff))
                    .px(5.)
                    .radius(8.)
                    .fill(k.c.danger.icon),
            )
        }
        let (id, last) = (c.id.clone(), c.last.clone());
        header = header.child(
            action(k, &CHECK, "Marcar como lido", 28.)
                .disabled(last.is_empty())
                .on_press(move |s: &mut State| {
                    if let Some(service) = &s.service {
                        service.mark_read(id.clone(), last.clone())
                    }
                })
                .build(k)
                .fill(k.c.layer_01)
                .radius(6.),
        );
    } else if let Some(id) = jump {
        let id = id.to_owned();
        header = header.child(source).child(
            action(k, &CLOSE, "Remover menção", 28.)
                .disabled(s.favorites.loading)
                .on_press(move |s: &mut State| {
                    s.favorites.feed.removing = vec![id.clone()];
                    s.ask_inbox(InboxRequest::Remove(id.clone()))
                })
                .build(k)
                .fill(k.c.layer_01)
                .radius(6.),
        );
    }
    header
}

fn card(s: &State, k: &Kit, hit: &SearchHit) -> El {
    let (channel, id) = (hit.channel_id.clone(), hit.message.id.clone());
    let jump = Button::new("Ir")
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| s.visit_favorite(&channel, &id, tx))
        .build(k)
        .key(format!("inbox-jump-{}", hit.message.id));
    Panel::Favorites.card(s, k, &hit.message, jump)
}

pub(super) fn content(s: &State, k: &Kit) -> El {
    let f = &s.favorites;
    let feed = &f.feed;
    let mut body = Panel::Favorites.list().py(0.).gap(0.);
    let mut empty = true;
    let mut more = feed.before.is_some();
    if feed.tab == Tab::Unread {
        let channels = s.unread_channels();
        more = channels.iter().any(|c| !feed.channels.contains(&c.id));
        for c in channels
            .into_iter()
            .filter(|c| feed.channels.contains(&c.id))
        {
            empty = false;
            let mut hits = feed.hits.iter().filter(|h| h.channel_id == c.id).peekable();
            let first = hits
                .peek()
                .map(|h| h.message.id.as_str())
                .or_else(|| (!c.last.is_empty()).then_some(c.last.as_str()));
            let mut group = col().w_full().pb(16.).child(heading(s, k, c, first));
            if !feed.collapsed.contains(&c.id) {
                for hit in hits {
                    group = group.child(card(s, k, hit))
                }
            }
            body = body.child(group);
        }
    } else {
        for hit in &feed.hits {
            if let Some((_, c)) = s
                .directory()
                .and_then(|d| chat::find_channel(d, &hit.channel_id))
            {
                empty = false;
                body = body.child(
                    col()
                        .w_full()
                        .pb(16.)
                        .child(heading(s, k, c, Some(&hit.message.id)))
                        .child(card(s, k, hit)),
                );
            }
        }
    }
    if let Some(error) = f.error {
        body = body
            .child(text(error).font(k.ty.ui).color(k.c.text_muted))
            .child(
                Button::new("Recarregar")
                    .on_press(|s: &mut State| s.select_tab(s.favorites.feed.tab))
                    .build(k),
            );
    } else if f.loading {
        body = body.child(text("Carregando…").font(k.ty.ui).color(k.c.text_muted));
    } else if more {
        body = body.child(
            Button::new("Carregar mais")
                .on_press(State::load_more)
                .build(k),
        );
    } else if empty {
        let (title, description) = if feed.tab == Tab::Unread {
            ("Nenhuma mensagem não lida", "Você está em dia.")
        } else {
            (
                "Nenhuma menção ainda",
                "As menções a você aparecem aqui por 7 dias.",
            )
        };
        let mut font = k.ty.body_medium;
        font.size *= 1.25;
        body = col()
            .grow(1.)
            .items_center()
            .justify_center()
            .gap(4.)
            .px(12.)
            .child(icon(&SPARKLE, 80.).color(k.c.text_muted))
            .child(text(title).font(font.lh(28.)).color(k.c.text_base).wrap())
            .child(text(description).font(k.ty.ui).color(k.c.text_muted).wrap());
    }
    col().child(body).children(feed.menu.then(|| menu(s, k)))
}
