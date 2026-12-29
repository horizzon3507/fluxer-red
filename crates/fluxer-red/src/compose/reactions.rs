//! Reactions to messages: the ones below each message, the searchable emoji picker,
//! and the "Quem reagiu" view with own and moderator reaction removal.

use fluxer_red_net::{Emoji, Message, NetError, Page, Person, Reaction, ServerEmoji};
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, IconButton, IconButtonVariant, Kit, Popover, TextArea,
};

use super::{FIELD, Refusal, problem, refusal, status, why};
use crate::{app::State, avatars, chat::Loaded, message, service::Write, session::Session};

static REMOVE: rune::Icon = rune::Icon {
    name: "fluxer-red-remove",
    view: 16.0,
    body: r#"<path d="m4.5 4.5 7 7m0-7-7 7" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

use super::emoji::{CHOICES, GROUPS};

const COLUMNS: usize = 11;
const SIZE: f32 = 48.0;
const HEADING: f32 = 32.;
const SECTION_GAP: f32 = 8.;
const GRID_PADDING: f32 = 12.;
const PICKER: &str = "reactions";
const SEARCH_FIELD: &str = "reaction-search";
const REACTORS_PAGE: usize = 100;

#[derive(Default)]
pub struct Reactions {
    /// The message getting a reaction.
    picker: Option<String>,
    /// Filter typed into the emoji picker.
    search: TextEdit,
    hovered: Option<PickEntry>,
    scroll_row: usize,
    collapsed: std::collections::HashSet<&'static str>,
    usage: std::collections::HashMap<usize, usize>,
    /// Reaction requests in flight, with the message's reactions before each one.
    busy: Vec<Pending>,
    /// The last reaction the server refused, until another is tried.
    refused: Option<(String, Refusal)>,
    /// Open "Quem reagiu" dialog.
    reactors: Option<ReactorsView>,
}

struct Pending {
    channel: String,
    id: String,
    emoji: Emoji,
    on: bool,
    /// Set when removing another user's reaction as moderator.
    user: Option<String>,
    before: Vec<Reaction>,
    removed_person: Option<Person>,
}

pub(crate) struct ReactorsView {
    pub(crate) channel: String,
    pub(crate) message: String,
    pub(crate) selected: Emoji,
    pub(crate) loading: bool,
    pub(crate) loading_more: bool,
    pub(crate) has_more: bool,
    pub(crate) people: Vec<Person>,
    pub(crate) failed: Option<Refusal>,
}

#[derive(Clone)]
enum PickEntry {
    Server { emoji: ServerEmoji },
    Standard { index: usize },
    CustomUnicode { glyph: String },
}

impl PickEntry {
    fn emoji(&self) -> Emoji {
        match self {
            Self::Server { emoji } => Emoji {
                name: emoji.name.clone(),
                id: emoji.id.clone(),
            },
            Self::Standard { index } => Emoji {
                name: CHOICES[*index].glyph.into(),
                id: String::new(),
            },
            Self::CustomUnicode { glyph } => Emoji {
                name: glyph.clone(),
                id: String::new(),
            },
        }
    }

    fn key(&self) -> String {
        match self {
            Self::Server { emoji } => format!("react-server-{}", emoji.id),
            Self::Standard { index } => choice_key(*index),
            Self::CustomUnicode { .. } => "react-custom-unicode".into(),
        }
    }
}

impl Reactions {
    pub fn choosing(&self, message: &str) -> bool {
        self.picker.as_deref() == Some(message)
    }

    pub fn reactors_people(&self) -> &[Person] {
        self.reactors
            .as_ref()
            .map(|r| r.people.as_slice())
            .unwrap_or(&[])
    }

    /// Drops the open picker and dialog, and any error shown for another channel.
    pub fn close(&mut self) {
        self.picker = None;
        self.search.clear();
        self.scroll_row = 0;
        self.hovered = None;
        self.refused = None;
        self.reactors = None;
    }

    pub fn refused_for(&self, id: &str) -> Option<Refusal> {
        self.refused
            .as_ref()
            .filter(|(m, _)| m == id)
            .map(|(_, r)| *r)
    }

    pub fn reapply(&self, channel: &str, page: &mut Page) {
        for p in self.busy.iter().filter(|p| p.channel == channel) {
            apply(page, &p.id, &p.emoji, p.on, p.user.is_none());
        }
    }

    #[cfg(test)]
    pub fn is_busy(&self, id: &str, name: &str) -> bool {
        self.busy.iter().any(|p| p.id == id && p.emoji.name == name)
    }

    #[cfg(test)]
    pub fn is_inspecting(&self, id: &str) -> bool {
        self.reactors.as_ref().is_some_and(|r| r.message == id)
    }
}

impl State {
    pub(super) fn choose_reaction(&mut self, id: &str, tx: &mut Tx) {
        self.desk.menu = None;
        self.desk.reactions.reactors = None;
        self.desk.reactions.search.clear();
        self.desk.reactions.scroll_row = 0;
        self.desk.reactions.hovered = None;
        self.desk.reactions.collapsed.clear();
        self.desk.reactions.picker = Some(id.to_owned());
        tx.focus(SEARCH_FIELD, false);
    }

    pub(super) fn close_picker(&mut self) {
        self.desk.reactions.picker = None;
        self.desk.reactions.search.clear();
        self.desk.reactions.scroll_row = 0;
        self.desk.reactions.hovered = None;
    }

    pub(super) fn inspect_reactions(&mut self, id: &str, emoji: Emoji) {
        self.desk.menu = None;
        self.desk.reactions.picker = None;
        let Some(channel) = self.chat.as_ref().map(|c| c.channel.clone()) else {
            return;
        };
        self.desk.reactions.reactors = Some(ReactorsView {
            channel: channel.clone(),
            message: id.to_owned(),
            selected: emoji.clone(),
            loading: true,
            loading_more: false,
            has_more: false,
            people: Vec::new(),
            failed: None,
        });
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.reaction_users(account.token.clone(), channel, id.to_owned(), emoji, None);
        }
    }

    pub(super) fn load_more_reactors(&mut self) {
        let Some(view) = &mut self.desk.reactions.reactors else {
            return;
        };
        if view.loading || view.loading_more || !view.has_more {
            return;
        }
        let Some(after) = view.people.last().map(|p| p.id.clone()) else {
            return;
        };
        view.loading_more = true;
        let (channel, message, emoji) = (
            view.channel.clone(),
            view.message.clone(),
            view.selected.clone(),
        );
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.reaction_users(account.token.clone(), channel, message, emoji, Some(after));
        }
    }

    pub(super) fn close_reactors(&mut self) {
        self.desk.reactions.reactors = None;
    }

    pub fn on_reactors(
        &mut self,
        channel: &str,
        message: &str,
        emoji: &Emoji,
        after: Option<&str>,
        people: Result<Vec<Person>, NetError>,
    ) {
        let Some(view) = &mut self.desk.reactions.reactors else {
            return;
        };
        if view.channel != channel || view.message != message || view.selected != *emoji {
            return;
        }
        view.loading = false;
        view.loading_more = false;
        match people {
            Ok(list) => {
                view.has_more = list.len() >= REACTORS_PAGE;
                if after.is_some() {
                    for person in list {
                        if !view.people.iter().any(|p| p.id == person.id) {
                            view.people.push(person);
                        }
                    }
                } else {
                    view.people = list;
                }
                view.failed = None;
                self.show_avatars();
            }
            Err(err) => {
                view.failed = Some(refusal(&err));
            }
        }
    }

    /// Toggles the account's own reaction on one message.
    pub(super) fn react(&mut self, id: &str, emoji: Emoji) {
        self.desk.reactions.picker = None;
        self.desk.reactions.search.clear();
        self.desk.reactions.scroll_row = 0;
        self.desk.reactions.hovered = None;
        let Some(chat) = &self.chat else { return };
        let channel = chat.channel.clone();
        if self
            .desk
            .reactions
            .busy
            .iter()
            .any(|p| p.channel == channel && p.id == id && p.emoji == emoji && p.user.is_none())
        {
            return;
        }
        let Some(me) = self.me().map(str::to_owned) else {
            return;
        };
        let Some(before) = self.message(id).map(|m| m.reactions.clone()) else {
            return;
        };
        let on = !before.iter().any(|r| same_emoji(r, &emoji) && r.mine);
        if on
            && emoji.id.is_empty()
            && let Some(i) = CHOICES.iter().position(|e| e.glyph == emoji.name)
        {
            *self.desk.reactions.usage.entry(i).or_default() += 1;
        }
        self.desk.reactions.refused = None;
        if let Some(chat) = &mut self.chat
            && let Loaded::Ready { page, .. } = &mut chat.page
        {
            apply(page, id, &emoji, on, true);
            chat.row_prep.get_mut().remove(id);
        }
        self.desk.reactions.busy.push(Pending {
            channel: channel.clone(),
            id: id.to_owned(),
            emoji: emoji.clone(),
            on,
            user: None,
            before,
            removed_person: None,
        });
        let id = id.to_owned();
        self.write(channel, Write::React { me, id, emoji, on });
    }

    /// Removes one user's reaction from the "Quem reagiu" view (own reaction or moderator).
    pub(super) fn remove_user_reaction(&mut self, id: &str, emoji: Emoji, user: &str) {
        let Some(me) = self.me().map(str::to_owned) else {
            return;
        };
        let is_self = user == me;
        if !is_self && !self.can_moderate() {
            return;
        }
        let Some(chat) = &self.chat else { return };
        let channel = chat.channel.clone();
        if self.desk.reactions.busy.iter().any(|p| {
            p.channel == channel
                && p.id == id
                && p.emoji == emoji
                && p.user.as_deref() == Some(user)
        }) {
            return;
        }
        let Some(before) = self.message(id).map(|m| m.reactions.clone()) else {
            return;
        };
        let removed_person = self
            .desk
            .reactions
            .reactors
            .as_mut()
            .filter(|r| r.channel == channel && r.message == id && r.selected == emoji)
            .and_then(|r| {
                let pos = r.people.iter().position(|p| p.id == user)?;
                Some(r.people.remove(pos))
            });
        self.desk.reactions.refused = None;
        if let Some(chat) = &mut self.chat
            && let Loaded::Ready { page, .. } = &mut chat.page
        {
            apply(page, id, &emoji, false, is_self);
            chat.row_prep.get_mut().remove(id);
        }
        self.desk.reactions.busy.push(Pending {
            channel: channel.clone(),
            id: id.to_owned(),
            emoji: emoji.clone(),
            on: false,
            user: Some(user.to_owned()),
            before,
            removed_person,
        });
        let write = if is_self {
            Write::React {
                me,
                id: id.to_owned(),
                emoji,
                on: false,
            }
        } else {
            Write::RemoveReaction {
                id: id.to_owned(),
                emoji,
                user: user.to_owned(),
            }
        };
        self.write(channel, write);
    }

    pub(super) fn on_reacted(
        &mut self,
        channel: &str,
        id: &str,
        emoji: &Emoji,
        user: Option<&str>,
        result: &Result<(), NetError>,
    ) {
        let pos = self.desk.reactions.busy.iter().position(|p| {
            p.channel == channel
                && p.id == id
                && p.emoji == *emoji
                && (p.user.as_deref() == user || (user.is_none() && p.user.is_some()))
        });
        let Some(pending) = pos.map(|i| self.desk.reactions.busy.remove(i)) else {
            return;
        };
        let Err(error) = result else {
            self.sync_reactors_tab(channel, id);
            return;
        };
        if let Some(chat) = &mut self.chat
            && chat.channel == channel
            && let Loaded::Ready { page, .. } = &mut chat.page
            && let Some(message) = page.messages.iter_mut().find(|m| m.id == id)
        {
            message.reactions = pending.before;
            chat.row_prep.get_mut().remove(id);
        }
        if let Some(person) = pending.removed_person
            && let Some(view) = &mut self.desk.reactions.reactors
            && view.channel == channel
            && view.message == id
            && view.selected == *emoji
            && !view.people.iter().any(|p| p.id == person.id)
        {
            view.people.push(person);
        }
        let refusal = refusal(error);
        if let Some(view) = &mut self.desk.reactions.reactors
            && view.channel == channel
            && view.message == id
        {
            view.failed = Some(refusal);
        }
        self.desk.reactions.refused = Some((id.to_owned(), refusal));
    }

    fn sync_reactors_tab(&mut self, channel: &str, id: &str) {
        let next_emoji = {
            let Some(view) = &self.desk.reactions.reactors else {
                return;
            };
            if view.channel != channel || view.message != id {
                return;
            }
            let Some(msg) = self.message(id) else {
                self.desk.reactions.reactors = None;
                return;
            };
            if msg.reactions.iter().any(|r| same_emoji(r, &view.selected)) {
                return;
            }
            msg.reactions.first().map(|r| Emoji {
                name: r.name.clone(),
                id: r.id.clone(),
            })
        };
        match next_emoji {
            Some(emoji) => self.inspect_reactions(id, emoji),
            None => self.desk.reactions.reactors = None,
        }
    }
}

