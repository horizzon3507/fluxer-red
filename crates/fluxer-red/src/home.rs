//! The communities, their channels and the direct messages.

pub mod stars;

use std::{borrow::Cow, collections::HashMap, rc::Rc, time::Duration};

use fluxer_red_net::{Channel, Community, Directory};
use rune::{Cx, El, ScrollSpec, Tx, col, memo, row, text};
use rune_kit::{
    Kit,
    shell::{PaneState, Sidebar, SidebarPeek, SidebarRow, SidebarToggle, SplitView, Toolbar},
};

use crate::{
    alerts::count,
    app::State,
    avatars, chat, glyphs, login, people,
    prefs::DmPreviewMode,
    profile::ProfileSeed,
    session::Account,
    settings::{self, loudness, profile::status_dot},
    social,
};

/// A list that opened under a resting pointer would close with the press meant to open it.
const NO_HOVER: Duration = Duration::from_secs(24 * 60 * 60);

/// With less than this, only one of the lists fits beside the page.
const PAGE_MIN: f32 = 260.0;

const CATEGORY: u64 = 4;
const VOICE: u64 = 2;
pub const LINK: u64 = 998;
pub const GROUP: u64 = 3;
const NOTES: u64 = 999;
const RAIL: f32 = 72.0;
const TILE: f32 = 44.0;

/// What is on the screen. It can name places that are gone, which count as nothing.
pub struct Home {
    pub exploring: bool,
    pub members_open: bool,
    /// The open community, or `None` for direct messages.
    community: Option<String>,
    /// The channel last open in each community, with direct messages under `None`.
    channels: HashMap<Option<String>, String>,
    pub stars: stars::Stars,
    pane: PaneState,
    collapsed: std::collections::BTreeSet<String>,
    collapsed_revision: u64,
}

impl Home {
    pub fn new() -> Self {
        Self {
            exploring: false,
            members_open: false,
            stars: Default::default(),
            community: None,
            channels: HashMap::new(),
            collapsed: Default::default(),
            collapsed_revision: 0,
            pane: PaneState::new(392.0).range(240.0, 420.0),
        }
    }

    /// Forgets where one account was, for the next one.
    pub fn forget(&mut self) {
        self.exploring = false;
        self.members_open = false;
        self.community = None;
        self.stars = Default::default();
        self.channels.clear();
        if !self.collapsed.is_empty() {
            self.collapsed.clear();
            self.collapsed_revision += 1;
        }
    }

    pub fn go_to(&mut self, community: Option<String>) {
        self.exploring = false;
        self.members_open = false;
        self.stars.active = false;
        self.community = community;
    }

    /// Opens a channel of the community on the screen, which isn't the chosen one if that is gone.
    pub fn open(&mut self, community: Option<String>, channel: String) {
        self.exploring = false;
        self.members_open = false;
        self.stars.active = false;
        self.channels.insert(community.clone(), channel);
        self.community = community;
        // In a narrow window the list floats over the page.
        self.pane.end_peek();
    }

    pub fn explore(&mut self) {
        self.stars.active = false;
        self.members_open = false;
        self.exploring = true;
        self.pane.end_peek();
    }

    pub fn toggle_list(&mut self) {
        self.pane.toggle();
    }

    pub fn open_members(&mut self) {
        self.members_open = true;
        self.pane.end_peek();
    }

    pub fn community<'a>(&self, directory: &'a Directory) -> Option<&'a Community> {
        if self.exploring {
            return None;
        }
        if self.stars.active {
            let id = self.stars.selected.as_ref()?;
            return directory
                .communities
                .iter()
                .find(|c| c.channels.iter().any(|ch| ch.id == *id));
        }
        let id = self.community.as_ref()?;
        directory.communities.iter().find(|c| c.id == *id)
    }

    pub fn selection<'a>(
        &self,
        directory: &'a Directory,
    ) -> (Option<&'a Community>, Option<&'a Channel>) {
        if self.exploring {
            return (None, None);
        }
        if self.stars.active {
            if let Some(id) = &self.stars.selected {
                for c in &directory.communities {
                    if let Some(channel) = c.channels.iter().find(|ch| ch.id == *id) {
                        return (Some(c), (!self.members_open).then_some(channel));
                    }
                }
                let direct = directory.direct.iter().find(|ch| ch.id == *id);
                return (None, direct.filter(|_| !self.members_open));
            }
            return (None, None);
        }
        let community = self.community(directory);
        let list = community.map_or(&directory.direct, |c| &c.channels);
        let key = if community.is_some() {
            &self.community
        } else {
            &None
        };
        let channel = (!self.members_open)
            .then(|| {
                let id = self.channels.get(key)?;
                list.iter().find(|c| c.id == *id)
            })
            .flatten();
        (community, channel)
    }
}

