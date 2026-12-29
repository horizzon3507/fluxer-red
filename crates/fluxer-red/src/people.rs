//! Who is in the open channel.

use std::ops::Range;

use fluxer_red_net::{Asset, Channel, Focus, MemberRow, Members};
use rune::{El, GrowthSpec, ScrollAnchor, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, shell::PaneState};

use crate::{
    app::State, avatars, chat::find_channel, home, login, message, profile::ProfileSeed,
    session::Session,
};

const ROW: f32 = 44.0;
/// The server sends rows by the hundred, and up to this many hundreds.
const PAGE: u64 = 100;
const MOST: u64 = 10;
/// How close to the end of what came to ask for more, in rows.
const NEAR: usize = 30;
/// How long to wait for the list, in seconds. The server doesn't say when the account can't see it.
const PATIENCE: f64 = 5.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Closed,
    Beside,
    /// In the place of the messages, in a narrow window.
    Over,
}

pub struct People {
    mode: Mode,
    /// Only its width counts. `mode` says if it is open.
    pub pane: PaneState,
    list: Option<Members>,
    /// The channel to ask for, how many pages of it and since when.
    asked: Option<(String, u64, f64)>,
    late: bool,
    /// Where the messages were when the list took their place, unless it was at the end.
    place: Option<ScrollAnchor>,
    /// Rows currently on screen in the member list.
    visible: Range<usize>,
    pub mention_revision: u64,
}

impl People {
    pub fn new() -> Self {
        Self {
            mode: Mode::Closed,
            pane: PaneState::new(264.0)
                .range(200.0, 360.0)
                .auto_collapse(false)
                .collapsed(),
            list: None,
            asked: None,
            late: false,
            place: None,
            visible: 0..0,
            mention_revision: 0,
        }
    }

    pub fn forget(&mut self) {
        let revision = self.mention_revision + 1;
        *self = Self::new();
        self.mention_revision = revision;
    }

    pub fn on(&mut self, mut list: Members) {
        // One for the channel that was open before can still arrive.
        if let Some((_, pages, _)) = self.asked.as_ref().filter(|(id, ..)| *id == list.channel) {
            // The core can still have pages from before the list was closed, which are old.
            list.rows.truncate((pages * PAGE) as usize);
            self.list = Some(list);
            self.mention_revision += 1;
            self.late = false;
        }
    }

    /// Runs with the clock. Returns whether what is on the screen changed.
    pub fn poll(&mut self, clock: f64) -> bool {
        let waited = |(_, _, since): &(String, u64, f64)| clock - since >= PATIENCE;
        let late = self.list.is_none() && self.asked.as_ref().is_some_and(waited);
        let changed = late && !self.late;
        self.late = late;
        changed
    }

    fn set(&mut self, mode: Mode) {
        self.mode = mode;
        self.pane.set_open(mode == Mode::Beside);
    }

    pub fn members_for(&self, channel: &str) -> Option<&Members> {
        self.list.as_ref().filter(|list| list.channel == channel)
    }

    pub fn rows(&self) -> &[MemberRow] {
        self.list.as_ref().map_or(&[], |list| &list.rows)
    }

    pub fn set_visible(&mut self, seen: Range<usize>) -> bool {
        if self.visible == seen {
            return false;
        }
        self.visible = seen;
        self.mention_revision += 1;
        true
    }

    /// Rows near the visible portion of the member list, for prioritized avatar loading.
    pub fn visible_rows(&self) -> &[MemberRow] {
        let rows = self.rows();
        if rows.is_empty() {
            return rows;
        }
        if self.visible.is_empty() {
            return &rows[..rows.len().min(PAGE as usize)];
        }
        let start = self.visible.start.saturating_sub(NEAR).min(rows.len());
        let end = self.visible.end.saturating_add(NEAR).min(rows.len());
        &rows[start..end]
    }

    #[cfg(test)]
    pub fn set_list(&mut self, list: Members) {
        self.list = Some(list);
        self.mention_revision += 1;
    }

    pub fn color_of(&self, user_id: &str) -> u64 {
        self.rows()
            .iter()
            .find(|r| !r.status.is_empty() && r.id == user_id)
            .map_or(0, |r| r.color)
    }