fn same_emoji(r: &Reaction, e: &Emoji) -> bool {
    if e.id.is_empty() && r.id.is_empty() {
        r.name == e.name
    } else {
        r.id == e.id
    }
}

fn apply(page: &mut Page, id: &str, emoji: &Emoji, on: bool, affect_mine: bool) {
    let Some(message) = page.messages.iter_mut().find(|m| m.id == id) else {
        return;
    };
    let found = message.reactions.iter().position(|r| same_emoji(r, emoji));
    match (found, on) {
        (Some(i), true) => {
            message.reactions[i].count += 1;
            if affect_mine {
                message.reactions[i].mine = true;
            }
        }
        (None, true) => message.reactions.push(Reaction {
            name: emoji.name.clone(),
            id: emoji.id.clone(),
            count: 1,
            mine: affect_mine,
        }),
        (Some(i), false) => {
            if message.reactions[i].count <= 1 {
                message.reactions.remove(i);
            } else {
                message.reactions[i].count -= 1;
                if affect_mine {
                    message.reactions[i].mine = false;
                }
            }
        }
        (None, false) => {}
    }
}

/// The reactions under one message, and why the last one didn't work.
pub fn view(s: &State, message: &Message, k: &Kit, playback: crate::embeds::Playback) -> Vec<El> {
    let mut out = vec![];
    if !message.reactions.is_empty() {
        let id = message.id.clone();
        out.push(
            row()
                .key("reactions")
                .role("group")
                .label("Reações")
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(4.0)
                .pt(6.0)
                .children(
                    message
                        .reactions
                        .iter()
                        .map(|r| chip(s, message, r, k, playback)),
                )
                .child(
                    crate::glyphs::button(&crate::glyphs::SMILEY_FILL, "Adicionar reação", k)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.choose_reaction(&id, tx))
                        .build(k)
                        .key(format!("add-reaction-{}", message.id)),
                ),
        );
    }
    if let Some((id, refusal)) = &s.desk.reactions.refused
        && *id == message.id
    {
        out.push(problem(&why(*refusal), k));
    }
    out
}