pub fn view(
    s: &State,
    account: &Account,
    directory: &Directory,
    online: bool,
    k: &Kit,
    cx: &mut Cx<State>,
) -> El {
    let (community, channel) = s.home.selection(directory);
    let seen = s.seen_channel_in(community.is_some(), channel);
    let members_open = s.home.members_open && community.is_some_and(|c| c.can_view_members_page);
    let exploring = s.home.exploring;
    let starred = s.home.stars.active;
    let welcome = starred && channel.is_none();
    let friends_open = !exploring && !starred && community.is_none() && s.social.friends_open;
    let window = cx.window_width();
    let mut sidebar = s.home.pane;
    let mut members = s.people.pane;
    fit_panes(window, &mut sidebar, &mut members);
    let width = window - sidebar.shown_width();
    let narrow = width - members.width() < PAGE_MIN;
    let listed = channel.is_some_and(|c| people::has_list(c, community.is_some()));
    // SplitView sizes its toolbar around a 28 pt control. Grow the chrome
    // to 36 pt without rescaling the contents of the panes.
    let chrome = k.with_text_scale(k.text_scale() + 8. / 28.);
    let title = if members_open {
        "Membros".to_owned()
    } else {
        channel.map_or_else(
            || place_name(community).to_owned(),
            |c| channel_name(c, community.is_some()),
        )
    };
    let side = col()
        .w_full()
        .h_full()
        .fill(k.c.page)
        .child(
            row()
                .key("places")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(rail(s, directory, community, seen, k))
                .child(
                    col()
                        .key("list")
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .child(if exploring {
                            crate::discovery::sidebar(k)
                        } else if starred {
                            stars::sidebar(
                                s,
                                directory,
                                k,
                                rune_kit::shell::toolbar_height(&chrome),
                            )
                        } else {
                            channels(
                                s,
                                directory,
                                community,
                                channel,
                                online,
                                members_open,
                                seen,
                                k,
                                rune_kit::shell::toolbar_height(&chrome),
                                cx,
                            )
                        }),
                ),
        )
        .child(account_bar(s, account, community, online, k));
    let mut heading = row().items_center().gap(8.).min_w(0.);
    if members_open {
        heading = heading.child(rune::icon(&glyphs::USERS, 22.).color(k.c.text_muted));
    } else if let (Some(_), Some(ch)) = (community, channel) {
        heading = heading.child(rune::icon(channel_icon(ch.kind), 22.).color(k.c.text_muted));
    }
    heading = heading.child(
        text(
            title
                .trim_start_matches("# ")
                .trim_start_matches("    ↳ ")
                .to_owned(),
        )
        .key("title")
        .font(k.ty.body_medium)
        .color(k.c.text_base)
        .truncate(),
    );
    if community.is_some()
        && width >= 800.
        && let Some(ch) = channel.filter(|ch| !ch.topic.is_empty())
    {
        heading = heading
            .child(row().w(4.).h(4.).radius(2.).fill(k.c.layer_03))
            .child(
                text(ch.topic.replace(['\r', '\n'], " "))
                    .key("topic")
                    .min_w(0.)
                    .max_w(width - 600.)
                    .font(k.ty.ui_compact)
                    .color(k.c.text_muted)
                    .truncate(),
            );
    }
    let mut toolbar = Toolbar::new().label(title.clone()).leading(heading);
    let mut trailing = Vec::new();
    if let Some(channel) =
        channel.filter(|_| (s.own.is_some() || community.is_some()) && !friends_open)
    {
        let place = community.map_or("", |c| &c.id);
        trailing.push(loudness::button(place, channel, k));
    }
    if let Some(ch) = channel.filter(|_| !friends_open) {
        trailing.push(crate::pins::button(s, k));
        trailing.extend(stars::header_button(s, ch, k));
    }
    if listed && !friends_open {
        trailing.push(people::button(s, narrow, k));
    }
    if s.chat.is_some() && !friends_open && !members_open {
        trailing.push(crate::search::button(s, width > 620., k));
    }
    if !welcome && !friends_open {
        trailing.push(crate::favorites::button(s, k));
    }
    if !trailing.is_empty() {
        toolbar = toolbar.trailing(
            row()
                .gap(if width < 520. { 0. } else { 8. })
                .items_center()
                .children(trailing),
        );
    }
    let page = if let Some(community) = community.filter(|_| members_open) {
        crate::members_page::view(
            s,
            community,
            if width < PAGE_MIN { window } else { width },
            k,
            cx,
        )
    } else if exploring {
        let overlay = !sidebar.is_open() || width < PAGE_MIN;
        let inset = if overlay {
            cx.titlebar_inset() + 52.
        } else {
            16.
        };
        crate::discovery::page(s, if overlay { window } else { width }, window, k, inset)
    } else if welcome {
        stars::welcome(s, k)
    } else if s.people_cover() && !friends_open && !s.search.open {
        people::view(s, k)
    } else if friends_open {
        let friends = social::friends_view(s, directory, k, width, window);
        if sidebar.is_open() && width >= PAGE_MIN {
            friends
        } else {
            col()
                .w_full()
                .h_full()
                .pt(48.)
                .child(friends.grow(1.).min_h(0.))
        }
    } else {
        let chat = main(s, account, community, channel, k, cx.is_reduced_motion());
        if s.search.open && width >= PAGE_MIN + crate::search::WIDTH {
            row()
                .w_full()
                .h_full()
                .pr(crate::search::WIDTH)
                .child(chat.grow(1.).min_w(0.))
        } else {
            chat
        }
    };
    let mut split = SplitView::new(page);
    if !friends_open && !welcome && !exploring {
        split = split.toolbar(toolbar);
    }
    if listed && !members_open && !friends_open && !exploring && !s.people_cover() && !s.search.open
    {
        split = split.inspector(
            &members,
            |s: &mut State| &mut s.people.pane,
            people::view(s, k),
        );
    }
    if sidebar.is_open() && width >= PAGE_MIN {
        split = split.hide_sidebar_toggle();
    }
    split
        .sidebar(&sidebar, |s: &mut State| &mut s.home.pane, side)
        .titlebar(false)
        .flat_main(true)
        .background(Some(k.c.bg_base))
        .sidebar_padding(0., 0.)
        .titlebar_inset(cx.titlebar_inset())
        .main_min_width(PAGE_MIN)
        .sidebar_toggle(
            SidebarToggle::new()
                .in_header()
                .labels("Mostrar a lista", "Esconder a lista"),
        )
        .sidebar_peek(SidebarPeek::new().toggle_delay(NO_HOVER))
        .reduced_motion(cx.is_reduced_motion())
        .region_labels("Comunidades e canais", "Quem está aqui")
        .grip_labels(
            "Mudar a largura da lista",
            "Mudar a largura da lista de pessoas",
        )
        .build(&chrome)
        .chain_on_layout_tx(|s: &mut State, [_, _, width, _], _| {
            fit_panes(width, &mut s.home.pane, &mut s.people.pane);
        })
}

// Use the same dimensions in the first frame and in SplitView's subsequent input handlers.
fn fit_panes(width: f32, sidebar: &mut PaneState, members: &mut PaneState) {
    let compact = width < sidebar.default_width() + members.default_width() + PAGE_MIN;
    for (pane, small) in [(sidebar, 300.), (members, 240.)] {
        let default = pane.default_width();
        if !pane.is_resizing() && (pane.width() == default || pane.width() == small) {
            pane.set_width(if compact { small } else { default });
        }
    }
}

fn rail_key<'a>(
    s: &'a State,
    open: Option<&'a Community>,
    seen: Option<&'a str>,
    k: &Kit,
) -> impl std::hash::Hash + Eq + use<'a> {
    (
        s.directory_revision,
        s.avatars.icon_revision(),
        seen,
        (s.prefs.now, k.dark),
        (
            s.home.exploring,
            s.discovery.disabled,
            s.home.stars.active,
            open.map(|c| c.id.as_str()),
        ),
    )
}