    pub fn sync_colors(
        &mut self,
        old: &fluxer_red_net::Community,
        new: &fluxer_red_net::Community,
    ) {
        let Some(list) = &mut self.list else {
            return;
        };
        for row in &mut list.rows {
            if row.status.is_empty() {
                continue;
            }
            if let Some(&color) = new.colors.get(&row.id) {
                row.color = color;
            } else if old.colors.contains_key(&row.id) {
                row.color = 0;
            }
        }
    }
}

/// A direct message with one person has no list.
pub fn has_list(channel: &Channel, in_community: bool) -> bool {
    home::can_open(channel) && (in_community || channel.kind == home::GROUP)
}

impl State {
    pub fn toggle_people(&mut self, narrow: bool, tx: &mut Tx) {
        let next = match (self.people.mode, narrow) {
            (Mode::Closed | Mode::Beside, true) => Mode::Over,
            (Mode::Closed, false) => Mode::Beside,
            _ => Mode::Closed,
        };
        self.people.set(next);
        let place = self.people.place.take();
        self.follow_home(tx);
        if next == Mode::Over {
            tx.read_anchors("messages", 1, |s: &mut State, mut seen, _| {
                let reading = s.chat.as_ref().is_some_and(|chat| !chat.at_end);
                s.people.place = seen.pop().filter(|_| reading);
            });
        } else if let Some(place) = place {
            tx.scroll_to_anchor(place);
        }
        self.mark_read();
    }

    /// A jump replaces the saved scroll position. Let the new viewport mark what is read.
    pub fn reveal_chat_for_jump(&mut self, tx: &mut Tx) {
        if self.people_cover() {
            self.people.set(Mode::Closed);
            self.people.place = None;
            self.follow_home(tx);
        }
    }

    /// The list is in the place of the messages.
    pub fn people_cover(&self) -> bool {
        self.people.mode == Mode::Over
            && self.directory().is_some_and(|d| {
                let (community, channel) = self.home.selection(d);
                self.people_cover_channel(channel, community.is_some())
            })
    }

    pub fn people_cover_channel(&self, channel: Option<&Channel>, in_community: bool) -> bool {
        self.people.mode == Mode::Over && channel.is_some_and(|c| has_list(c, in_community))
    }

    pub fn listed_channel(&self, channel: Option<&Channel>, in_community: bool) -> Option<String> {
        if !in_community || self.people.mode == Mode::Closed {
            return None;
        }
        channel.filter(|c| has_list(c, true)).map(|c| c.id.clone())
    }

    /// Starts over when the list is of another channel.
    pub fn follow_people(&mut self, channel: Option<String>, tx: &mut Tx) {
        let people = &mut self.people;
        if people.asked.as_ref().map(|(id, ..)| id) == channel.as_ref() {
            return;
        }
        people.list = None;
        people.mention_revision += 1;
        people.visible = 0..0;
        people.late = false;
        people.place = None;
        let now = tx.clock();
        people.asked = channel.map(|id| (id, 1, now));
        if people.asked.is_some() {
            tx.wake_at(now + PATIENCE);
        }
    }

    /// What the server has to know is on the screen.
    pub fn people_focus(&self, community: String) -> Focus {
        let (list, pages) = match &self.people.asked {
            Some((id, pages, _)) => (id.clone(), *pages),
            None => (String::new(), 0),
        };
        Focus {
            community,
            list,
            pages,
        }
    }

    fn focus(&self) -> Focus {
        let community = self
            .directory()
            .and_then(|d| self.home.community(d))
            .map_or_else(String::new, |c| c.id.clone());
        self.people_focus(community)
    }

    /// Asks for more of the list when the end of what came is near.
    fn ask_people(&mut self, end: usize) {
        let Some(list) = &self.people.list else {
            return;
        };
        let have = list.rows.len();
        if let Some((_, pages, _)) = &mut self.people.asked
            && end + NEAR >= have
            && (have as u64) < list.size
            // The last page asked for has to come first.
            && have as u64 > (*pages - 1) * PAGE
            && *pages < MOST
        {
            *pages += 1;
            if let Some(service) = &self.service {
                service.watch(self.focus());
            }
        }
    }
}