fn chip(
    s: &State,
    message: &Message,
    reaction: &Reaction,
    k: &Kit,
    playback: crate::embeds::Playback,
) -> El {
    let (name, count) = match reaction.id.as_str() {
        "" => (reaction.name.clone(), reaction.count),
        _ => (format!(":{}:", reaction.name), reaction.count),
    };
    let label = match (count, reaction.mine) {
        (1, true) => format!("{name}, só você reagiu"),
        (1, false) => format!("{name}, 1 pessoa reagiu"),
        (_, true) => format!("{name}, {count} pessoas reagiram, com você"),
        (_, false) => format!("{name}, {count} pessoas reagiram"),
    };
    let emoji = Emoji {
        name: reaction.name.clone(),
        id: reaction.id.clone(),
    };
    let key = format!("reaction-{}-{}{}", message.id, reaction.name, reaction.id);
    let id = message.id.clone();
    let (fill, border, color) = if reaction.mine && !k.dark {
        (
            rune::Color::srgb(0xe5e4f8),
            rune::Color::srgb(0x9b98ec),
            rune::Color::srgb(0x413cdd),
        )
    } else if reaction.mine {
        (k.c.bg_accent.alpha(0.22), k.c.bg_accent, k.c.text_base)
    } else {
        (k.c.page, k.c.border_muted, k.c.text_muted)
    };
    let mut chip = row()
        .key(key)
        .role("button")
        .label(label)
        .checked(reaction.mine)
        .focusable(true)
        .focus_ring(2.0, 1.0, k.c.border_focus)
        .h(30.0)
        .max_w(200.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .radius(8.0)
        .fill(fill)
        .hover_fill(k.c.surface_hover)
        .border(1.0, border);
    if let Some(image) = reaction_image(s, &reaction.id, &reaction.name, 20., playback) {
        chip = chip
            .child(image.key(format!(
                "reaction-emoji-{}-{}",
                message.id,
                if reaction.id.is_empty() {
                    &reaction.name
                } else {
                    &reaction.id
                }
            )))
            .child(
                text(count.to_string())
                    .font(k.ty.body_medium)
                    .color(color)
                    .truncate(),
            );
    } else if reaction.id.is_empty() {
        chip = chip
            .child(
                text(name)
                    .font(rune::TextStyle {
                        size: k.text_size(20.),
                        ..k.ty.body
                    })
                    .color(color),
            )
            .child(text(count.to_string()).font(k.ty.body_medium).color(color));
    } else {
        chip = chip.child(
            text(format!("{name} {count}"))
                .font(k.ty.body_medium)
                .color(color)
                .truncate(),
        );
    }
    chip.on_press(move |s: &mut State, _: &mut Tx| s.react(&id, emoji.clone()))
}

pub fn overlay(s: &State, k: &Kit, cx: &rune::Cx<State>, layer: &mut Vec<El>) {
    picker_overlay(s, k, cx, layer);
    reactors_overlay(
        s,
        k,
        layer,
        crate::embeds::Playback::emoji(s, cx.is_reduced_motion()),
    );
}

fn picker_overlay(s: &State, k: &Kit, cx: &rune::Cx<State>, layer: &mut Vec<El>) {
    let picker = s.desk.reactions.picker.as_ref();
    let Some(message) = picker.and_then(|id| s.message(id)) else {
        return;
    };
    let id = message.id.clone();
    let (width, body) = super::emoji_panel(
        s,
        k,
        cx.window_width() - 22.,
        cx.window_height() - 40.,
        crate::embeds::Playback::emoji(s, cx.is_reduced_motion()),
        move |s, _, emoji| s.react(&id, emoji),
        State::close_picker,
    );
    let (anchor, placement) = if message.reactions.is_empty() || cx.window_width() < width + 160. {
        (
            format!("more-{}", message.id),
            rune_kit::Placement::BottomEnd,
        )
    } else {
        (
            format!("add-reaction-{}", message.id),
            rune_kit::Placement::RightStart,
        )
    };
    let mut popup_kit = k.clone();
    popup_kit.radius.md = 8.;
    Popover::new(PICKER)
        .anchor_key(anchor.clone())
        .placement(placement)
        .gutter(10.)
        .label("Reagir")
        .width(width)
        .padding(0.0)
        .close_on_escape(true)
        .open(true)
        .focus_return_key(anchor)
        .on_close(|s: &mut State| s.close_picker())
        .child(body)
        .build_overlay(&popup_kit, layer);
}

/// The shared emoji tab, without a trigger or popover. Returns its snapped width and content.
pub fn emoji_panel(
    s: &State,
    k: &Kit,
    max_width: f32,
    max_height: f32,
    playback: crate::embeds::Playback,
    select: impl Fn(&mut State, &mut Tx, Emoji) + Clone + 'static,
    close: impl Fn(&mut State) + 'static,
) -> (f32, El) {
    let query = s.desk.reactions.search.text.trim();
    let server = filtered_server_emojis(s, query);
    let standard = filtered_standard_emojis(query);
    let custom_unicode = custom_unicode_choice(query, &standard);
    let collapsed = &s.desk.reactions.collapsed;
    let usage = &s.desk.reactions.usage;
    let mut recent = Vec::new();
    if query.is_empty() {
        recent.extend(usage.keys().copied());
        recent.sort_unstable_by_key(|i| (std::cmp::Reverse(usage[i]), *i));
        recent.truncate(22);
    }
    let frequent = recent
        .first()
        .filter(|_| !collapsed.contains("frequent"))
        .copied();
    let first_entry = server
        .first()
        .filter(|_| !collapsed.contains("server-emojis"))
        .map(|e| PickEntry::Server { emoji: e.clone() })
        .or_else(|| {
            frequent
                .or_else(|| {
                    standard
                        .iter()
                        .copied()
                        .find(|&i| !collapsed.contains(CHOICES[i].group))
                })
                .map(|index| PickEntry::Standard { index })
        })
        .or_else(|| {
            custom_unicode
                .as_ref()
                .map(|g| PickEntry::CustomUnicode { glyph: g.clone() })
        });
    let first_key = first_entry.as_ref().map(|entry| match entry {
        PickEntry::Standard { index } if Some(*index) == frequent => format!("frequent-{index}"),
        _ => entry.key(),
    });
    let inspected = s.desk.reactions.hovered.as_ref().or(first_entry.as_ref());
    let placeholder = match inspected {
        Some(PickEntry::Standard { index }) => CHOICES[*index].aliases.to_string(),
        Some(entry) => format!(":{}:", entry.emoji().name),
        None => "Buscar emoji".to_string(),
    };
    let first_emoji = first_entry.as_ref().map(PickEntry::emoji);
    let submit = select.clone();
    let first_key_down = first_key.clone();
    let highlight = |button: El, key: &str| {
        if s.desk.reactions.hovered.is_none() && first_key.as_deref() == Some(key) {
            button.fill(k.c.text_base.alpha(0.1))
        } else {
            button
        }
    };
    let search = TextArea::new(&s.desk.reactions.search)
        .plain()
        .label("Buscar emoji")
        .placeholder(placeholder)
        .width(None)
        .auto_grow(1, 1)
        .on_edit(|s: &mut State| {
            s.desk.reactions.hovered = None;
            &mut s.desk.reactions.search
        })
        .on_submit(move |s: &mut State, tx: &mut Tx| {
            if let Some(emoji) = &first_emoji {
                submit(s, tx, emoji.clone());
            }
        })
        .on_key_preview(
            move |s: &mut State, key: &KeyEvent, tx: &mut Tx| match key.key {
                Key::Escape => {
                    close(s);
                    true
                }
                Key::Down => {
                    if let Some(k) = &first_key_down {
                        tx.focus(k.clone(), true);
                        return true;
                    }
                    false
                }
                _ => false,
            },
        )
        .build(k)
        .key(SEARCH_FIELD);

    let columns = ((max_width - 64.) / SIZE).floor().clamp(1., COLUMNS as f32);
    let grid_w = SIZE * columns;
    let height = (max_height - 120.).clamp(96., 578.);
    // Keep all focus targets for keyboard and category jumps, but rasterize only
    // the viewport and a small margin. The grid, including server cells, is fixed-size.
    let rows = |len: usize| len.div_ceil(columns as usize) as f32 * SIZE;
    let top = s.desk.reactions.scroll_row as f32 * SIZE;
    let visible = (top - 2. * SIZE)..(top + height + 2. * SIZE);
    let mut y = GRID_PADDING;
    let width = grid_w + 64.;
    let surface = if k.dark {
        k.c.bg_deep
    } else {
        rune::Color::srgb(0xfbfbfc)
    };
    let grid = rune::Color::srgb(if k.dark { 0x2a2730 } else { 0xdee0e4 });
    let mut sections = col().w(grid_w).gap(SECTION_GAP).shrink_by(0.);
    let mut rail = col().w(46.).items_center().py(8.).gap(8.).fill(surface);
    let jump = |key: &'static str, target: String, label: &'static str, glyph: El| {
        col()
            .key(format!("jump-{key}"))
            .role("button")
            .label(label)
            .focusable(true)
            .focus_ring(2., -2., k.c.border_focus)
            .w(26.)
            .h(26.)
            .center()
            .radius(6.)
            .hover_fill(k.c.surface_hover)
            .child(glyph)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.desk.reactions.collapsed.remove(key);
                tx.scroll_into_view(target.clone())
            })
    };
    let heading = |key: &'static str, label: &str| {
        let folded = collapsed.contains(key);
        row()
            .key(format!("emoji-section-{key}"))
            .role("button")
            .label(label.to_owned())
            .focusable(true)
            .focus_ring(2., -2., k.c.border_focus)
            .items_center()
            .gap(6.)
            .w_full()
            .h(HEADING)
            .children(
                (key == "frequent").then(|| icon(&super::emoji::CLOCK, 16.).color(k.c.text_muted)),
            )
            .px(8.)
            .child(
                text(label.to_owned())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_muted)
                    .truncate(),
            )
            .child(
                icon(
                    if folded {
                        &crate::glyphs::CARET_RIGHT
                    } else {
                        &crate::glyphs::CARET_DOWN
                    },
                    12.,
                )
                .color(k.c.text_muted),
            )
            .on_press(move |s: &mut State, _: &mut Tx| {
                let folded = &mut s.desk.reactions.collapsed;
                if !folded.remove(key) {
                    folded.insert(key);
                }
            })
    };
    if let Some(glyph) = &custom_unicode {
        y += HEADING + SECTION_GAP;
        let use_custom = select.clone();
        let emoji = Emoji {
            name: glyph.clone(),
            id: String::new(),
        };
        sections = sections.child(
            row()
                .key("react-custom-unicode")
                .h(HEADING)
                .role("button")
                .label(format!("Reagir com {glyph}"))
                .focusable(true)
                .focus_ring(2.0, -2.0, k.c.border_focus)
                .w_full()
                .items_center()
                .gap(8.0)
                .px(8.0)
                .py(6.0)
                .radius(k.radius.md)
                .fill(k.c.surface_base)
                .hover_fill(k.c.surface_hover)
                .child(
                    crate::twemoji::image(glyph, 20.)
                        .unwrap_or_else(|| text(glyph.clone()).font(k.ty.body)),
                )
                .child(
                    text("Usar emoji")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                )
                .on_press(move |s: &mut State, tx: &mut Tx| use_custom(s, tx, emoji.clone())),
        );
    }
    if let Some(first) = server.first() {
        y += HEADING + SECTION_GAP;
        if !collapsed.contains("server-emojis") {
            y += rows(server.len()) + SECTION_GAP;
        }
        let guild = s.directory().and_then(|d| s.home.community(d));
        let tile = guild
            .and_then(|g| avatars::tile_icon(s, g, false))
            .unwrap_or_else(|| icon(&crate::glyphs::USERS, 20.).color(k.c.text_muted));
        rail = rail.child(jump(
            "server-emojis",
            format!("react-server-{}", first.id),
            "Servidor",
            tile,
        ));
        sections = sections
            .child(heading(
                "server-emojis",
                guild.map_or("Servidor", |g| g.name.as_str()),
            ))
            .children((!collapsed.contains("server-emojis")).then(|| {
                row()
                    .role("toolbar")
                    .label("Emojis do servidor")
                    .focus_group()
                    .w(grid_w)
                    .flex_wrap()
                    .children(server.iter().map(|e| {
                        highlight(
                            server_choice(s, select.clone(), e, k, playback),
                            &format!("react-server-{}", e.id),
                        )
                    }))
            }));
    }
    for &(key, label, glyph) in GROUPS {
        let frequent = key == "frequent";
        let indices = if frequent {
            std::mem::take(&mut recent)
        } else {
            standard
                .iter()
                .copied()
                .filter(|&i| CHOICES[i].group == key)
                .collect()
        };
        let Some(&first) = indices.first() else {
            continue;
        };
        let target = |i| {
            if frequent {
                format!("frequent-{i}")
            } else {
                choice_key(i)
            }
        };
        rail = rail.child(jump(
            key,
            target(first),
            label,
            icon(glyph, 22.).color(k.c.text_muted),
        ));
        sections = sections.child(heading(key, label));
        y += HEADING + SECTION_GAP;
        let group_height = rows(indices.len());
        if !collapsed.contains(key) {
            sections = sections.child(
                row()
                    .role("toolbar")
                    .label(label)
                    .focus_group()
                    .w(grid_w)
                    .flex_wrap()
                    .children(indices.into_iter().enumerate().map(|(pos, i)| {
                        let row_y = y + (pos / columns as usize) as f32 * SIZE;
                        highlight(
                            standard_choice(
                                select.clone(),
                                i,
                                k,
                                visible
                                    .contains(&row_y)
                                    .then(|| format!("twemoji-{}", target(i))),
                            ),
                            &target(i),
                        )
                        .key(target(i))
                    })),
            );
            y += group_height + SECTION_GAP;
        }
    }
    if server.is_empty() && standard.is_empty() && custom_unicode.is_none() {
        sections = sections.child(
            text("Nenhum emoji encontrado")
                .key("reaction-empty")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w_full()
                .py(8.0)
                .truncate(),
        );
    }

    let mut inspector = row()
        .w_full()
        .h(48.)
        .px(16.)
        .gap(8.)
        .items_center()
        .fill(surface);
    if let Some(entry) = inspected {
        let emoji = entry.emoji();
        let label = match entry {
            PickEntry::Standard { index } => CHOICES[*index].name,
            PickEntry::Server { emoji } => &emoji.name,
            PickEntry::CustomUnicode { .. } => &emoji.name,
        };
        let preview = avatars::emoji(s, avatars::emoji_asset_for(s, &emoji.id), 32., playback)
            .unwrap_or_else(|| emoji_glyph(&emoji.name, k));
        let aliases = match entry {
            PickEntry::Standard { index } => CHOICES[*index].aliases.to_string(),
            _ => format!(":{label}:"),
        };
        inspector = inspector.child(preview).child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(
                    text(label.to_string())
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(aliases)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        );
    }
    let body = col()
        .shrink()
        .min_h(0.)
        .w(width)
        .radius(8.)
        .clip_rounded(8.)
        .fill(if k.dark { grid } else { surface })
        .child(
            row().w_full().padding(12.).child(
                row()
                    .items_center()
                    .w_full()
                    .px(10.)
                    .radius(8.)
                    .border(1., k.c.border_base)
                    .fill(if k.dark {
                        k.c.layer_01
                    } else {
                        rune::Color::srgb(0xd5d5d5)
                    })
                    .child(icon(&crate::glyphs::MAGNIFYING_GLASS, 18.).color(k.c.text_faint))
                    .child(col().grow(1.).min_w(0.).child(search)),
            ),
        )
        .child(
            row()
                .w_full()
                .shrink()
                .min_h(0.)
                .child(rail.scroll(ScrollSpec::default()))
                .child(
                    col()
                        .w(grid_w + 16.)
                        .min_h(0.)
                        .child(
                            col()
                                .key("emoji-scroll")
                                .shrink()
                                .min_h(0.)
                                .w_full()
                                .h(height)
                                .on_scroll_offset_state(|s: &mut State, pos, tx| {
                                    let row = (pos.offset[1] / SIZE) as usize;
                                    if s.desk.reactions.scroll_row == row {
                                        tx.live_only();
                                    } else {
                                        s.desk.reactions.scroll_row = row;
                                    }
                                })
                                .scroll(ScrollSpec::default())
                                .fill(grid)
                                .px(8.)
                                .py(GRID_PADDING)
                                .child(sections),
                        )
                        .child(inspector),
                ),
        );

    (width, body)
}