fn rail(
    s: &State,
    directory: &Directory,
    open: Option<&Community>,
    seen: Option<&str>,
    k: &Kit,
) -> El {
    let starred = s.home.stars.active;
    memo("rail", rail_key(s, open, seen, k), || {
        let direct = tile(
            "direct",
            "Mensagens diretas",
            !starred && !s.home.exploring && open.is_none(),
            true,
            crate::alerts::unread_except(&directory.direct, seen),
            None,
            None,
            k,
        );
        let tiles = directory.communities.iter().map(|c| {
            let selected = !starred && open.is_some_and(|open| open.id == c.id);
            let unread = crate::alerts::unread_except(&c.channels, seen);
            let asset = avatars::community_asset(c);
            memo(
                format!("community-{}", c.id),
                (
                    s.prefs.now,
                    k.dark,
                    selected,
                    unread,
                    &c.name,
                    c.available,
                    &c.icon,
                    s.avatars.version(asset.as_ref()),
                ),
                || {
                    tile(
                        &format!("community-{}", c.id),
                        place_name(Some(c)),
                        selected,
                        c.available,
                        unread,
                        Some(c.id.clone()),
                        avatars::tile_icon(s, c, selected),
                        k,
                    )
                    .on_secondary_press({
                        let id = c.id.clone();
                        move |s: &mut State, _, _| s.open_loudness(&id, None)
                    })
                },
            )
        });
        let join_invite = rail_dashed(
            "join-invite",
            "Usar convite de servidor",
            &glyphs::PLUS,
            22.,
            |s: &mut State, tx: &mut Tx| s.open_invite_modal(tx),
            k,
        );
        let download = rail_dashed(
            "rail-download",
            "Baixar aplicativos",
            &glyphs::DOWNLOAD_SIMPLE,
            20.,
            |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url("https://fluxer.com/download");
            },
            k,
        );
        let help = rail_dashed(
            "rail-help",
            "Ajuda",
            &glyphs::QUESTION_MARK,
            20.,
            |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url("https://fluxer.com/help");
            },
            k,
        );
        col()
            .w(RAIL)
            .border_sides([0., 1., 0., 0.], k.c.border_muted)
            .h_full()
            .shrink_by(0.0)
            .scroll(ScrollSpec::default())
            .role("list")
            .label("Comunidades")
            .focus_group()
            .items_center()
            .gap(10.0)
            .py(6.0)
            .child(direct)
            .children((!s.prefs.now.hide_favorites).then(|| stars::button(starred, k)))
            .child(row().w(32.).h(1.).fill(k.c.border_base))
            .children(tiles)
            .children(
                (!s.discovery.disabled).then(|| crate::discovery::button(s.home.exploring, k)),
            )
            .child(join_invite)
            .child(download)
            .child(help)
    })
}

fn rail_dashed(
    key: &'static str,
    label: &'static str,
    glyph: &'static rune::Icon,
    size: f32,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
    k: &Kit,
) -> El {
    col()
        .key(key)
        .w(TILE)
        .h(TILE)
        .shrink_by(0.0)
        .center()
        .radius(TILE / 2.)
        .border(1.5, k.c.border_base)
        .border_dash(4., 4.)
        .role("listitem")
        .label(label)
        .help(label)
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .on_press(on_press)
        .child(rune::icon(glyph, size).color(k.c.text_base))
}

#[allow(clippy::too_many_arguments)]
fn tile(
    key: &str,
    name: &str,
    selected: bool,
    available: bool,
    (unread, mentions): (bool, u64),
    place: Option<String>,
    picture: Option<El>,
    k: &Kit,
) -> El {
    let mut label = name.to_owned();
    if !available {
        label.push_str(", fora do ar");
    }
    match mentions {
        0 if unread => label.push_str(", não lida"),
        0 => {}
        1 => label.push_str(", 1 menção"),
        _ => label.push_str(&format!(", {mentions} menções")),
    }
    let content = picture.unwrap_or_else(|| {
        if place.is_none() {
            rune::icon(&glyphs::CHAT_CIRCLE, 26.).color(if selected {
                k.c.white
            } else {
                k.c.text_base
            })
        } else {
            text(initials(name)).font(k.ty.body).color(if selected {
                k.c.white
            } else {
                rune::Color::srgb(if k.dark { 0xf4f4f6 } else { 0x22252a })
            })
        }
    });
    let indicator = if selected { 40. } else { 8. };
    let tile = col()
        .key(key.to_owned())
        .w(TILE)
        .h(TILE)
        .shrink_by(0.0)
        .center()
        .radius(if selected { 14. } else { TILE / 2. })
        .fill(if selected {
            rune::Color::srgb(0x413cdd)
        } else {
            k.c.layer_02
        })
        .children(
            (selected || (place.is_some() && (unread || mentions > 0))).then(|| {
                row()
                    .w(8.)
                    .h(indicator)
                    .radius(4.)
                    .absolute(-18., (TILE - indicator) / 2.)
                    .fill(k.c.text_base)
                    .a11y_hidden()
            }),
        )
        .opacity(if available { 1.0 } else { 0.5 })
        .role("listitem")
        .a11y_selected(selected)
        .label(label.clone())
        .help(label)
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if place.is_some() {
                s.social.friends_open = false;
            }
            s.home.go_to(place.clone());
            s.follow_home(tx);
        })
        .child(content);
    let mark = if mentions > 0 {
        row()
            .h(26.0)
            .min_w(26.0)
            .border(3., k.c.page)
            .px(5.0)
            .center()
            .radius(9.0)
            .fill(crate::theme::badge_red(k))
            .child(text(count(mentions)).font(k.ty.ui_medium).color(k.c.white))
    } else {
        return tile;
    };
    // In the corner, over the edge.
    tile.child(
        mark.key("mark")
            .pin(None, None, Some(-4.0), Some(-4.0))
            .a11y_hidden(),
    )
}

fn channel_icon(kind: u64) -> &'static rune::Icon {
    match kind {
        VOICE => &glyphs::SPEAKER_HIGH,
        LINK => &glyphs::LINK,
        NOTES => &glyphs::NOTE_PENCIL,
        10..=12 => &glyphs::ARROW_BEND_DOWN_RIGHT,
        _ => &glyphs::HASH,
    }
}

fn shortcut_keycaps(k: &Kit) -> El {
    let fill = if k.dark {
        k.c.layer_02
    } else {
        rune::Color::srgb(0x2c2e33)
    };
    let keycap = |label: &'static str| {
        row()
            .h(20.)
            .min_w(20.)
            .px(5.)
            .radius(4.)
            .fill(fill)
            .center()
            .child(text(label).font(k.ty.small_medium).color(k.c.white))
    };
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    row()
        .items_center()
        .gap(4.)
        .a11y_hidden()
        .child(keycap(modifier))
        .child(keycap("K"))
}