pub fn button(s: &State, narrow: bool, k: &Kit) -> El {
    let open = match s.people.mode {
        Mode::Closed => false,
        Mode::Beside => !narrow,
        Mode::Over => true,
    };
    IconButton::from_el(icon(&crate::glyphs::USERS, 22.0).color(k.c.text_muted))
        .variant(IconButtonVariant::Ghost)
        .label(if open {
            "Esconder quem está aqui"
        } else {
            "Mostrar quem está aqui"
        })
        .on_press(move |s: &mut State, tx: &mut Tx| s.toggle_people(narrow, tx))
        .build(k)
        .key("people-toggle")
}

pub fn view(s: &State, k: &Kit) -> El {
    let page = col()
        .key("people")
        .w_full()
        .h_full()
        .role("region")
        .label("Quem está aqui");
    let channel = s
        .chat
        .as_ref()
        .and_then(|chat| find_channel(s.directory()?, &chat.channel));
    // The server has no list for a group, but the app knows everyone in it.
    if let Some((None, group)) = channel {
        let others = group.people.iter().map(|p| {
            (
                p.id.as_str(),
                message::display_name(p),
                avatars::person_asset(p),
            )
        });
        // The server only names the others.
        let me = match &s.session {
            Session::SignedIn { account, .. } => Some(&account.user),
            _ => None,
        };
        let me = me.map(|user| {
            (
                user.id.as_str(),
                user.display_name(),
                avatars::account_asset(user),
            )
        });
        let rows = me
            .into_iter()
            .chain(others)
            .map(|(id, name, asset)| person(s, id, name, None, asset, 0, k));
        return page.child(heading("Neste grupo", None, k)).child(
            col()
                .key("people-rows")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .role("list")
                .children(rows),
        );
    }
    let Some(list) = &s.people.list else {
        return page.child(if s.people.late {
            col().w_full().padding(16.0).child(
                text("A lista não chegou. Talvez você não possa ver quem está neste canal.")
                    .key("people-late")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            )
        } else {
            login::busy("Carregando…", k).key("people-loading")
        });
    };
    let kit = k.clone();
    let limited = (list.rows.len() as u64) < list.size && list.rows.len() as u64 >= MOST * PAGE;
    let left = if limited {
        format!("As primeiras {} de {} pessoas", MOST * PAGE, list.total)
    } else {
        format!("{} online · {} no total", list.online, list.total)
    };
    page.description(left.clone())
        .children(limited.then(|| {
            text(left)
                .key("people-count")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .px(16.0)
                .py(8.0)
        }))
        .child(
            col()
                .key(format!("people-{}", list.channel))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .key("people-rows")
                        .w_full()
                        .role("list")
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            list.rows.len(),
                            ROW,
                            // Someone with two highlighted roles is still listed once.
                            |s: &State, i| match rows(s).get(i) {
                                Some(one) if one.status.is_empty() => {
                                    format!("group-{}", one.id).into()
                                }
                                Some(one) => format!("person-{}", one.id).into(),
                                None => format!("gone-{i}").into(),
                            },
                            move |s: &State, i| match rows(s).get(i) {
                                Some(one) => entry(s, one, &kit),
                                None => row(),
                            },
                        )
                        .on_visible_rows(|s: &mut State, seen| {
                            let moved = s.people.set_visible(seen.clone());
                            s.ask_people(seen.end);
                            if moved {
                                s.show_avatars();
                            }
                            false
                        }),
                ),
        )
}

fn rows(s: &State) -> &[MemberRow] {
    s.people.list.as_ref().map_or(&[], |list| &list.rows)
}

fn entry(s: &State, one: &MemberRow, k: &Kit) -> El {
    if !one.status.is_empty() {
        let name = if one.name.is_empty() {
            "pessoa desconhecida"
        } else {
            &one.name
        };
        let community_id = s
            .directory()
            .and_then(|d| s.home.community(d))
            .map_or("", |c| c.id.as_str());
        let asset = avatars::member_asset(community_id, one);
        return person(s, &one.id, name, Some(&one.status), asset, one.color, k);
    }
    let name = match one.id.as_str() {
        "online" => "Online",
        "offline" => "Offline",
        _ if one.name.is_empty() => "Cargo sem nome",
        _ => &one.name,
    };
    heading(name, Some(one.count), k)
}