fn server_choice(
    s: &State,
    select: impl Fn(&mut State, &mut Tx, Emoji) + 'static,
    e: &ServerEmoji,
    k: &Kit,
    playback: crate::embeds::Playback,
) -> El {
    let emoji = Emoji {
        name: e.name.clone(),
        id: e.id.clone(),
    };
    let mut btn = col()
        .key(format!("react-server-{}", e.id))
        .role("button")
        .label(format!(":{}:", e.name))
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .w(SIZE)
        .h(SIZE)
        .center()
        .radius(k.radius.md)
        .hover_fill(k.c.surface_hover);
    let hovered = PickEntry::Server { emoji: e.clone() };
    btn = btn.on_hover(move |s: &mut State| s.desk.reactions.hovered = Some(hovered.clone()));
    if let Some(img) = avatars::emoji(s, avatars::emoji_asset_for(s, &e.id), 32., playback) {
        btn = btn.child(img);
    } else {
        btn = btn.child(
            text(format!(":{}:", e.name))
                .font(k.ty.small)
                .color(k.c.text_base)
                .truncate(),
        );
    }
    btn.on_press(move |s: &mut State, tx: &mut Tx| select(s, tx, emoji.clone()))
}

fn reaction_image(
    s: &State,
    id: &str,
    name: &str,
    size: f32,
    playback: crate::embeds::Playback,
) -> Option<El> {
    if id.is_empty() {
        crate::twemoji::image(name, size)
    } else {
        avatars::emoji(s, avatars::emoji_asset_for(s, id), size, playback)
    }
}