fn dm_heading(k: &Kit) -> El {
    row()
        .key("dm-heading")
        .h(44.)
        .w_full()
        .px(8.)
        .items_center()
        .border_sides([1., 0., 0., 0.], k.c.border_muted)
        .child(
            text("Mensagens diretas")
                .font(k.ty.small_medium)
                .color(k.c.text_muted)
                .grow(1.)
                .min_w(0.)
                .truncate(),
        )
        .child(
            rune_kit::IconButton::from_el(rune::icon(&glyphs::PLUS, 16.).color(k.c.icon_muted))
                .variant(rune_kit::IconButtonVariant::Ghost)
                .label("Nova mensagem direta")
                .help("Nova mensagem direta")
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.open_friends(tx);
                    s.select_all_friends(tx);
                })
                .build(k)
                .key("new-dm")
                .no_focus_follows(),
        )
}

fn sidebar_key<'a>(
    s: &'a State,
    community: Option<&'a Community>,
    open: Option<&'a Channel>,
    online: bool,
    members_open: bool,
    seen: Option<&'a str>,
    k: &Kit,
) -> impl std::hash::Hash + Eq + use<'a> {
    (
        s.directory_revision,
        s.channel_rules_revision,
        s.home.collapsed_revision,
        if community.is_none() {
            (s.avatars.avatar_revision(), s.dm_preview_revision)
        } else {
            (0, 0)
        },
        seen,
        (s.prefs.now, k.dark),
        (
            community.map(|c| c.id.as_str()),
            open.map(|c| c.id.as_str()),
            community.is_none() && s.social.friends_open,
            members_open,
            online,
        ),
    )
}

