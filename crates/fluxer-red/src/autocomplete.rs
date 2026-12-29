//! Compose-box autocomplete for `@member`, `#channel`, and `:emoji` triggers.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_kit::Kit;

use crate::{app::State, avatars, message::display_name};
use fluxer_red_net::Asset;

const MAX_ITEMS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Member,
    Channel,
    Emoji,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// Byte offset where the trigger character (`@`, `#`, `:`) starts.
    pub start: usize,
    /// Byte offset where the query ends (usually the cursor).
    pub end: usize,
    /// Query text after the trigger character.
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    avatar: Option<Asset>,
    status: String,
    detail: String,
    pub insert: String,
}

#[derive(Default)]
pub struct Autocomplete {
    pub selected: usize,
    /// Byte offset of a trigger the user explicitly dismissed with Escape.
    dismissed: Option<usize>,
    mentions: RefCell<MentionIndex>,
}

#[derive(Default)]
struct MentionIndex {
    chat: Option<(rune::machine::Attempt, u64)>,
    directory: Option<u64>,
    members: u64,
    guild: String,
    entries: Vec<(String, String, Candidate)>,
}

fn mention_matches(s: &State, guild: &str, q: &str) -> Vec<Candidate> {
    let chat = s.chat.as_ref().map(|c| (c.attempt, c.message_revision));
    let directory = s.directory().map(|_| s.directory_revision);
    let members = s.people.mention_revision;
    let mut index = s.autocomplete.mentions.borrow_mut();
    if index.chat != chat
        || index.directory != directory
        || index.members != members
        || index.guild != guild
    {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut by_id = HashMap::new();
        for member in s.people.rows().iter().filter(|m| !m.status.is_empty()) {
            by_id.entry(member.id.as_str()).or_insert(member);
        }
        let mut add = |id: &str, name: &str, avatar: Option<Asset>, fallback_tag: &str| {
            if id.is_empty() || name.is_empty() || !seen.insert(id.to_owned()) {
                return;
            }
            let member = by_id.get(id);
            let tag = member
                .map(|m| m.tag.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(fallback_tag);
            entries.push((
                name.to_lowercase(),
                tag.to_lowercase(),
                Candidate {
                    label: name.to_owned(),
                    avatar,
                    status: member.map_or_else(String::new, |m| m.status.clone()),
                    detail: tag.to_owned(),
                    insert: format!("<@{id}> "),
                },
            ));
        };
        if let Some(page) = s.chat.as_ref().and_then(|chat| chat.page()) {
            for m in page.messages.iter().rev() {
                add(
                    &m.author.id,
                    display_name(&m.author),
                    avatars::person_asset(&m.author),
                    &m.author_tag,
                );
            }
        }
        for row in s
            .people
            .visible_rows()
            .iter()
            .filter(|m| !m.status.is_empty())
        {
            add(
                &row.id,
                &row.name,
                avatars::member_asset(guild, row),
                &row.tag,
            );
        }
        if let Some(directory) = s.directory() {
            for p in directory.direct.iter().flat_map(|dm| &dm.people) {
                add(&p.id, display_name(p), avatars::person_asset(p), "");
            }
        }
        *index = MentionIndex {
            chat,
            directory,
            members,
            guild: guild.to_owned(),
            entries,
        };
    }
    index
        .entries
        .iter()
        .filter(|(name, tag, _)| name.contains(q) || tag.contains(q))
        .take(MAX_ITEMS)
        .map(|(_, _, candidate)| candidate.clone())
        .collect()
}

impl Autocomplete {
    pub fn reset(&mut self) {
        self.selected = 0;
        self.dismissed = None;
    }
}

/// Curated Portuguese + English emoji names for `:emoji` autocomplete.
pub(crate) const EMOJIS: &[(&str, &str)] = &[
    ("alegria", "😂"),
    ("joy", "😂"),
    ("risos", "🤣"),
    ("sorriso", "😊"),
    ("smile", "😊"),
    ("coracao", "❤️"),
    ("heart", "❤️"),
    ("festa", "🎉"),
    ("tada", "🎉"),
    ("fogo", "🔥"),
    ("fire", "🔥"),
    ("ok", "👍"),
    ("thumbsup", "👍"),
    ("aplausos", "👏"),
    ("clap", "👏"),
    ("olhos", "👀"),
    ("eyes", "👀"),
    ("foguete", "🚀"),
    ("rocket", "🚀"),
    ("estrela", "⭐"),
    ("star", "⭐"),
    ("check", "✅"),
    ("pensando", "🤔"),
    ("thinking", "🤔"),
    ("triste", "😢"),
    ("cry", "😢"),
    ("100", "💯"),
    ("forca", "💪"),
    ("aceno", "👋"),
    ("wave", "👋"),
    ("cafe", "☕"),
    ("coffee", "☕"),
];

/// Finds an active `@`, `#`, or `:` trigger right before `cursor` (byte offset).
pub fn active_trigger(input: &str, cursor: usize) -> Option<Trigger> {
    let end = cursor.min(input.len());
    if !input.is_char_boundary(end) {
        return None;
    }
    let before = &input[..end];
    let token_start = before.rfind(|c: char| c.is_whitespace()).map_or(0, |i| {
        i + before[i..].chars().next().map_or(1, char::len_utf8)
    });
    let token = &before[token_start..];
    let mut chars = token.chars();
    let first = chars.next()?;
    let rest = chars.as_str();
    let kind = match first {
        '@' => TriggerKind::Member,
        '#' => TriggerKind::Channel,
        ':' if !rest.is_empty() && !rest.contains(':') => TriggerKind::Emoji,
        _ => return None,
    };
    Some(Trigger {
        kind,
        start: token_start,
        end,
        query: rest.to_owned(),
    })
}

/// Computes matching candidates for the active trigger in the open channel.
pub fn candidates(s: &State) -> Option<(Trigger, Vec<Candidate>)> {
    let compose = s.compose_ref()?;
    let cursor = compose.text.focus.min(compose.text.text.len());
    let trigger = active_trigger(&compose.text.text, cursor)?;
    if s.autocomplete.dismissed == Some(trigger.start) {
        return None;
    }
    let q = trigger.query.to_lowercase();
    let mut out = Vec::new();
    match trigger.kind {
        TriggerKind::Member => {
            let guild = s
                .directory()
                .and_then(|d| s.home.community(d))
                .map_or("", |g| g.id.as_str());
            out = mention_matches(s, guild, &q);
            if !guild.is_empty() && s.open_channel().is_some_and(|ch| ch.can_mention_everyone) {
                let broadcasts = [
                    (
                        "@everyone",
                        "Notificar todos que têm permissão para ver este canal.",
                    ),
                    (
                        "@here",
                        "Notificar todos online que têm permissão para ver este canal.",
                    ),
                ];
                let mut extra = Vec::new();
                for (label, detail) in broadcasts {
                    if label.contains(&q) {
                        extra.push(Candidate {
                            label: label.into(),
                            insert: format!("{label} "),
                            avatar: None,
                            status: String::new(),
                            detail: detail.into(),
                        });
                    }
                }
                out.truncate(MAX_ITEMS - extra.len());
                out.extend(extra);
            }
        }
        TriggerKind::Channel => {
            if let Some(directory) = s.directory()
                && let Some(community) = s.home.community(directory)
            {
                for ch in &community.channels {
                    // Text / announcement channels (kind 0 or 5).
                    if (ch.kind == 0 || ch.kind == 5)
                        && (q.is_empty() || ch.name.to_lowercase().contains(&q))
                    {
                        out.push(Candidate {
                            label: ch.name.clone(),
                            avatar: None,
                            detail: String::new(),
                            status: String::new(),
                            insert: format!("<#{}> ", ch.id),
                        });
                    }
                }
            }
        }
        TriggerKind::Emoji => {
            let mut seen = HashSet::new();
            for &(name, glyph) in EMOJIS {
                if name.contains(&q) && seen.insert(glyph) {
                    out.push(Candidate {
                        label: format!(":{name}:"),
                        avatar: None,
                        detail: String::new(),
                        status: String::new(),
                        insert: format!("{glyph} "),
                    });
                }
            }
        }
    }
    out.truncate(MAX_ITEMS);
    if out.is_empty() {
        None
    } else {
        Some((trigger, out))
    }
}

impl State {
    /// Applies the chosen autocomplete candidate into the compose box.
    pub fn apply_completion(&mut self, trigger: &Trigger, insert: &str) -> bool {
        let Some(compose) = self.compose() else {
            return false;
        };
        let text = &compose.text.text;
        if trigger.start > trigger.end || trigger.end > text.len() {
            return false;
        }
        let mut next =
            String::with_capacity(text.len() - (trigger.end - trigger.start) + insert.len());
        next.push_str(&text[..trigger.start]);
        next.push_str(insert);
        let new_cursor = next.len();
        next.push_str(&text[trigger.end..]);
        compose.text.text = next;
        compose.text.focus = new_cursor;
        compose.text.anchor = new_cursor;
        self.autocomplete.reset();
        true
    }

    /// Handles Up / Down / Tab / Enter / Escape while autocomplete is open.
    pub fn on_autocomplete_key(&mut self, key: &KeyEvent) -> bool {
        if !matches!(key.key, Key::Down | Key::Up | Key::Tab | Key::Escape)
            && !(key.key == Key::Enter && !key.mods.shift)
        {
            return false;
        }
        let Some((trigger, list)) = candidates(self) else {
            return false;
        };
        match key.key {
            Key::Down => {
                self.autocomplete.selected = (self.autocomplete.selected + 1) % list.len();
                true
            }
            Key::Up => {
                let len = list.len();
                self.autocomplete.selected = (self.autocomplete.selected + len - 1) % len;
                true
            }
            Key::Tab => {
                let idx = self.autocomplete.selected.min(list.len() - 1);
                let insert = list[idx].insert.clone();
                self.apply_completion(&trigger, &insert)
            }
            Key::Enter if !key.mods.shift => {
                let idx = self.autocomplete.selected.min(list.len() - 1);
                let insert = list[idx].insert.clone();
                self.apply_completion(&trigger, &insert)
            }
            Key::Escape => {
                self.autocomplete.dismissed = Some(trigger.start);
                true
            }
            _ => false,
        }
    }
}

/// Renders the inline autocomplete popup right above the compose box when active.
pub fn view(s: &State, k: &Kit, compact: bool) -> Option<El> {
    let (trigger, list) = candidates(s)?;
    let selected = s.autocomplete.selected.min(list.len() - 1);
    let surface = if k.dark {
        k.c.bg_deep
    } else {
        rune::Color::srgb(0xfbfbfc)
    };
    let mut box_el = col()
        .key("autocomplete")
        .role("listbox")
        .label("Sugestões")
        .w_full()
        .px(6.0)
        .py(8.0)
        .gap(4.0)
        .radius(8.)
        .box_shadow(rune::Shadow {
            y: 8.,
            blur: 16.,
            color: rune::Color::srgb(0).alpha(0.24),
            ..Default::default()
        })
        .fill(surface)
        .border(1.0, k.c.border_base)
        .child(
            text(match trigger.kind {
                TriggerKind::Member
                    if s.directory().and_then(|d| s.home.community(d)).is_some() =>
                {
                    "Membros"
                }
                TriggerKind::Member => "Usuários",
                TriggerKind::Channel => "Canais",
                TriggerKind::Emoji => "Emojis",
            })
            .font(k.ty.small_medium)
            .color(k.c.text_muted)
            .px(6.)
            .py(4.),
        );
    for (i, item) in list.iter().enumerate() {
        if i > 0 && item.insert.starts_with('@') && !list[i - 1].insert.starts_with('@') {
            box_el = box_el.child(row().w_full().h(1.).fill(k.c.border_muted));
        }
        let active = i == selected;
        let trig = trigger.clone();
        let insert = item.insert.clone();
        let leading = match trigger.kind {
            TriggerKind::Member => {
                let mut face = avatars::face(s, item.avatar.clone(), &item.label, 24., k);
                if !item.status.is_empty() {
                    let color = match item.status.as_str() {
                        "online" => k.c.success.icon,
                        "idle" => rune::Color::srgb(0xffb000),
                        "dnd" => k.c.danger.icon,
                        _ => k.c.text_faint,
                    };
                    face = face.child(
                        row()
                            .size(11., 11.)
                            .radius(6.)
                            .border(2., surface)
                            .fill(color)
                            .center()
                            .children(match item.status.as_str() {
                                "idle" => Some(row().size(6., 6.).radius(3.).fill(surface).pin(
                                    Some(1.),
                                    Some(1.),
                                    None,
                                    None,
                                )),
                                "dnd" => Some(row().size(5., 2.).radius(1.).fill(surface)),
                                "offline" => Some(row().size(4., 4.).radius(2.).fill(surface)),
                                _ => None,
                            })
                            .pin(None, None, Some(-1.), Some(-1.))
                            .a11y_hidden(),
                    );
                }
                face
            }
            TriggerKind::Channel => rune::icon(&crate::glyphs::HASH, 16.).color(k.c.text_muted),
            TriggerKind::Emoji => crate::twemoji::image(item.insert.trim(), 20.)
                .unwrap_or_else(|| text(item.insert.trim().to_owned()).font(k.ty.body))
                .w(24.),
        };
        let mut line = row()
            .key(format!("ac-{i}"))
            .role("option")
            .a11y_selected(active)
            .label(item.label.clone())
            .w_full()
            .px(6.)
            .py(if compact { 2. } else { 6. })
            .gap(8.)
            .items_center()
            .radius(8.)
            .children((!item.insert.starts_with('@')).then_some(leading))
            .child(
                text(item.label.clone())
                    .font(k.ty.body.lh(20.))
                    .color(k.c.text_base)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .children((!item.detail.is_empty()).then(|| {
                text(item.detail.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .min_w(0.)
                    .truncate()
            }));
        if active {
            line = line.fill(k.c.text_base.alpha(0.05));
        } else {
            line = line.hover(k.c.surface_hover);
        }
        line = line.on_press(move |s: &mut State, _: &mut Tx| {
            s.apply_completion(&trig, &insert);
        });
        box_el = box_el.child(line);
    }
    Some(box_el)
}

/// Populates an active `@` mention autocomplete scene for screenshots and tests.
pub fn sample_scene(s: &mut State) {
    s.chat = Some(crate::app::sample_chat(crate::chat::samples()));
    if let Some(compose) = s.compose() {
        compose.text.text = "Oi @b".into();
        compose.text.focus = compose.text.text.len();
        compose.text.anchor = compose.text.focus;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_detects_member_channel_and_emoji_at_cursor() {
        let t = active_trigger("oi @bi", 6).unwrap();
        assert_eq!(t.kind, TriggerKind::Member);
        assert_eq!(t.start, 3);
        assert_eq!(t.query, "bi");

        let t = active_trigger("veja #ger", 9).unwrap();
        assert_eq!(t.kind, TriggerKind::Channel);
        assert_eq!(t.query, "ger");

        let t = active_trigger("legal :fes", 10).unwrap();
        assert_eq!(t.kind, TriggerKind::Emoji);
        assert_eq!(t.query, "fes");

        assert!(active_trigger("a:b", 3).is_none());
        assert!(active_trigger("oi :", 4).is_none());
        assert!(active_trigger("oi :festa:", 10).is_none());
    }

    #[test]
    fn tab_completes_member_channel_and_emoji_in_compose() {
        let spec = crate::app::spec();
        let (_, set) = spec
            .scenes
            .iter()
            .find(|(name, _)| *name == "chat-autocomplete")
            .unwrap();
        let mut state = State::new();
        set(&mut state);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: rune::Mods::default(),
        };
        assert!(state.on_autocomplete_key(&tab));
        assert_eq!(state.compose().unwrap().text.text, "Oi <@2> ");

        // Channel autocomplete
        {
            let c = state.compose().unwrap();
            c.text.text = "vai em #ger".into();
            c.text.focus = c.text.text.len();
        }
        assert!(state.on_autocomplete_key(&tab));
        assert_eq!(state.compose().unwrap().text.text, "vai em <#102> ");

        // Emoji autocomplete
        {
            let c = state.compose().unwrap();
            c.text.text = "boa :festa".into();
            c.text.focus = c.text.text.len();
        }
        assert!(state.on_autocomplete_key(&tab));
        assert_eq!(state.compose().unwrap().text.text, "boa 🎉 ");
    }
}