fn emoji_glyph(glyph: &str, k: &Kit) -> El {
    if let Some(image) = crate::twemoji::image(glyph, 32.) {
        return image;
    }
    let mut font = k.ty.body;
    font.size = 32.;
    text(glyph.to_owned())
        .font(font.lh(36.))
        .max_w(SIZE)
        .truncate()
}

fn standard_choice(
    select: impl Fn(&mut State, &mut Tx, Emoji) + 'static,
    i: usize,
    k: &Kit,
    image_key: Option<String>,
) -> El {
    let (glyph, name) = (CHOICES[i].glyph, CHOICES[i].name);
    let emoji = Emoji {
        name: glyph.into(),
        id: String::new(),
    };
    col()
        .role("button")
        .label(name)
        .focusable(true)
        .focus_ring(2.0, -2.0, k.c.border_focus)
        .w(SIZE)
        .h(SIZE)
        .center()
        .radius(k.radius.md)
        .hover_fill(k.c.surface_hover)
        .on_hover(move |s: &mut State| {
            s.desk.reactions.hovered = Some(PickEntry::Standard { index: i })
        })
        .children(image_key.map(|key| emoji_glyph(glyph, k).key(key)))
        .on_press(move |s: &mut State, tx: &mut Tx| select(s, tx, emoji.clone()))
}