#[allow(clippy::too_many_arguments)]
fn channels(
    s: &State,
    directory: &Directory,
    community: Option<&Community>,
    open: Option<&Channel>,
    online: bool,
    members_open: bool,
    seen: Option<&str>,
    k: &Kit,
    header_height: f32,
    cx: &Cx<State>,
) -> El {
    let list = community.map_or(&directory.direct, |c| &c.channels);
    let friends_open = community.is_none() && s.social.friends_open;
    let version = sidebar_key(s, community, open, online, members_open, seen, k);
    memo("sidebar", version, || {
        if let Some(rules) = s
            .own
            .as_ref()
            .and_then(|own| own.rules.get(community.map_or("", |c| &c.id)))
        {
            cx.clock_generation();
            let now = jiff::Timestamp::now();
            if let Some(expiry) = rules
                .channels
                .values()
                .filter(|r| r.muted)
                .filter_map(|r| r.until.parse::<jiff::Timestamp>().ok())
                .filter(|end| *end > now)
                .min()
            {
                cx.wake_at_unix(expiry.as_millisecond().saturating_add(1));
            }
        }
        let mut channel_kit = k.clone();
        channel_kit.c.text_muted = k.c.text_faint;
        channel_kit.c.text_base = k.c.text_faint;
        let mut unread_kit = k.clone();
        unread_kit.c.text_muted = k.c.text_base;
        channel_kit.c.pressed = k.c.layer_03;
        let mut side = Sidebar::new()
            .header_padding(0., 8.)
            .header(if community.is_none() {
                row()
                    .key("place")
                    .h(header_height)
                    .w_full()
                    .px(8.)
                    .items_center()
                    .gap(8.)
                    .border_sides([0., 0., 1., 0.], k.c.border_muted)
                    .label("Navegação rápida")
                    .role("button")
                    .focusable(true)
                    .hover(k.c.layer_02)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.social.quick = Some(Default::default());
                        tx.focus_when_shown("quick-search", true);
                    })
                    .child(
                        text("Navegação rápida")
                            .font(k.ty.ui_compact)
                            .color(k.c.text_muted)
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(shortcut_keycaps(k))
            } else {
                row()
                    .key("place")
                    .w_full()
                    .h(header_height)
                    .pl(8.)
                    .pr(8.)
                    .items_center()
                    .border_sides([0., 0., 1., 0.], k.c.border_muted)
                    .window_drag()
                    .child(
                        text(place_name(community))
                            .grow(1.)
                            .min_w(0.)
                            .font(k.ty.body_medium)
                            .color(k.c.text_base)
                            .truncate(),
                    )
                    .children(community.map(|comm| {
                        let id = comm.id.clone();
                        glyphs::button(&glyphs::CARET_DOWN, "Configurações da comunidade", k)
                            .on_press(move |s: &mut State| s.open_loudness(&id, None))
                            .build(k)
                            .key("community-settings")
                    }))
            });
        let mut leading = Vec::new();
        if community.is_some_and(|c| c.can_view_members_page) {
            leading.push((
                k.text_size(34.) + 20.,
                col()
                    .key("community-members-wrap")
                    .w_full()
                    .pt(8.)
                    .pb(8.)
                    .mb(4.)
                    .border_sides([0., 0., 1., 0.], k.c.border_muted)
                    .child(
                        SidebarRow::new("Membros")
                            .selected(members_open)
                            .avatar(rune::icon(&glyphs::USERS, 18.).color(k.c.text_faint))
                            .height(k.text_size(34.))
                            .title_style(rune::TextStyle {
                                weight: 500.,
                                ..k.ty.body
                            })
                            .on_select(State::open_members_page)
                            .build(&channel_kit)
                            .key("community-members")
                            .no_focus_follows(),
                    ),
            ));
        }
        if community.is_none() {
            let incoming = social::pending_incoming(directory);
            let nav_icon = |glyph: &'static rune::Icon, active: bool| {
                col()
                    .size(32., 32.)
                    .radius(16.)
                    .fill(if active {
                        rune::Color::srgb(0x413cdd)
                    } else {
                        k.c.layer_02
                    })
                    .shrink_by(0.)
                    .center()
                    .child(rune::icon(glyph, 18.).color(if active {
                        k.c.white
                    } else {
                        k.c.icon_base
                    }))
            };
            leading.push((8., row().key("friends-inset").h(8.)));
            let mut friends = SidebarRow::new("Amigos")
                .avatar(nav_icon(&glyphs::USERS_THREE, friends_open))
                .height(40.)
                .title_style(k.ty.body_medium)
                .selected(friends_open)
                .on_select(|s: &mut State, tx: &mut Tx| s.open_friends(tx));
            if incoming > 0 {
                friends = friends.trailing(social::pending_badge(incoming, k));
            }
            let mut line = friends.build(k).key("friends-row").pl(12.).gap(14.);
            if friends_open && !k.dark {
                line = line.fill(k.c.layer_02);
            }
            leading.push((40., line));
            for channel in list.iter().filter(|c| c.kind == NOTES) {
                let id = channel.id.clone();
                let active = !friends_open && open.is_some_and(|ch| ch.id == channel.id);
                let mut row = SidebarRow::new(channel_name(channel, false))
                    .avatar(nav_icon(&glyphs::NOTE_PENCIL, active))
                    .height(40.)
                    .title_style(k.ty.body_medium)
                    .selected(active)
                    .on_select(move |s: &mut State, tx: &mut Tx| {
                        s.social.friends_open = false;
                        s.home.open(None, id.clone());
                        s.follow_home(tx);
                    })
                    .build(k)
                    .key(format!("channel-{}", channel.id))
                    .pl(12.)
                    .gap(14.)
                    .focus_ring(2.0, -2.0, k.c.border_focus);
                if active && !k.dark {
                    row = row.fill(k.c.layer_02);
                }
                let row = stars::with_menu(row, channel, String::new(), s.prefs.now.hide_favorites);
                leading.push((40., row));
            }
            leading.push((
                40.,
                SidebarRow::new("Premium")
                    .avatar(nav_icon(&glyphs::ATOM, false))
                    .height(40.)
                    .title_style(k.ty.body_medium)
                    .on_select(|_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url("https://fluxer.com/plutonium");
                    })
                    .build(k)
                    .key("dm-premium")
                    .pl(12.)
                    .gap(14.)
                    .no_focus_follows(),
            ));
            leading.push((10., row().key("dm-inset").h(10.)));
            leading.push((44., dm_heading(k)));
        }
        // Blood emits each category followed by all its channels and threads,
        // including threads whose immediate parent isn't in the list.
        let mut collapsed = false;
        let height = k.text_size(if community.is_some() { 34. } else { 42. });
        let mut rows = Vec::new();
        for (i, channel) in list.iter().enumerate() {
            if community.is_none() && channel.kind == NOTES {
                continue;
            }
            let active = open.is_some_and(|ch| ch.id == channel.id);
            let unread = crate::alerts::unread_except([channel], seen);
            let category = channel.kind == CATEGORY;
            if category {
                collapsed = s.home.collapsed.contains(&channel.id);
            } else if collapsed && !active && unread == (false, 0) {
                continue;
            }
            let kind = if category { "category" } else { "channel" };
            let row_height = if category {
                32.
            } else if community.is_none() && dm_preview(s, channel, unread.0).is_some() {
                k.text_size(50.)
            } else {
                height
            };
            rows.push((
                i,
                format!("{kind}-{}", channel.id),
                row_height,
                active,
                unread,
                collapsed,
            ));
        }
        let community_index = community.and_then(|c| {
            directory
                .communities
                .iter()
                .position(|entry| entry.id == c.id)
        });
        let leading = Rc::new(leading);
        let keys_leading = Rc::clone(&leading);
        let heights_leading = Rc::clone(&leading);
        let labels_leading = Rc::clone(&leading);
        let rows = Rc::new(rows);
        let keys = Rc::clone(&rows);
        let heights = Rc::clone(&rows);
        let labels = Rc::clone(&rows);
        let selected = if friends_open {
            Some("friends-row".to_owned())
        } else if members_open && community.is_some_and(|c| c.can_view_members_page) {
            Some("community-members-wrap".to_owned())
        } else {
            open.map(|channel| format!("channel-{}", channel.id))
        };
        let row_count = leading.len() + rows.len();
        let row_kit = k.clone();
        let list = col()
            .key("sidebar-list")
            .role("list")
            .label("Canais")
            .focus_group()
            .focus_follows()
            .reveal_selected(true)
            .virtual_selected_row(selected.as_deref())
            .w_full()
            .px(8.)
            .growth(rune::GrowthSpec::default())
            .instant_changes()
            .virtual_rows(
                row_count + 1,
                height,
                move |_: &State, i| {
                    if let Some((_, el)) = keys_leading.get(i) {
                        Cow::Owned(el.key_ref().unwrap().to_owned())
                    } else if let Some(entry) = keys.get(i - keys_leading.len()) {
                        Cow::Owned(entry.1.clone())
                    } else {
                        Cow::Borrowed("sidebar-bottom-inset")
                    }
                },
                move |s: &State, i| {
                    if let Some((_, el)) = leading.get(i) {
                        return el.clone();
                    }
                    let Some(&(index, _, height, active, unread, collapsed)) =
                        rows.get(i - leading.len())
                    else {
                        return row().h(8.);
                    };
                    let Some(directory) = s.directory() else {
                        return row();
                    };
                    let community = community_index.and_then(|i| directory.communities.get(i));
                    let Some(channel) = community
                        .map_or(&directory.direct, |c| &c.channels)
                        .get(index)
                    else {
                        return row();
                    };
                    let k = &row_kit;
                    if channel.kind == CATEGORY {
                        let name = channel_name(channel, community.is_some());
                        let id = channel.id.clone();
                        let closed = collapsed;
                        row()
                            .key(format!("category-{id}"))
                            .w_full()
                            .h(32.)
                            .px(8.)
                            .items_center()
                            .role("button")
                            .label(name.clone())
                            .expanded(!closed)
                            .focus_ring(2., -2., k.c.border_focus)
                            .on_press(move |s: &mut State, _: &mut Tx| {
                                if !s.home.collapsed.remove(&id) {
                                    s.home.collapsed.insert(id.clone());
                                }
                                s.home.collapsed_revision += 1;
                            })
                            .focusable(true)
                            .no_focus_follows()
                            .child(
                                text(name)
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_muted)
                                    .grow(1.)
                                    .min_w(0.)
                                    .truncate(),
                            )
                            .child(
                                rune::icon(
                                    if closed {
                                        &glyphs::CARET_RIGHT
                                    } else {
                                        &glyphs::CARET_DOWN
                                    },
                                    16.,
                                )
                                .color(k.c.text_muted),
                            )
                    } else {
                        let muted = s.is_muted(community.map_or("", |c| &c.id), channel);
                        let preview = if community.is_none() {
                            dm_preview(s, channel, unread.0)
                        } else {
                            None
                        };
                        memo(
                            format!("channel-{}", channel.id),
                            (
                                s.directory_revision,
                                s.prefs.now,
                                k.dark,
                                active,
                                friends_open,
                                muted,
                                unread,
                                preview.as_deref(),
                                if community.is_none() {
                                    s.avatars.avatar_revision()
                                } else {
                                    0
                                },
                            ),
                            || {
                                let name = channel_name(channel, community.is_some());
                                let (id, url) = (channel.id.clone(), channel.url.clone());
                                let place = community.map(|c| c.id.clone());
                                let link = channel.kind == LINK;
                                let mut item =
                                    SidebarRow::new(sidebar_channel_title(channel, &name))
                                        .height(height)
                                        .title_style(rune::TextStyle {
                                            weight: 500.,
                                            ..k.ty.body
                                        })
                                        .selected(!friends_open && active)
                                        .on_select(move |s: &mut State, tx: &mut Tx| {
                                            if !link {
                                                s.social.friends_open = false;
                                                s.home.open(place.clone(), id.clone());
                                                s.follow_home(tx);
                                            } else if url.starts_with("https://")
                                                || url.starts_with("http://")
                                            {
                                                let _ = tx.open_url(&url);
                                            }
                                        });
                                if community.is_none() && channel.kind != NOTES {
                                    let asset = (channel.people.len() == 1)
                                        .then(|| avatars::person_asset(&channel.people[0]))
                                        .flatten();
                                    let rel = if channel.kind == 1 && channel.people.len() == 1 {
                                        social::relationship_of(directory, &channel.people[0].id)
                                    } else {
                                        None
                                    };
                                    item = item.avatar(social::with_status(
                                        avatars::face(s, asset, &name, 32., k),
                                        rel,
                                        32.,
                                        k.c.page,
                                        k,
                                    ));
                                } else {
                                    item = item.avatar(
                                        rune::icon(channel_icon(channel.kind), 20.).color(
                                            if active || unread.0 {
                                                k.c.text_base
                                            } else {
                                                k.c.text_faint
                                            },
                                        ),
                                    );
                                }
                                if active
                                    && let Some(comm) = community
                                    && comm.available
                                    && can_open(channel)
                                {
                                    let name = comm.name.clone();
                                    let comm_id = comm.id.clone();
                                    let invite_id = channel.id.clone();
                                    let settings_id = channel.id.clone();
                                    let action =
                                        |glyph: &'static rune::Icon, label: &'static str| {
                                            rune_kit::IconButton::from_el(
                                                rune::icon(glyph, 16.).color(k.c.text_base),
                                            )
                                            .variant(rune_kit::IconButtonVariant::Ghost)
                                            .label(label)
                                            .help(label)
                                        };
                                    item = item.trailing(
                                        row()
                                            .items_center()
                                            .gap(2.)
                                            .child(
                                                action(&glyphs::USER_PLUS, "Convidar")
                                                    .on_press(move |s: &mut State| {
                                                        s.open_share_invite(
                                                            name.clone(),
                                                            invite_id.clone(),
                                                        )
                                                    })
                                                    .build(k)
                                                    .no_focus_follows()
                                                    .key("community-invite"),
                                            )
                                            .child(
                                                action(&glyphs::GEAR, "Avisos deste canal")
                                                    .on_press(move |s: &mut State| {
                                                        s.open_loudness(
                                                            &comm_id,
                                                            Some(settings_id.clone()),
                                                        )
                                                    })
                                                    .build(k)
                                                    .no_focus_follows()
                                                    .key("channel-settings"),
                                            ),
                                    );
                                }
                                let at = community.map_or("", |c| &c.id).to_owned();
                                if muted {
                                    item = item.detail("silenciado");
                                }
                                let (unread, mentions) = unread;
                                if let Some(preview) = &preview {
                                    item = item.subtitle(preview.clone());
                                }
                                if mentions > 0 {
                                    item = item.badge(count(mentions));
                                }
                                if unread {
                                    item = item.title_style(k.ty.body_medium);
                                }
                                let item = item.build(if unread {
                                    &unread_kit
                                } else if active {
                                    k
                                } else {
                                    &channel_kit
                                });
                                let item = if community.is_none() {
                                    item.pl(20.).gap(20.)
                                } else {
                                    item
                                };
                                let item = item
                                    .key(format!("channel-{}", channel.id))
                                    .children((unread && !active).then(|| {
                                        row()
                                            .size(8., 8.)
                                            .radius(4.)
                                            .absolute(
                                                -12.,
                                                k.text_size(if community.is_some() {
                                                    17.
                                                } else {
                                                    21.
                                                }) - 4.,
                                            )
                                            .fill(k.c.text_base)
                                            .a11y_hidden()
                                    }))
                                    .focus_ring(2.0, -2.0, k.c.border_focus);
                                let item = if active && community.is_some() {
                                    item.fill(rune::Color::srgb(if k.dark {
                                        0x313035
                                    } else {
                                        0xd5d6da
                                    }))
                                } else {
                                    item
                                };
                                let item = if unread && mentions == 0 {
                                    item.description("Não lida")
                                } else {
                                    item
                                };
                                let item =
                                    stars::with_menu(item, channel, at, s.prefs.now.hide_favorites);
                                // The arrow keys open what they land on, which must not start the browser.
                                if link { item.no_focus_follows() } else { item }
                            },
                        )
                    }
                },
            )
            .virtual_row_labels(move |s: &State, i| {
                if let Some((_, el)) = labels_leading.get(i) {
                    return Cow::Owned(el.label_ref().unwrap_or_default().to_owned());
                }
                let Some(entry) = labels.get(i - labels_leading.len()) else {
                    return Cow::Borrowed("");
                };
                let Some(directory) = s.directory() else {
                    return Cow::Borrowed("");
                };
                let community = community_index.and_then(|i| directory.communities.get(i));
                community
                    .map_or(&directory.direct, |c| &c.channels)
                    .get(entry.0)
                    .map_or(Cow::Borrowed(""), |channel| {
                        let name = channel_name(channel, community.is_some());
                        let title = sidebar_channel_title(channel, &name);
                        Cow::Owned(if title.len() == name.len() {
                            name
                        } else {
                            title.to_owned()
                        })
                    })
            })
            .virtual_overscan(0.5, 0.25)
            .virtual_row_heights(move |_: &State, i| {
                heights_leading
                    .get(i)
                    .map(|entry| entry.0)
                    .unwrap_or_else(|| {
                        heights
                            .get(i - heights_leading.len())
                            .map_or(8., |entry| entry.2)
                    })
            });
        side = side.body(
            col()
                .key("sidebar-scroll")
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(
                    rune::ScrollFade::strength(k.text_size(28.))
                        .below_sticky()
                        .with_end(rune::ScrollFade::strength(16.)),
                )
                .child(list),
        );
        if !online {
            side = side.footer(login::busy("Reconectando…", k).key("reconnecting"));
        }
        side.build(k)
    })
}