fn heading(name: &str, count: Option<u64>, k: &Kit) -> El {
    let words = count.map_or_else(|| name.to_owned(), |count| format!("{name}—{count}"));
    row()
        .w_full()
        .h(ROW)
        .px(16.0)
        .pb(8.0)
        .items_end()
        .role("heading")
        .child(
            text(words)
                .font(k.ty.ui_medium)
                .color(k.c.text_muted)
                .truncate(),
        )
}

pub fn presence_badge(status: &str, fill: rune::Color, bg: rune::Color) -> El {
    row()
        .size(16., 16.)
        .radius(8.)
        .fill(fill)
        .border(2., bg)
        .center()
        .children(match status {
            "idle" => Some(row().size(9., 9.).radius(5.).fill(bg).absolute(-1., -1.)),
            "dnd" => Some(row().size(8., 2.).radius(1.).fill(bg)),
            "offline" => Some(row().size(6., 6.).radius(3.).fill(bg)),
            _ => None,
        })
        .pin(None, None, Some(-2.), Some(-2.))
        .a11y_hidden()
}

fn person(
    s: &State,
    id: &str,
    name: &str,
    status: Option<&str>,
    asset: Option<Asset>,
    color: u64,
    k: &Kit,
) -> El {
    let (word, fill) = match status {
        Some("online") => ("online", crate::theme::online(k)),
        Some("idle") => ("ausente", rune::Color::srgb(0xffb000)),
        Some("dnd") => ("não perturbe", crate::theme::badge_red()),
        _ => ("offline", k.c.text_muted),
    };
    let away = status == Some("offline");
    let ink = if away {
        k.c.text_muted
    } else {
        avatars::role_color(color, k)
    };
    let key = format!("person-{id}");
    let community = s
        .directory()
        .and_then(|d| s.home.community(d))
        .map(|c| c.id.clone());
    let seed = ProfileSeed {
        user_id: id.to_owned(),
        community,
        name: name.to_owned(),
        username: None,
        avatar: asset.clone(),
        status: status.map(str::to_owned),
        color,
        focus_return: Some(key.clone()),
    };
    let face = avatars::face(s, asset, name, 32., k);
    let face = if status.is_some() && !away {
        face.child(presence_badge(
            status.unwrap_or_default(),
            fill,
            k.c.bg_base,
        ))
    } else {
        face
    };
    let line = row()
        .opacity(if away { 0.36 } else { 1. })
        .key(key)
        .w_full()
        .h(ROW)
        .px(16.0)
        .gap(10.0)
        .items_center()
        .role("listitem")
        .label(status.map_or_else(|| name.to_owned(), |_| format!("{name}, {word}")))
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .on_secondary_press({
            let person = seed.clone();
            move |s: &mut State, _, _| s.profile_menu(person.clone())
        })
        .on_press(move |s: &mut State, _: &mut Tx| s.open_profile(seed.clone()))
        .child(face);
    line.child(
        text(name.to_owned())
            .font(k.ty.body_medium)
            .color(ink)
            .min_w(0.0)
            .truncate(),
    )
}

pub fn sample(s: &mut State, narrow: bool) {
    let line = |id: &str, name: &str, status: &str, count, avatar: &str, color| MemberRow {
        tag: String::new(),
        id: id.into(),
        name: name.into(),
        status: status.into(),
        count,
        avatar: avatar.into(),
        guild_avatar: String::new(),
        color,
    };
    s.people.set(if narrow { Mode::Over } else { Mode::Beside });
    s.people.asked = Some(("102".into(), 1, 0.0));
    s.people.list = Some(Members {
        channel: "102".into(),
        total: 5,
        online: 3,
        size: 8,
        rows: vec![
            line("90", "Equipe", "", 1, "", 0),
            line("1", "Marina", "online", 0, "ava-marina", 0xE06C75),
            line("online", "", "", 2, "", 0),
            line("2", "Bia", "idle", 0, "ava-bia", 0x61AFEF),
            line(
                "5",
                "Maria Antonieta de Albuquerque Cavalcanti",
                "dnd",
                0,
                "",
                0x98C379,
            ),
            line("offline", "", "", 2, "", 0),
            line("3", "caio", "offline", 0, "", 0),
            line("4", "Davi", "offline", 0, "", 0),
        ],
    });
}

#[cfg(test)]
mod tests;