fn reactors_overlay(s: &State, k: &Kit, layer: &mut Vec<El>, playback: crate::embeds::Playback) {
    let Some(view) = &s.desk.reactions.reactors else {
        return;
    };
    let Some(msg) = s.message(&view.message) else {
        return;
    };
    let me = s.me().unwrap_or_default();
    let can_mod = s.can_moderate();

    let tabs = col()
        .key("reaction-filters")
        .w(96.)
        .shrink_by(0.)
        .h_full()
        .padding(6.)
        .gap(4.)
        .scroll(ScrollSpec::default())
        .children(msg.reactions.iter().map(|r| {
            let active = same_emoji(r, &view.selected);
            let emoji = Emoji {
                name: r.name.clone(),
                id: r.id.clone(),
            };
            let msg_id = msg.id.clone();
            let glyph = reaction_image(s, &r.id, &r.name, 20., playback).unwrap_or_else(|| {
                text(if r.id.is_empty() {
                    r.name.clone()
                } else {
                    format!(":{}:", r.name)
                })
                .font(k.ty.body)
                .color(k.c.text_base)
                .min_w(0.)
                .truncate()
            });
            let mut tab = row()
                .key(format!("reactors-tab-{}{}", r.name, r.id))
                .role("button")
                .checked(active)
                .label(format!("Reação {}, {}", r.name, r.count))
                .focusable(true)
                .focus_ring(2., -2., k.c.border_focus)
                .w_full()
                .min_h(36.)
                .shrink_by(0.)
                .items_center()
                .gap(8.)
                .px(10.)
                .radius(8.)
                .hover_fill(k.c.surface_hover)
                .child(glyph)
                .child(
                    text(r.count.to_string())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                );
            if active {
                tab = tab.fill(k.c.layer_03);
            }
            tab.on_press(move |s: &mut State, _: &mut Tx| {
                s.inspect_reactions(&msg_id, emoji.clone())
            })
        }));

    let mut body = col().grow(1.).min_w(0.).h_full().px(7.).pb(7.);
    if let Some(refusal) = view.failed {
        let retry_msg = msg.id.clone();
        let retry_emoji = view.selected.clone();
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(col().grow(1.0).min_w(0.0).child(problem(&why(refusal), k)))
                .child(
                    Button::new("Tentar de novo")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            s.inspect_reactions(&retry_msg, retry_emoji.clone())
                        })
                        .build(k)
                        .key("reactors-retry"),
                ),
        );
    }
    if view.loading {
        body = body.child(status("Carregando quem reagiu…", k));
    } else if view.people.is_empty() && view.failed.is_none() {
        body = body.child(status("Ninguém reagiu com este emoji.", k));
    } else if !view.people.is_empty() {
        let mut list = col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        for person in &view.people {
            let can_remove = person.id == me || can_mod;
            let name = message::display_name(person).to_owned();
            let mut item = row()
                .key(format!("reactor-{}", person.id))
                .w_full()
                .items_center()
                .gap(6.)
                .min_h(44.)
                .shrink_by(0.)
                .px(14.)
                .py(8.)
                .child(avatars::face(
                    s,
                    avatars::person_asset(person),
                    &name,
                    24.0,
                    k,
                ))
                .child(
                    text(name.clone())
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                );
            if can_remove {
                let msg_id = msg.id.clone();
                let emoji = view.selected.clone();
                let uid = person.id.clone();
                item = item.child(
                    IconButton::from_el(icon(&REMOVE, 16.).color(k.c.text_faint))
                        .label(format!("Remover reação de {name}"))
                        .variant(IconButtonVariant::Ghost)
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            s.remove_user_reaction(&msg_id, emoji.clone(), &uid)
                        })
                        .build(k)
                        .key(format!("remove-reaction-{}", person.id)),
                );
            }
            list = list.child(item);
        }
        if view.has_more {
            list = list.child(
                Button::new(if view.loading_more {
                    "Carregando…"
                } else {
                    "Carregar mais"
                })
                .variant(ButtonVariant::Ghost)
                .disabled(view.loading_more)
                .on_press(|s: &mut State, _: &mut Tx| s.load_more_reactors())
                .build(k)
                .key("reactors-more"),
            );
        }
        body = body.child(list);
    }

    Dialog::new("reactors", "Quem reagiu")
        .width(580.)
        .height(440.)
        .header(false)
        .open(true)
        .focus_return(FIELD)
        .on_close(|s: &mut State| s.close_reactors())
        .child(
            row()
                .w_full()
                .h_full()
                .radius(16.)
                .fill(k.c.layer_01)
                .child(tabs)
                .child(body),
        )
        .build(k, layer);
}