fn account_bar(
    s: &State,
    account: &Account,
    community: Option<&Community>,
    online: bool,
    k: &Kit,
) -> El {
    let own_seed = ProfileSeed {
        user_id: account.user.id.clone(),
        community: community.map(|c| c.id.clone()),
        name: account.user.display_name().to_owned(),
        username: Some(account.user.username.clone()),
        avatar: avatars::account_asset(&account.user),
        status: Some(if online { "online" } else { "offline" }.into()),
        color: s.role_color(&account.user.id),
        focus_return: Some("account-profile".into()),
    };
    col().w_full().padding(6.).child(
        row()
            .key("account")
            .h(58.)
            .radius(10.)
            .fill(k.c.layer_01)
            .pr(8.)
            .w_full()
            .items_center()
            .gap(8.0)
            .pl(14.0)
            .child(
                row()
                    .key("account-profile")
                    .grow(1.0)
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .radius(k.radius.sm)
                    .focusable(true)
                    .focus_ring(2.0, 0.0, k.c.border_focus)
                    .label(format!("Abrir perfil de {}", account.user.display_name()))
                    .on_press(move |s: &mut State, _: &mut Tx| s.open_profile(own_seed.clone()))
                    .child(
                        avatars::face(
                            s,
                            avatars::account_asset(&account.user),
                            account.user.display_name(),
                            32.0,
                            k,
                        )
                        .child(
                            status_dot(
                                if online {
                                    s.status().unwrap_or("online")
                                } else {
                                    "offline"
                                },
                                k,
                            )
                            .pin(None, None, Some(0.), Some(0.)),
                        ),
                    )
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .child(
                                text(account.user.display_name().to_owned())
                                    .key("name")
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_base)
                                    .truncate(),
                            )
                            .child(
                                text(if online {
                                    settings::profile::status_name(s.status().unwrap_or("online"))
                                } else {
                                    "Offline"
                                })
                                .font(k.ty.small)
                                .color(k.c.text_faint)
                                .truncate(),
                            ),
                    ),
            )
            .child(settings::button(k)),
    )
}

