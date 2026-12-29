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
    context: Option<(String, Vec<SearchHit>)>,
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

impl super::Favorites {
    pub fn dismiss(&mut self) -> bool {
        std::mem::take(&mut self.feed.menu) || self.close()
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
        f.feed.context = match &query {
            InboxRequest::Context { message, .. } => Some((message.clone(), vec![])),
            _ => None,
        };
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
        if let Some((id, messages)) = &mut feed.context {
            if let Some(mut hits) = hits.filter(|hits| hits.iter().any(|h| h.message.id == *id)) {
                hits.sort_by(|a, b| compare(&a.message.id, &b.message.id));
                *messages = hits;
            } else {
                feed.context = None;
                f.error = Some("Não foi possível abrir a conversa.");
            }
            return;
        }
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

    fn mention_targets(&self) -> (Vec<String>, HashMap<String, String>) {
        let mut unread: Vec<(&SearchHit, &Channel, bool)> = Vec::new();
        let mut ids = Vec::new();
        for h in &self.favorites.feed.hits {
            ids.push(h.message.id.clone());
            let Some((community, c)) = self
                .directory()
                .and_then(|d| chat::find_channel(d, &h.channel_id))
            else {
                continue;
            };
            if compare(&h.message.id, &c.seen).is_gt() {
                unread.push((h, c, community.is_some()));
            }
        }
        let mut known: HashMap<&str, u64> = HashMap::new();
        for (_, c, _) in &unread {
            *known.entry(&c.id).or_default() += 1;
        }
        let filters = &self.favorites.feed.filters;
        let filtered = filters.exclude_everyone || filters.exclude_roles;
        let mut latest: HashMap<String, String> = HashMap::new();
        for (h, c, community) in unread {
            // A channel ACK clears every badge, including mentions the feed lacks.
            // Community filters and muted @everyone make the counts disagree, so only
            // a mention at the channel's end is safe then.
            let known = known[c.id.as_str()];
            let later = c.last.is_empty() || compare(&h.message.id, &c.last).is_lt();
            let total = c.unread_mentions;
            if known < total || (((filtered && community) || known > total) && later) {
                continue;
            }
            let last = latest.entry(c.id.clone()).or_insert_with(|| c.seen.clone());
            if compare(&h.message.id, last).is_gt() {
                last.clone_from(&h.message.id)
            }
        }
        (ids, latest)
    }

    fn read_mentions(&mut self) {
        let (ids, latest) = self.mention_targets();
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
    let menu = col()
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
    let mut font = k.ty.ui_medium;
    font.size = 13.;
    font.weight = 500.;
    let item = |label: &'static str, indicator: El| {
        row()
            .w_full()
            .min_h(32.)
            .px(9.)
            .gap(8.)
            .items_center()
            .radius(6.)
            .hover(k.c.layer_03)
            .focusable(true)
            .label(label)
            .child(
                text(label)
                    .font(font.lh(18.))
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .wrap(),
            )
            .child(col().w(18.).center().child(indicator))
    };
    let disabled = f.loading || f.feed.hits.is_empty();
    let mut mark = item("Marcar como lida", icon(&CHECK, 18.).color(k.c.text_base))
        .role("menuitem")
        .key("mention-read")
        .disabled(disabled);
    if disabled {
        mark = mark.opacity(0.5);
    } else {
        mark = mark.on_press(|s: &mut State, _: &mut Tx| s.read_mentions());
    }
    let mut menu = col()
        .key("mention-menu")
        .role("menu")
        .pin(Some(4.), None, None, Some(8.))
        .w_full()
        .max_w(302.)
        .px(7.)
        .py(7.)
        .radius(8.)
        .fill(k.c.bg_base)
        .border(1., k.c.border_base)
        .box_shadow(rune::Shadow {
            x: 0.,
            y: 8.,
            blur: 16.,
            spread: 0.,
            color: rune::Color::srgb(0).alpha(if k.dark { 0.24 } else { 0.14 }),
            inset: false,
        })
        .child(mark)
        .child(
            col()
                .px(2.)
                .py(4.)
                .child(row().w_full().h(1.).fill(k.c.border_base.alpha(0.55))),
        );
    let filters = &f.feed.filters;
    for (i, (label, off)) in [
        ("Incluir menções a @everyone", filters.exclude_everyone),
        ("Incluir menções a @role", filters.exclude_roles),
        (
            "Incluir todas as menções da comunidade",
            filters.current_only,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let indicator = col().w(16.).h(16.).radius(4.).center();
        let indicator = if off {
            indicator.border(1., k.c.border_base)
        } else {
            indicator
                .fill(rune::Color::srgb(0x4437ed))
                .child(icon(&CHECK_BOLD, 13.).color(rune::Color::WHITE))
        };
        menu = menu.child(
            item(label, indicator)
                .key(format!("mention-filter-{i}"))
                .role("menuitemcheckbox")
                .checked(!off)
                .on_press(move |s: &mut State, _: &mut Tx| {
                    let filters = &mut s.favorites.feed.filters;
                    match i {
                        0 => filters.exclude_everyone = !off,
                        1 => filters.exclude_roles = !off,
                        _ => filters.current_only = !off,
                    }
                    s.select_tab(Tab::Mentions);
                    s.favorites.feed.menu = true;
                }),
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
    let title = if guild.is_some() {
        c.name.clone()
    } else {
        home::channel_name(c, false)
    };
    let asset = guild
        .and_then(avatars::community_asset)
        .or_else(|| c.people.first().and_then(avatars::person_asset));
    let mut font = k.ty.body_medium;
    font.size *= 0.95;
    font.weight = 700.;
    let mut name = row().items_center().gap(3.).min_w(0.);
    if guild.is_some() {
        name = name.child(icon(&panels::HASH, 16.).color(k.c.text_muted))
    }
    name = name.child(
        text(title.clone())
            .font(font.lh(20.))
            .color(k.c.text_base)
            .truncate(),
    );
    if s.favorites.feed.tab == Tab::Unread && c.mentions > 0 {
        name = name.child(
            text(c.mentions.to_string())
                .font(k.ty.small_medium.lh(18.))
                .color(rune::Color::srgb(0xffffff))
                .px(6.)
                .radius(5.)
                .fill(k.c.danger.icon),
        );
    }
    let mut labels = col().min_w(0.).child(name);
    if let Some(g) = guild {
        let subtitle = g
            .channels
            .iter()
            .find(|p| p.id == c.parent)
            .map_or_else(|| g.name.clone(), |p| format!("{}  ›  {}", g.name, p.name));
        labels = labels.child(
            text(subtitle)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        )
    }
    let face = if let Some(g) = guild {
        let mut muted = k.clone();
        muted.c.bg_deep = k.c.border_base;
        muted.c.text_base = k.c.text_muted;
        avatars::face(s, asset, &g.name, 32., &muted)
    } else {
        avatars::face(s, asset, &title, 32., k)
    };
    let mut source = row()
        .grow(1.)
        .min_w(0.)
        .items_center()
        .gap(10.)
        .child(face)
        .child(labels);
    if let Some(jump) = jump {
        let (channel, id) = (c.id.clone(), jump.to_owned());
        source =
            source.on_press(move |s: &mut State, tx: &mut Tx| s.visit_favorite(&channel, &id, tx));
    }
    let mut header = row().w_full().h(61.).items_center().gap(10.);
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
        let place = guild.map_or(String::new(), |g| g.id.clone());
        let channel = c.id.clone();
        let glyph = if s.is_muted(&place, c) { &MUTED } else { &BELL };
        header = header.child(
            action(k, glyph, "Configurações de notificação", 28.)
                .on_press(move |s: &mut State| {
                    s.favorites.close();
                    s.open_loudness(&place, Some(channel.clone()))
                })
                .build(k)
                .fill(k.c.layer_01)
                .radius(6.),
        );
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
        header = header.child(source).child(remove_mention(s, k, id));
    }
    header
}

fn remove_mention(s: &State, k: &Kit, id: &str) -> El {
    let key = format!("remove-mention-{id}");
    let id = id.to_owned();
    action(k, &CLOSE, "Remover menção", 28.)
        .disabled(s.favorites.loading)
        .on_press(move |s: &mut State| {
            s.favorites.feed.removing = vec![id.clone()];
            s.ask_inbox(InboxRequest::Remove(id.clone()))
        })
        .build(k)
        .key(key)
        .fill(k.c.layer_01)
        .radius(6.)
}

// Archived threads may not be in READY. Request read-only context instead of
// guessing channel membership or write permissions.
fn missing_channel(s: &State, k: &Kit, hit: &SearchHit) -> El {
    let f = &s.favorites;
    let id = &hit.message.id;
    let context = f.feed.context.as_ref().filter(|(target, _)| target == id);
    let mut group = col().w_full().pb(16.).child(
        row()
            .h(61.)
            .items_center()
            .child(
                text(format!("Canal {}", hit.channel_id))
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .grow(1.),
            )
            .child(remove_mention(s, k, id)),
    );
    let channel = hit.channel_id.clone();
    let message = id.clone();
    let toggle = Button::new(if context.is_some() {
        "Recolher"
    } else {
        "Ver contexto"
    })
    .variant(ButtonVariant::Ghost)
    .disabled(f.loading)
    .on_press(move |s: &mut State| {
        if s.favorites
            .feed
            .context
            .take()
            .is_none_or(|(target, _)| target != message)
        {
            s.ask_inbox(InboxRequest::Context {
                channel: channel.clone(),
                message: message.clone(),
            });
        }
    })
    .build(k)
    .key(format!("inbox-jump-{id}"));
    let mut toggle = Some(toggle);
    let messages = context
        .map(|(_, hits)| hits.as_slice())
        .filter(|hits| !hits.is_empty())
        .unwrap_or(std::slice::from_ref(hit));
    for h in messages {
        let target = h.message.id == *id;
        let action = if target {
            toggle.take().unwrap_or_else(row)
        } else {
            row()
        };
        let mut card = Panel::Favorites.message_row(s, k, &h.message, action);
        if target {
            card = card.fill(k.c.layer_01).radius(8.);
        }
        group = group.child(card);
    }
    group
}

fn card(s: &State, k: &Kit, hit: &SearchHit) -> El {
    let (channel, id) = (hit.channel_id.clone(), hit.message.id.clone());
    let jump = Button::new("Ir")
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State, tx: &mut Tx| s.visit_favorite(&channel, &id, tx))
        .build(k)
        .key(format!("inbox-jump-{}", hit.message.id));
    Panel::Favorites.message_row(s, k, &hit.message, jump)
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
            if !feed.collapsed.contains(&c.id) && hits.peek().is_some() {
                let mut stream = col()
                    .pt(10.)
                    .w_full()
                    .fill(rune::Color::srgb(if k.dark { 0x2f2c35 } else { 0xffffff }))
                    .border(1., k.c.border_base)
                    .radius(8.);
                let mut previous = None;
                for hit in hits {
                    stream = stream
                        .children(crate::message::inbox_day(
                            &hit.message,
                            &s.zone,
                            &mut previous,
                            k,
                        ))
                        .child(card(s, k, hit))
                }
                group = group.child(stream);
            }
            body = body.child(group);
        }
    } else {
        for hit in &feed.hits {
            empty = false;
            if let Some((_, c)) = s
                .directory()
                .and_then(|d| chat::find_channel(d, &hit.channel_id))
            {
                body = body.child(
                    col()
                        .w_full()
                        .pb(16.)
                        .child(heading(s, k, c, Some(&hit.message.id)))
                        .child(
                            card(s, k, hit)
                                .fill(rune::Color::srgb(if k.dark { 0x2f2c35 } else { 0xffffff }))
                                .border(1., k.c.border_base)
                                .radius(8.),
                        ),
                );
            } else {
                body = body.child(missing_channel(s, k, hit));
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
    } else if !empty && feed.tab == Tab::Mentions {
        let mut font = k.ty.body_medium;
        font.size *= 1.25;
        body = body.child(
            col()
                .w_full()
                .grow(1.)
                .min_h(200.)
                .pt(32.)
                .items_center()
                .justify_center()
                .gap(4.)
                .child(icon(&FLAG, 48.).color(k.c.text_muted))
                .child(
                    text("Você chegou ao fim")
                        .font(font.lh(28.))
                        .color(k.c.text_base),
                )
                .child(
                    text("Você viu todas as suas menções recentes. Mais aparecerão aqui em breve.")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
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
            .pt(32.)
            .grow(1.)
            .items_center()
            .justify_center()
            .gap(4.)
            .px(12.)
            .child(icon(&SPARKLE, 80.).color(k.c.text_muted))
            .child(text(title).font(font.lh(28.)).color(k.c.text_base).wrap())
            .child(text(description).font(k.ty.ui).color(k.c.text_muted).wrap());
    }
    let mut content = col().child(body);
    if feed.menu {
        content = content
            .child(
                col()
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .on_press(|s: &mut State, _: &mut Tx| s.favorites.feed.menu = false),
            )
            .child(menu(s, k));
    }
    content
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(name: &str) -> rune::Runtime<State> {
        let spec = crate::app::spec();
        let mut state = State::new();
        let (_, set) = spec
            .scenes
            .iter()
            .find(|(scene, _)| *scene == name)
            .unwrap();
        set(&mut state);
        let mut rt = rune::Runtime::new(state, spec.view, (1080., 740.), rune::Env::new(true, 1.));
        rt.frame(0.);
        rt
    }

    fn click(rt: &mut rune::Runtime<State>, key: &str, time: f64) {
        let [x, y, w, h] = rt.presented(key).unwrap().0;
        rt.pointer_move(x + w / 2., y + h / 2.);
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(time);
    }

    #[test]
    fn collapsing_one_channel_leaves_the_other_visible_and_tabs_switch() {
        let mut rt = scene("chat-unreads");
        assert_eq!(rt.state.favorites.feed.channels, ["100", "106"]);
        click(&mut rt, "collapse-100", 0.1);
        assert!(rt.state.favorites.feed.collapsed.contains("100"));
        rt.frame(0.15);
        assert!(rt.find("inbox-jump-904").is_none());
        assert!(rt.find("inbox-jump-903").is_some());
        click(&mut rt, "inbox-mentions", 0.2);
        assert_eq!(rt.state.favorites.feed.tab, Tab::Mentions);
        click(&mut rt, "inbox-filter", 0.3);
        assert!(rt.state.favorites.feed.menu);
        click(&mut rt, "mention-filter-0", 0.4);
        assert!(rt.state.favorites.feed.filters.exclude_everyone);
        assert!(rt.state.favorites.feed.menu);
        click(&mut rt, "mention-filter-0", 0.5);
        assert!(!rt.state.favorites.feed.filters.exclude_everyone);
        click(&mut rt, "inbox-saved", 0.6);
        assert_eq!(rt.state.favorites.feed.tab, Tab::Saved);
        assert!(rt.find("favorites-files").is_some());
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        rt.frame(0.7);
        assert!(!rt.state.favorites.open);
    }

    #[test]
    fn escape_dismisses_filters_before_the_inbox() {
        let mut rt = scene("chat-mentions");
        click(&mut rt, "inbox-filter", 0.1);
        click(&mut rt, "mention-filter-0", 0.2);
        assert!(rt.state.favorites.feed.menu);
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        rt.frame(0.3);
        assert!(!rt.state.favorites.feed.menu);
        assert!(rt.state.favorites.open);
        assert!(rt.state.favorites.feed.filters.exclude_everyone);
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        rt.frame(0.4);
        assert!(!rt.state.favorites.open);
    }

    #[test]
    fn switching_or_closing_invalidates_requests() {
        let mut rt = scene("chat-mentions");
        let s = &mut rt.state;
        let request = s.favorites.request;
        let hits = s.favorites.feed.hits.clone();
        s.select_tab(Tab::Unread);
        s.receive_inbox(request, Some(hits.clone()));
        assert!(s.favorites.feed.hits.is_empty());
        s.select_tab(Tab::Mentions);
        let request = s.favorites.request;
        s.favorites.close();
        s.receive_inbox(request, Some(hits));
        assert!(s.favorites.feed.hits.is_empty());
        assert!(!s.favorites.open);
    }

    #[test]
    fn missing_thread_supports_context_and_dismissal_without_channel_ack() {
        let mut rt = scene("chat-mentions");
        rt.update(|s, _| s.favorites.feed.hits[0].channel_id = "999".into());
        rt.frame(0.1);
        let (ids, targets) = rt.state.mention_targets();
        assert_eq!(ids, ["904"]);
        assert!(targets.is_empty());
        click(&mut rt, "inbox-jump-904", 0.2);
        let mut hits = rt.state.favorites.feed.hits.clone();
        hits.push(SearchHit {
            channel_id: "999".into(),
            message: chat::sample("903", "Antes"),
        });
        rt.update(move |s, _| s.receive_inbox(s.favorites.request, Some(hits)));
        rt.frame(0.3);
        assert_eq!(
            rt.state.favorites.feed.context.as_ref().unwrap().1[0]
                .message
                .id,
            "903"
        );
        assert_eq!(rt.state.favorites.feed.hits.len(), 1);
        click(&mut rt, "remove-mention-904", 0.4);
        assert_eq!(rt.state.favorites.feed.removing, ["904"]);
        rt.state
            .receive_inbox(rt.state.favorites.request, Some(vec![]));
        assert!(rt.state.favorites.feed.hits.is_empty());
    }

    #[test]
    fn marking_mentions_as_read_targets_channels_with_hidden_indicators() {
        let mut rt = scene("chat-mentions");
        let s = &mut rt.state;
        let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(places),
            ..
        } = &mut s.session
        else {
            panic!("expected a live directory");
        };
        let channel = places.communities[0]
            .channels
            .iter_mut()
            .find(|c| c.id == "102")
            .unwrap();
        channel.seen = "903".into();
        channel.last = "905".into();
        channel.unread_mentions = 1;
        assert_eq!((channel.unread, channel.mentions), (false, 0));
        assert_eq!(s.badge_count(), 1);

        let (ids, targets) = s.mention_targets();
        assert_eq!(ids, ["904"]);
        assert_eq!(targets["102"], "904");
    }

    #[test]
    fn bulk_read_does_not_clear_a_newer_badge() {
        let mut rt = scene("chat-unreads");
        let s = &mut rt.state;

        let hit = s
            .favorites
            .feed
            .hits
            .iter_mut()
            .find(|h| h.channel_id == "106")
            .unwrap();
        hit.message.id = "902".into();
        let (ids, targets) = s.mention_targets();
        assert!(ids.contains(&"902".to_string()));
        assert_eq!(targets["106"], "902", "ordinary chat after the mention");
        assert_eq!(targets["100"], "904");

        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(places),
            ..
        } = &mut s.session
        {
            places.communities[0].channels[3].mentions = 2;
            places.communities[0].channels[3].unread_mentions = 2;
        }
        let (_, targets) = s.mention_targets();
        assert!(
            !targets.contains_key("106"),
            "a newer mention the feed lacks"
        );

        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(places),
            ..
        } = &mut s.session
        {
            places.communities[0].channels[3].mentions = 1;
            places.communities[0].channels[3].unread_mentions = 1;
        }
        s.favorites.feed.filters.exclude_roles = true;
        let (_, targets) = s.mention_targets();
        assert!(
            !targets.contains_key("106"),
            "a filtered mention may be newer"
        );

        let dm = if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(places),
            ..
        } = &mut s.session
        {
            let dm = &mut places.direct[0];
            dm.mentions = 1;
            dm.unread_mentions = 1;
            dm.seen = "1".into();
            dm.last = "905".into();
            dm.id.clone()
        } else {
            unreachable!()
        };
        s.favorites.feed.hits.push(SearchHit {
            channel_id: dm.clone(),
            message: chat::sample("904", "Oi"),
        });
        let (_, targets) = s.mention_targets();
        assert_eq!(targets[&dm], "904", "direct messages have no role pings");
    }

    #[test]
    fn failed_removal_keeps_the_mention() {
        let mut rt = scene("chat-mentions");
        let s = &mut rt.state;
        s.read_mentions();
        s.receive_inbox(s.favorites.request, None);
        assert!(s.favorites.error.is_some());
        assert_eq!(s.favorites.feed.hits.len(), 1);
        s.read_mentions();
        s.receive_inbox(s.favorites.request, Some(vec![]));
        assert!(s.favorites.feed.hits.is_empty());
    }
}