fn filtered_server_emojis(s: &State, query: &str) -> Vec<ServerEmoji> {
    let Some(dir) = s.directory() else {
        return Vec::new();
    };
    let q = normalize(query.trim_matches(':'));
    let open = s.home.community(dir).map(|c| c.id.as_str());
    let mut out = Vec::new();
    // Open community first, then other communities.
    for community in dir
        .communities
        .iter()
        .filter(|c| Some(c.id.as_str()) == open)
        .chain(
            dir.communities
                .iter()
                .filter(|c| Some(c.id.as_str()) != open),
        )
    {
        for e in &community.emojis {
            if !q.is_empty() && !normalize(&e.name).contains(&q) {
                continue;
            }
            if !out.iter().any(|seen: &ServerEmoji| seen.id == e.id) {
                out.push(e.clone());
            }
        }
    }
    out
}

fn filtered_standard_emojis(query: &str) -> Vec<usize> {
    let q = normalize(query);
    CHOICES
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if q.is_empty() {
                !e.tone
            } else {
                e.glyph == query || e.search.contains(&q)
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// Offers a directly typed/pasted non-ASCII Unicode emoji when it isn't in `CHOICES`.
fn custom_unicode_choice(query: &str, standard: &[usize]) -> Option<String> {
    let q = query.trim();
    if q.is_empty()
        || q.is_ascii()
        || q.chars().any(char::is_whitespace)
        || q.chars().count() > 8
        || q.chars().all(|c| c.is_alphanumeric() || c == ':')
    {
        return None;
    }
    if standard.iter().any(|&i| CHOICES[i].glyph == q) {
        return None;
    }
    Some(q.to_owned())
}

pub(super) fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

fn choice_key(i: usize) -> String {
    format!("react-{i}")
}

/// Opens the picker on one message, for scenes.
pub fn sample(s: &mut State) {
    s.desk.reactions.picker = Some("3".into());
    s.desk.reactions.refused = Some(("3".into(), Refusal::TooMany));
}

/// Opens the picker with a pre-filled search query, for scenes and tests.
#[cfg_attr(not(test), allow(dead_code))]
pub fn open_picker_with_query(s: &mut State, message: &str, query: &str) {
    s.desk.reactions.picker = Some(message.to_owned());
    s.desk.reactions.search = TextEdit::new(query);
}

/// Opens the "Quem reagiu" dialog with pre-populated people, for scenes and tests.
pub fn open_reactors(s: &mut State, message: &str, emoji: Emoji, people: Vec<Person>) {
    let Some(channel) = s.chat.as_ref().map(|c| c.channel.clone()) else {
        return;
    };
    s.desk.reactions.reactors = Some(ReactorsView {
        channel,
        message: message.to_owned(),
        selected: emoji,
        loading: false,
        loading_more: false,
        has_more: false,
        people,
        failed: None,
    });
}