/// Whether the app can show what is in this channel.
pub fn can_open(channel: &Channel) -> bool {
    !matches!(channel.kind, CATEGORY | VOICE | LINK)
}

fn main(
    s: &State,
    account: &Account,
    community: Option<&Community>,
    channel: Option<&Channel>,
    k: &Kit,
    reduced_motion: bool,
) -> El {
    if community.is_none_or(|c| c.available)
        && let Some(channel) = channel
        && let Some(chat) = &s.chat
        && chat.channel == channel.id
    {
        let name = channel_name(channel, community.is_some());
        let page = chat::view(s, chat, name, k, reduced_motion);
        if account.saved {
            return page;
        }
        return col()
            .key("saved-page")
            .w_full()
            .h_full()
            .child(login::unsaved(k))
            .child(page.grow(1.0).min_h(0.0));
    }
    let message = match (community, channel) {
        (Some(c), _) if !c.available => "Esta comunidade está fora do ar. Ela volta sozinha.",
        (_, Some(_)) => "O fluxer-red ainda não toca canais de voz.",
        (Some(c), None) if c.channels.is_empty() => "Você não vê nenhum canal nesta comunidade.",
        (Some(_), None) => "Escolha um canal.",
        (None, None) => "Escolha uma conversa.",
    };
    let mut page = col()
        .key("page")
        .w_full()
        .h_full()
        .center()
        .padding(24.0)
        .gap(16.0)
        .child(
            text(message)
                .key("message")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap(),
        );
    if !account.saved {
        page = page.child(login::unsaved(k));
    }
    page
}

fn place_name(community: Option<&Community>) -> &str {
    match community {
        None => "Mensagens diretas",
        Some(c) if c.name.is_empty() => "Comunidade sem nome",
        Some(c) => &c.name,
    }
}

fn dm_preview(s: &State, channel: &Channel, unread: bool) -> Option<String> {
    match s.prefs.now.dm_preview_mode {
        DmPreviewMode::None => return None,
        DmPreviewMode::Unread if !unread => return None,
        _ => {}
    }
    let preview = if let Some((id, summary)) = s.dm_previews.get(&channel.id)
        && (id.len(), id.as_str()) >= (channel.last.len(), channel.last.as_str())
    {
        summary
    } else {
        &channel.preview
    };
    let preview = preview.split_whitespace().collect::<Vec<_>>().join(" ");
    (!preview.is_empty()).then_some(preview)
}

#[test]
fn dm_preview_follows_preference_unread_and_latest_message() {
    let mut state = State::new();
    let spec = crate::app::spec();
    spec.scenes
        .iter()
        .find(|(name, _)| *name == "chat")
        .unwrap()
        .1(&mut state);
    let mut channel = state.directory().unwrap().direct[0].clone();
    channel.last = "20".into();
    channel.preview = "Bia: Do gateway".into();
    assert_eq!(dm_preview(&state, &channel, true), None);
    state.prefs.now.dm_preview_mode = DmPreviewMode::Unread;
    assert_eq!(dm_preview(&state, &channel, false), None);
    assert_eq!(
        dm_preview(&state, &channel, true).as_deref(),
        Some("Bia: Do gateway")
    );
    state.prefs.now.dm_preview_mode = DmPreviewMode::All;
    let attempt = rune::machine::Attempt(0);
    state.chat = Some(chat::Chat::new(attempt, channel.id.clone()));
    state.on_room(
        attempt,
        fluxer_red_net::RoomNews::Page(fluxer_red_net::Page {
            more: false,
            messages: vec![chat::sample("20", "Do histórico")],
        }),
        &mut Tx::default(),
    );
    state.chat = None;
    assert_eq!(
        dm_preview(&state, &channel, false).as_deref(),
        Some("Bia: Do histórico")
    );
    channel.last = "21".into();
    channel.preview.clear();
    assert_eq!(dm_preview(&state, &channel, false), None);
}

#[test]
fn deleted_dm_preview_uses_previous_message_or_hides_until_new_gateway_message() {
    let mut state = State::new();
    crate::app::spec()
        .scenes
        .iter()
        .find(|(name, _)| *name == "chat")
        .unwrap()
        .1(&mut state);
    let mut channel = state.directory().unwrap().direct[0].clone();
    channel.last = "20".into();
    channel.preview = "Bia: Apagada".into();
    state.prefs.now.dm_preview_mode = DmPreviewMode::All;
    let attempt = rune::machine::Attempt(0);
    state.chat = Some(chat::Chat::new(attempt, channel.id.clone()));
    let update = |state: &mut State, messages| {
        state.on_room(
            attempt,
            fluxer_red_net::RoomNews::Page(fluxer_red_net::Page {
                more: false,
                messages,
            }),
            &mut Tx::default(),
        );
    };
    update(
        &mut state,
        vec![
            chat::sample("19", "Anterior"),
            chat::sample("20", "Apagada"),
        ],
    );
    update(&mut state, vec![chat::sample("19", "Anterior")]);
    assert_eq!(
        dm_preview(&state, &channel, false).as_deref(),
        Some("Bia: Anterior")
    );
    update(&mut state, vec![]);
    assert_eq!(dm_preview(&state, &channel, false), None);
    channel.last = "21".into();
    channel.preview = "Bia: Nova".into();
    assert_eq!(
        dm_preview(&state, &channel, false).as_deref(),
        Some("Bia: Nova")
    );
}

#[test]
fn an_edit_replaces_the_cached_preview_of_a_closed_dm() {
    use crate::session::{Answer, Event, Link, Session};

    let mut state = State::new();
    crate::app::spec()
        .scenes
        .iter()
        .find(|(name, _)| *name == "chat")
        .unwrap()
        .1(&mut state);
    let Session::SignedIn {
        attempt,
        link: Link::Live(directory),
        ..
    } = &mut state.session
    else {
        panic!("expected a signed-in scene");
    };
    let attempt = *attempt;
    let channel = &mut directory.direct[0];
    channel.last = "20".into();
    channel.preview = "Bia: Original".into();
    state
        .dm_previews
        .insert(channel.id.clone(), ("20".into(), channel.preview.clone()));
    let mut edited = directory.clone();
    edited.direct[0].preview = "Bia: Editada".into();
    state.chat = None;
    state.prefs.now.dm_preview_mode = DmPreviewMode::All;
    state.on(
        Event::Answer(attempt, Answer::Live(edited)),
        &mut Tx::default(),
    );
    let channel = &state.directory().unwrap().direct[0];
    assert_eq!(
        dm_preview(&state, channel, false).as_deref(),
        Some("Bia: Editada")
    );
}

pub fn channel_name(channel: &Channel, in_community: bool) -> String {
    if matches!(channel.kind, 10..=12) {
        return format!("    ↳ {}", channel.name);
    }
    if !channel.name.is_empty() {
        let hash = in_community && !matches!(channel.kind, CATEGORY | VOICE | LINK);
        return format!("{}{}", if hash { "# " } else { "" }, channel.name);
    }
    let people: Vec<&str> = channel
        .people
        .iter()
        .map(|p| p.name.as_str())
        .filter(|name| !name.is_empty())
        .collect();
    match channel.kind {
        NOTES => "Notas pessoais".into(),
        _ if !people.is_empty() => people.join(", "),
        GROUP => "Grupo sem nome".into(),
        _ if in_community => "Canal sem nome".into(),
        _ => "Pessoa desconhecida".into(),
    }
}

fn sidebar_channel_title<'a>(channel: &Channel, name: &'a str) -> &'a str {
    if channel.kind == CATEGORY {
        name
    } else {
        name.trim_start_matches("# ").trim_start_matches("    ↳ ")
    }
}

/// The first letters of up to two words.
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod memo_tests {
    use super::*;
    use crate::session::{Answer, Event, Session};
    use fluxer_red_net::Relationship;
    use rune::{Env, Runtime};

    fn keys(s: &State) -> (u64, u64) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        fn hash(value: impl Hash) -> u64 {
            let mut h = DefaultHasher::new();
            value.hash(&mut h);
            h.finish()
        }
        let (community, channel) = s
            .directory()
            .map(|d| s.home.selection(d))
            .unwrap_or_default();
        let k = crate::theme::kit(true, 1., false, s.prefs.now.saturation);
        (
            hash(rail_key(s, community, None, &k)),
            hash(sidebar_key(
                s,
                community,
                channel,
                s.online(),
                false,
                None,
                &k,
            )),
        )
    }

    #[test]
    fn dm_room_updates_invalidate_the_sidebar_without_a_directory_change() {
        let spec = crate::app::spec();
        let mut s = State::new();
        spec.scenes
            .iter()
            .find(|(name, _)| *name == "chat")
            .unwrap()
            .1(&mut s);
        let channel_id = s.directory().unwrap().direct[0].id.clone();
        s.home.open(None, channel_id.clone());
        let attempt = rune::machine::Attempt(0);
        s.chat = Some(chat::Chat::new(attempt, channel_id));
        s.prefs.now.dm_preview_mode = DmPreviewMode::All;
        let before = keys(&s);
        let update = |s: &mut State, messages| {
            s.on_room(
                attempt,
                fluxer_red_net::RoomNews::Page(fluxer_red_net::Page {
                    more: false,
                    messages,
                }),
                &mut Tx::default(),
            );
        };
        update(&mut s, vec![chat::sample("20", "Do histórico")]);
        let loaded = keys(&s);
        assert_eq!(before.0, loaded.0);
        assert_ne!(before.1, loaded.1);
        update(&mut s, vec![chat::sample("20", "Do histórico")]);
        assert_eq!(keys(&s), loaded);
        update(&mut s, vec![]);
        assert_ne!(keys(&s).1, loaded.1);
    }

    #[test]
    fn navigation_keys_follow_directory_updates_and_channel_selection() {
        let spec = crate::app::spec();
        let mut s = State::new();
        let empty = keys(&s);
        spec.scenes
            .iter()
            .find(|(name, _)| *name == "signed-in")
            .unwrap()
            .1(&mut s);
        let Session::SignedIn { attempt, .. } = s.session else {
            unreachable!()
        };
        let mut directory = s.directory().unwrap().clone();
        let mut rt = Runtime::new(s, spec.view, (1080., 720.), Env::new(true, 2.));
        let mut update = |directory: &Directory, of| {
            let directory = directory.clone();
            let before = keys(&rt.state);
            rt.update(move |s, tx| s.on(Event::Answer(of, Answer::Live(directory)), tx));
            (before, keys(&rt.state))
        };

        let (before, after) = update(&directory, attempt);
        assert_eq!(before, after);
        assert_ne!(empty, after);
        directory.direct[0].unread ^= true;
        let (before, after) = update(&directory, attempt);
        assert_ne!(before.0, after.0);
        assert_ne!(before.1, after.1);
        let (before, after) = update(&directory, attempt);
        assert_eq!(before, after);
        directory.relationships[0].status.push('x');
        let (before, after) = update(&directory, attempt);
        assert_ne!(before.1, after.1);
        let rel = &mut directory.relationships[0];
        rel.kind = if rel.kind == Relationship::INCOMING {
            Relationship::FRIEND
        } else {
            Relationship::INCOMING
        };
        let (before, after) = update(&directory, attempt);
        assert_ne!(before.1, after.1);
        let before = keys(&rt.state);
        rt.state.home.open(None, directory.direct[0].id.clone());
        assert_ne!(before.1, keys(&rt.state).1);
    }
}
