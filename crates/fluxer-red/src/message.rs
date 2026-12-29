//! One message in the list.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    ops::Range,
};

use fluxer_red_net::{Block, BlockKind, Message, Person, Reply, Run, RunKind};
use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use rune::{El, Link, Span, Tx, col, el, memo, rich, row, text};
use rune_kit::Kit;

use crate::{
    app::State, avatars, chat::find_channel, compose, embeds, home, pictures, prefs::Density,
    profile::ProfileSeed,
};

#[cfg(test)]
std::thread_local! {
    static ROW_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub fn reset_builds() {
    ROW_BUILDS.set(0);
}

#[cfg(test)]
pub fn builds() -> usize {
    ROW_BUILDS.get()
}

pub const FACE: f32 = 40.0;
/// Messages of the same person closer than this share a header.
const TOGETHER: i64 = 7 * 60;
const DEFAULT: u64 = 0;
const REPLY: u64 = 19;

pub struct RowPrep {
    before: Option<String>,
    today: Date,
    zone: TimeZone,
    content: u64,
    goes_on: bool,
    day_label: Option<String>,
    clock: String,
}

fn prepare(s: &State, message: &Message, before: Option<&Message>, today: Date) -> RowPrep {
    let time = local(message, &s.zone);
    let earlier = before.and_then(|m| local(m, &s.zone));
    let new_day = match (&time, &earlier) {
        (Some(time), Some(earlier)) => time.date() != earlier.date(),
        _ => before.is_none(),
    };
    let goes_on = !new_day
        && message.reply.is_none()
        && is_normal(message)
        && before.is_some_and(|m| is_normal(m) && m.author.id == message.author.id)
        && matches!((&time, &earlier), (Some(time), Some(earlier))
            if time.timestamp().as_second() - earlier.timestamp().as_second() < TOGETHER);
    let day_label = (new_day)
        .then(|| time.as_ref().map(|t| day_name(t.date(), today)))
        .flatten();
    let clock = time
        .as_ref()
        .map(|t| {
            if !is_normal(message) {
                return clock(t);
            }
            timestamp(t, today)
        })
        .unwrap_or_default();
    let mut h = DefaultHasher::new();
    message.hash(&mut h);
    RowPrep {
        before: before.map(|m| m.id.clone()),
        today,
        zone: s.zone.clone(),
        content: h.finish(),
        goes_on,
        day_label,
        clock,
    }
}

pub fn view(
    s: &State,
    message: &Message,
    before: Option<&Message>,
    today: Date,
    k: &Kit,
    reduced_motion: bool,
) -> El {
    let mut cache = s.chat.as_ref().unwrap().row_prep.borrow_mut();
    let prior_id = before.map(|m| m.id.as_str());
    if cache
        .get(&message.id)
        .is_none_or(|p| p.before.as_deref() != prior_id || p.today != today || p.zone != s.zone)
    {
        cache.insert(message.id.clone(), prepare(s, message, before, today));
    }
    let p = &cache[&message.id];
    let version = row_version(s, message, p, reduced_motion) ^ u64::from(k.dark);
    memo(message.id.as_str(), version, || {
        #[cfg(test)]
        ROW_BUILDS.set(ROW_BUILDS.get() + 1);
        build(
            s,
            message,
            p.goes_on,
            p.day_label.as_deref(),
            &p.clock,
            k,
            reduced_motion,
        )
    })
}

fn row_version(s: &State, message: &Message, prep: &RowPrep, reduced_motion: bool) -> u64 {
    let mut h = DefaultHasher::new();
    s.prefs.now.hash(&mut h);
    s.allow_unfocused_interaction().hash(&mut h);
    reduced_motion.hash(&mut h);
    prep.content.hash(&mut h);
    prep.goes_on.hash(&mut h);
    prep.day_label.hash(&mut h);
    prep.clock.hash(&mut h);
    prep.zone.iana_name().hash(&mut h);
    is_revealed(s, message).hash(&mut h);
    for b in &message.blocks {
        for run in &b.runs {
            if run.kind == RunKind::Channel {
                let target = s
                    .directory()
                    .and_then(|directory| find_channel(directory, &run.target))
                    .map(|(community, ch)| {
                        (
                            home::channel_name(ch, community.is_some()),
                            home::can_open(ch),
                        )
                    });
                target.hash(&mut h);
            } else if run.kind == RunKind::Role {
                role_name(s, &run.target).hash(&mut h);
            } else if run.kind == RunKind::Time && run.text == "R" {
                let formatted =
                    embeds::format_timestamp(&run.target, &run.text, Timestamp::now(), &s.zone);
                formatted.hash(&mut h);
            }
            if run.kind == RunKind::Emoji && !run.target.is_empty() {
                s.avatars
                    .version(avatars::emoji_run_asset(s, run).as_ref())
                    .hash(&mut h);
            }
        }
    }
    for reaction in &message.reactions {
        if !reaction.id.is_empty() {
            s.avatars
                .version(avatars::emoji_asset_for(s, &reaction.id).as_ref())
                .hash(&mut h);
        }
    }
    for file in &message.files {
        s.pictures.version(&file.id).hash(&mut h);
    }
    for embed in &message.embeds {
        if let Some(media) = &embed.image {
            s.pictures
                .version(&embeds::media_key(&media.url))
                .hash(&mut h);
        }
        if let Some(thumb) = &embed.thumbnail {
            s.pictures
                .version(&embeds::media_key(&thumb.url))
                .hash(&mut h);
        }
    }
    for sticker in &message.stickers {
        s.avatars
            .version(embeds::sticker_asset(sticker).as_ref())
            .hash(&mut h);
    }
    s.avatars
        .version(avatars::person_asset(&message.author).as_ref())
        .hash(&mut h);
    s.role_color(&message.author.id).hash(&mut h);
    crate::chat::is_highlighted(s, &message.id).hash(&mut h);
    s.desk.hash_message_state(&message.id, &mut h);
    h.finish()
}

fn build(
    s: &State,
    message: &Message,
    goes_on: bool,
    day_label: Option<&str>,
    clock: &str,
    k: &Kit,
    reduced_motion: bool,
) -> El {
    let mut out = col().w_full().role("listitem");
    if let Some(label) = day_label {
        out = out.child(day(label, k));
    }
    if !is_normal(message) {
        return out.child(
            row()
                .w_full()
                .gap(12.0)
                .px(16.0)
                .pt(12.0)
                .pl(16.0 + FACE + 12.0)
                .child(
                    text(format!("{} · {clock}", system(message)))
                        .key("system")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                ),
        );
    }

    // The room between message groups, and between the parts of one.
    let density = s.prefs.now.density;
    let group_spacing = f32::from(s.group_spacing(density));
    let (above, inside) = match (density, goes_on) {
        (Density::Cozy, false) => (group_spacing, 1.0),
        (Density::Cozy, true) => (6.0, 1.0),
        (Density::Compact, false) => (group_spacing, 1.0),
        (Density::Compact, true) => (0.0, 1.0),
    };
    let compact = density == Density::Compact;
    let hide_avatar = compact && !s.prefs.now.show_compact_avatars;
    let face = if compact { 16.0 } else { FACE };
    let mut words = col().grow(1.0).min_w(0.0).gap(inside);
    if let Some(reply) = &message.reply {
        words = words.child(answered(reply, k));
    }
    let author = display_name(&message.author);
    let author_color_rgb = s.role_color(&message.author.id);
    let author_color = avatars::role_color(author_color_rgb, k);
    let author_asset = avatars::person_asset(&message.author);
    let author_seed = ProfileSeed {
        user_id: message.author.id.clone(),
        community: s
            .directory()
            .and_then(|d| s.home.community(d))
            .map(|c| c.id.clone()),
        name: author.to_owned(),
        username: None,
        avatar: author_asset.clone(),
        status: None,
        color: author_color_rgb,
        focus_return: Some(format!("profile-author-{}", message.id)),
    };
    if !goes_on {
        let name_seed = author_seed.clone();
        words = words.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(author.to_owned())
                        .key("author")
                        .font(k.ty.body_medium)
                        .color(author_color)
                        .truncate()
                        .focusable(true)
                        .focus_ring(2.0, 2.0, k.c.border_focus)
                        .on_secondary_press({
                            let person = name_seed.clone();
                            move |s: &mut State, _, _| s.profile_menu(person.clone())
                        })
                        .on_press(move |s: &mut State, _: &mut Tx| {
                            s.open_profile(name_seed.clone())
                        }),
                )
                .child(
                    text(clock.to_owned())
                        .key("time")
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .shrink_by(0.0),
                ),
        );
    }
    if !embeds::only_media_link(s, message) {
        let blocks = message.blocks.iter().enumerate();
        words = words.children(blocks.map(|(i, b)| {
            let body = block(s, message, b, k, embeds::Playback::emoji(s, reduced_motion))
                .key(format!("block-{i}"));
            if i > 0 && b.kind == BlockKind::Text {
                col().pt(5.).child(body)
            } else {
                body
            }
        }));
    }
    for file in &message.files {
        words = words.child(pictures::view(s, message, file, k));
    }
    for (i, embed) in message.embeds.iter().enumerate() {
        if embeds::visible(s, embed) {
            words = words.child(embeds::embed_view(
                s,
                &message.id,
                embed,
                i,
                k,
                reduced_motion,
            ));
        }
    }
    if !message.stickers.is_empty() {
        let mut shelf = row().gap(8.0).items_end();
        for (i, sticker) in message.stickers.iter().enumerate() {
            shelf = shelf.child(embeds::sticker_view(
                s,
                &message.id,
                sticker,
                i,
                k,
                reduced_motion,
            ));
        }
        words = words.child(shelf);
    }
    if message.blocks.is_empty()
        && message.files.is_empty()
        && message.embeds.is_empty()
        && message.stickers.is_empty()
    {
        words = words.child(faint(
            "O fluxer-red ainda não mostra o que há nesta mensagem.",
            k,
        ));
    }
    if s.prefs.now.render_reactions {
        words = words.children(compose::reactions(
            s,
            message,
            k,
            embeds::Playback::emoji(s, reduced_motion),
        ));
    }
    if message.edited {
        words = words.child(
            text("editada")
                .key("edited")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    }
    let width = if hide_avatar { 0.0 } else { face };
    let mut side = row()
        .key(format!("profile-author-{}", message.id))
        .w(width)
        .shrink_by(0.0);
    if !hide_avatar && !goes_on {
        let face_seed = author_seed;
        side = side.child(
            row()
                .key(format!("profile-avatar-{}", message.id))
                .size(face, face)
                .role("button")
                .label(format!("Perfil de {author}"))
                .focusable(true)
                .focus_ring(2., 2., k.c.border_focus)
                .shrink_by(0.)
                .child(avatars::face(s, author_asset, author, face, k))
                .on_secondary_press({
                    let person = face_seed.clone();
                    move |s: &mut State, _, _| s.profile_menu(person.clone())
                })
                .on_press(move |s: &mut State, _: &mut Tx| s.open_profile(face_seed.clone())),
        );
    }
    let mut line = row()
        .w_full()
        .gap(if hide_avatar { 0.0 } else { 12.0 })
        .px(16.0)
        .pt(above)
        .pb(if crate::chat::is_highlighted(s, &message.id) {
            6.0
        } else {
            0.0
        })
        .hover_group()
        .child(side)
        .child(words)
        .child(compose::actions(s, message, k));
    if crate::chat::is_highlighted(s, &message.id) {
        line = line.fill(k.c.bg_accent.alpha(0.18));
    }
    out.child(line)
}

/// Whether a person wrote it, and not the server.
pub fn is_normal(message: &Message) -> bool {
    matches!(message.kind, DEFAULT | REPLY)
}

pub(crate) fn inbox_day(
    message: &Message,
    zone: &TimeZone,
    previous: &mut Option<Date>,
    k: &Kit,
) -> Option<El> {
    let date = local(message, zone)?.date();
    if previous.replace(date) == Some(date) {
        return None;
    }
    let weekday = [
        "segunda-feira",
        "terça-feira",
        "quarta-feira",
        "quinta-feira",
        "sexta-feira",
        "sábado",
        "domingo",
    ][date.weekday().to_monday_zero_offset() as usize];
    Some(day(&format!("{weekday}, {}", full_date(date)), k).pb(10.))
}

fn day(name: &str, k: &Kit) -> El {
    let line = || el().grow(1.0).h(1.0).fill(k.c.border_muted);
    row()
        .key("day")
        .w_full()
        .items_center()
        .gap(12.0)
        .px(16.0)
        .pt(18.0)
        .child(line())
        .child(text(name.to_owned()).font(k.ty.small).color(k.c.text_muted))
        .child(line())
}

fn answered(reply: &Reply, k: &Kit) -> El {
    let words = if reply.id.is_empty() {
        "Respondeu a uma mensagem apagada".to_owned()
    } else if reply.text.is_empty() {
        format!("Respondeu a {}", display_name(&reply.author))
    } else {
        format!(
            "Respondeu a {}: {}",
            display_name(&reply.author),
            reply.text
        )
    };
    let label = text(words.clone())
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .w_full()
        .truncate();
    if reply.id.is_empty() {
        return label.key("reply");
    }
    let target = reply.id.clone();
    row()
        .key("reply")
        .role("button")
        .label(format!("Ir para a mensagem respondida: {words}"))
        .focusable(true)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .w_full()
        .radius(k.radius.sm)
        .hover(k.c.bg_deep)
        .child(label)
        .on_press(move |s: &mut State, tx: &mut Tx| s.jump_to_message(&target, tx))
}

fn faint(words: &str, k: &Kit) -> El {
    text(words.to_owned())
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
}

fn block(
    s: &State,
    message: &Message,
    block: &Block,
    k: &Kit,
    emoji_playback: embeds::Playback,
) -> El {
    let words = runs(s, message, &block.runs, k, emoji_playback);
    let covered = block.runs.iter().any(|run| run.is(Run::SPOILER)) && !is_revealed(s, message);
    let indent = 18.0 * block.level as f32;
    match block.kind {
        BlockKind::Text => words.font(k.ty.body),
        BlockKind::Heading => {
            let size = [22.0, 18.0, 16.0][(block.level.clamp(1, 3) - 1) as usize];
            let mut font = k.ty.body_medium;
            font.size = size * k.text_scale();
            words.font(font.lh(font.size * 1.35)).role("heading")
        }
        BlockKind::Small => words.font(k.ty.small).color(k.c.text_muted),
        BlockKind::Quote => row()
            .w_full()
            .gap(10.0)
            .child(
                el().w(3.0)
                    .radius(1.5)
                    .fill(k.c.border_strong)
                    .self_stretch(),
            )
            .child(words.font(k.ty.body).grow(1.0).min_w(0.0)),
        BlockKind::Item => {
            let marker = if block.marker.is_empty() || covered {
                "•"
            } else {
                &block.marker
            };
            row()
                .w_full()
                .gap(8.0)
                .pl(4.0 + indent)
                .child(
                    text(marker.to_owned())
                        .font(k.ty.body)
                        .color(k.c.text_muted)
                        .shrink_by(0.0),
                )
                .child(words.font(k.ty.body).grow(1.0).min_w(0.0))
        }
        BlockKind::Code if covered => words.font(k.ty.body),
        BlockKind::Code => {
            let code: String = block.runs.iter().map(|run| run.text.as_str()).collect();
            let copy_text = code.clone();
            col()
                .w_full()
                .padding(10.0)
                .gap(6.0)
                .radius(k.radius.md)
                .fill(k.c.bg_deep)
                .border(1.0, k.c.border_muted)
                .child(
                    row()
                        .w_full()
                        .items_start()
                        .gap(8.0)
                        .child(
                            text(code)
                                .font(k.ty.mono)
                                .color(k.c.text_base)
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap()
                                .selectable(true),
                        )
                        .child(
                            rune_kit::Button::new("Copiar")
                                .variant(rune_kit::ButtonVariant::Ghost)
                                .on_press(move |_: &mut State, tx: &mut Tx| {
                                    tx.copy(copy_text.clone());
                                })
                                .build(k)
                                .key("copy-code"),
                        ),
                )
        }
    }
}

impl State {
    /// Opens the spoilers of a message, in its text and its images.
    pub fn reveal(&mut self, message: &str) {
        if let Some(chat) = &mut self.chat {
            chat.revealed.push(message.to_owned());
        }
        self.show_pictures();
    }
}

/// Whether the spoilers of the message are open.
pub fn is_revealed(s: &State, message: &Message) -> bool {
    let chat = s.chat.as_ref();
    chat.is_some_and(|chat| chat.revealed.contains(&message.id))
        || match s.prefs.now.render_spoilers {
            crate::prefs::SpoilerMode::OnClick => false,
            crate::prefs::SpoilerMode::Moderator => {
                s.open_channel().is_some_and(|c| c.can_manage_messages)
            }
            crate::prefs::SpoilerMode::Always => true,
        }
}

/// What a press on part of a message does. It goes through the text as a string.
enum Press<'a> {
    Open(&'a str),
    Reveal(&'a str),
    GoTo(&'a str),
}

impl<'a> Press<'a> {
    fn write(&self) -> String {
        match self {
            Self::Open(url) => format!("open {url}"),
            Self::Reveal(message) => format!("reveal {message}"),
            Self::GoTo(channel) => format!("go {channel}"),
        }
    }

    fn read(id: &'a str) -> Option<Self> {
        let (kind, target) = id.split_once(' ')?;
        match kind {
            "open" => Some(Self::Open(target)),
            "reveal" => Some(Self::Reveal(target)),
            "go" => Some(Self::GoTo(target)),
            _ => None,
        }
    }
}

// Split only at whole graphemes, leaving the original message and its markdown untouched.
fn unicode_runs(input: &[Run], revealed: bool) -> std::borrow::Cow<'_, [Run]> {
    let mut out = Vec::new();
    let mut next = 0;
    for (i, run) in input.iter().enumerate() {
        if run.kind != RunKind::Plain
            || run.text.is_ascii()
            || run.is(Run::CODE)
            || (run.is(Run::SPOILER) && !revealed)
        {
            continue;
        }
        let part = |text: &str, kind| Run {
            text: text.to_owned(),
            kind,
            style: run.style,
            target: String::new(),
        };
        let mut start = 0;
        for (at, glyph) in rune_unicode::grapheme_indices(&run.text) {
            let mut chars = glyph.chars();
            if let (Some(c), None) = (chars.next(), chars.next())
                && !rune_unicode::is_emoji_presentation(c)
            {
                continue;
            }
            if crate::twemoji::lookup(glyph).is_none() {
                continue;
            }
            if start == 0 {
                out.extend_from_slice(&input[next..i]);
                next = i + 1;
            }
            if start < at {
                out.push(part(&run.text[start..at], RunKind::Plain));
            }
            out.push(part(glyph, RunKind::Emoji));
            start = at + glyph.len();
        }
        if start > 0 && start < run.text.len() {
            out.push(part(&run.text[start..], RunKind::Plain));
        }
    }
    if out.is_empty() {
        return std::borrow::Cow::Borrowed(input);
    }
    out.extend_from_slice(&input[next..]);
    std::borrow::Cow::Owned(out)
}

fn emoji_image(s: &State, run: &Run, size: f32, playback: embeds::Playback) -> Option<El> {
    if run.target.is_empty() {
        crate::twemoji::image(&run.text, size)
    } else {
        avatars::emoji(s, avatars::emoji_run_asset(s, run), size, playback)
    }
}

fn runs(s: &State, message: &Message, runs: &[Run], k: &Kit, playback: embeds::Playback) -> El {
    let revealed = is_revealed(s, message);
    let runs = &unicode_runs(runs, revealed);
    let has_emoji = runs.iter().any(|run| {
        run.kind == RunKind::Emoji
            && (!run.is(Run::SPOILER) || revealed)
            && (run.target.is_empty()
                || avatars::emoji_run_asset(s, run)
                    .is_some_and(|asset| s.avatars.get(&asset).is_some()))
    });
    if !has_emoji {
        return text_runs(s, message, runs, true, k);
    }
    let only_emojis = runs.iter().all(|run| {
        run.kind == RunKind::Emoji || (run.kind == RunKind::Plain && run.text.trim().is_empty())
    });
    let size = if only_emojis { 44.0 } else { 22.0 };
    let lines = split_run_lines(runs);
    if lines.len() == 1 {
        return emoji_line(s, message, &lines[0], size, 0, k, playback);
    }
    let mut rendered = Vec::with_capacity(lines.len());
    let mut offset = 0;
    for line in &lines {
        rendered.push(emoji_line(s, message, line, size, offset, k, playback));
        offset += line.len();
    }
    col().w_full().gap(2.0).children(rendered)
}

fn split_run_lines(runs: &[Run]) -> Vec<Vec<Run>> {
    let mut lines = vec![Vec::new()];
    for run in runs {
        if run.kind == RunKind::Plain && run.text.contains('\n') {
            for (i, part) in run.text.split('\n').enumerate() {
                if i > 0 {
                    lines.push(Vec::new());
                }
                if !part.is_empty() {
                    lines.last_mut().unwrap().push(Run {
                        text: part.to_owned(),
                        ..run.clone()
                    });
                }
            }
        } else {
            lines.last_mut().unwrap().push(run.clone());
        }
    }
    lines
}

fn emoji_line(
    s: &State,
    message: &Message,
    runs: &[Run],
    size: f32,
    offset: usize,
    k: &Kit,
    playback: embeds::Playback,
) -> El {
    let revealed = is_revealed(s, message);
    let mut parts = Vec::new();
    let mut start = 0;
    for (idx, run) in runs.iter().enumerate() {
        if run.kind == RunKind::Emoji
            && (!run.is(Run::SPOILER) || revealed)
            && let Some(image) = emoji_image(s, run, size, playback)
        {
            if start < idx {
                let seg = &runs[start..idx];
                if !seg
                    .iter()
                    .all(|r| r.kind == RunKind::Plain && r.text.trim().is_empty())
                {
                    parts.push(text_runs(s, message, seg, false, k));
                }
            }

            let line = |y| el().absolute(0., y).size(size, 1.).fill(k.c.text_base);
            parts.push(
                row()
                    .key(format!(
                        "emoji-{}-{}-{}",
                        message.id,
                        run.target,
                        offset + idx
                    ))
                    .role("img")
                    .label(run.text.clone())
                    .items_center()
                    .child(image)
                    .children(run.is(Run::STRIKE).then(|| line(size / 2.)))
                    .children(run.is(Run::UNDERLINE).then(|| line(size - 1.)))
                    // Rune excludes zero-opacity nodes from selection, so hide only the ink.
                    .children(run.target.is_empty().then(|| {
                        rich(
                            run.text.clone(),
                            vec![Span::new(0, run.text.len()).size(size * 0.8)],
                        )
                        .absolute(0., 0.)
                        .size(size, size)
                        .font(k.ty.body.lh(size))
                        .color(k.c.text_base.alpha(0.))
                        .selectable(true)
                        .a11y_hidden()
                    })),
            );
            start = idx + 1;
        }
    }
    if start < runs.len() {
        let seg = &runs[start..];
        if !seg
            .iter()
            .all(|r| r.kind == RunKind::Plain && r.text.trim().is_empty())
        {
            parts.push(text_runs(s, message, seg, false, k));
        }
    }
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(4.0)
        .children(parts)
}

fn styled_text(words: &str, mut style: Span, k: &Kit, spans: &mut Vec<Span>) {
    let offset = style.start;

    for (i, cluster) in rune_unicode::grapheme_indices(words) {
        if cluster.contains('\u{fe0f}')
            || (!cluster.contains('\u{fe0e}')
                && cluster
                    .chars()
                    .any(|c| rune_unicode::lookup(c).is_emoji_presentation()))
        {
            let start = offset + i as u32;
            let end = start + cluster.len() as u32;
            if style.start < start {
                spans.push(Span {
                    end: start,
                    ..style.clone()
                });
            }
            spans.push(
                Span {
                    start,
                    end,
                    ..style.clone()
                }
                .size(k.text_size(22.)),
            );
            style.start = end;
        }
    }
    if style.start < style.end {
        spans.push(style);
    }
}

fn role_name<'a>(s: &'a State, id: &str) -> &'a str {
    s.directory()
        .into_iter()
        .flat_map(|directory| &directory.communities)
        .flat_map(|community| &community.roles)
        .find(|role| role.id == id && !role.name.is_empty())
        .map_or("cargo", |role| &role.name)
}

fn append_run_text(s: &State, message: &Message, run: &Run, words: &mut String) -> bool {
    let place = match run.kind {
        RunKind::Channel => s
            .directory()
            .and_then(|directory| find_channel(directory, &run.target)),
        _ => None,
    };
    match run.kind {
        RunKind::User => words.push_str(&format!("@{}", person(message, &run.target))),
        RunKind::Role => {
            words.push('@');
            words.push_str(role_name(s, &run.target));
        }
        RunKind::Channel => match place {
            Some((community, channel)) => {
                words.push_str(&home::channel_name(channel, community.is_some()));
            }
            None => words.push_str("#canal desconhecido"),
        },
        RunKind::Time => {
            words.push_str(&embeds::format_timestamp(
                &run.target,
                &run.text,
                Timestamp::now(),
                &s.zone,
            ));
        }
        _ => words.push_str(&run.text),
    }
    place.is_some_and(|(_, channel)| home::can_open(channel))
}

pub fn card_matches(s: &State, message: &Message, query: &str) -> bool {
    card_text(s, message).to_lowercase().contains(query)
        || message.blocks.iter().flat_map(|b| &b.runs).any(|run| {
            run.kind == RunKind::Link
                && !run.is(Run::SPOILER)
                && run.target.to_lowercase().contains(query)
        })
}

fn card_text(s: &State, message: &Message) -> String {
    let mut words = String::new();
    for run in card_runs(message) {
        if run.is(Run::SPOILER) {
            words.push_str("[spoiler]");
        } else {
            append_run_text(s, message, &run, &mut words);
        }
    }
    if words.is_empty() {
        crate::panels::preview(message)
    } else {
        words
    }
}

#[test]
fn filter_matches_label_and_destination_but_not_hidden_links() {
    let mut message = crate::chat::sample("1", "Site");
    let run = &mut message.blocks[0].runs[0];
    run.kind = RunKind::Link;
    run.target = "https://example.org".into();
    let s = State::new();
    assert!(card_matches(&s, &message, "site"));
    assert!(card_matches(&s, &message, "example.org"));
    message.blocks[0].runs[0].style = Run::SPOILER;
    assert!(!card_matches(&s, &message, "example.org"));
}

#[test]
fn filter_uses_displayed_names_not_mention_ids() {
    let mut message = crate::chat::sample("1", "<@2>");
    message.people.push(message.author.clone());
    let run = &mut message.blocks[0].runs[0];
    run.kind = RunKind::User;
    run.target = "2".into();
    run.text.clear();
    assert_eq!(card_text(&State::new(), &message), "@Bia");
}

fn card_runs(message: &Message) -> Vec<Run> {
    let mut runs = vec![];
    for block in message.blocks.iter().filter(|b| !b.runs.is_empty()) {
        if !runs.is_empty() {
            runs.push(Run {
                text: "\n".into(),
                kind: RunKind::Plain,
                target: String::new(),
                style: 0,
            });
        }
        runs.extend_from_slice(&block.runs);
    }
    runs
}

pub fn card_preview(s: &State, message: &Message, query: &str, k: &Kit) -> El {
    let runs = card_runs(message);
    if runs.is_empty() {
        return text(crate::panels::preview(message));
    }
    render_runs(s, message, &runs, true, k, Some(query))
}

#[test]
fn preview_keeps_later_paragraphs() {
    let mut message = crate::chat::sample("1", "Antes");
    message
        .blocks
        .extend(crate::chat::sample("2", "Depois").blocks);
    assert_eq!(
        card_runs(&message)
            .iter()
            .map(|r| r.text.as_str())
            .collect::<String>(),
        "Antes\nDepois"
    );
}

fn text_runs(s: &State, message: &Message, runs: &[Run], full: bool, k: &Kit) -> El {
    render_runs(s, message, runs, full, k, None)
}

fn render_runs(
    s: &State,
    message: &Message,
    runs: &[Run],
    full: bool,
    k: &Kit,
    preview: Option<&str>,
) -> El {
    if preview.is_none()
        && runs
            .iter()
            .all(|run| run.kind == RunKind::Plain && run.style == 0)
    {
        let words: String = runs.iter().map(|run| run.text.as_str()).collect();
        let el = if words.is_ascii() {
            text(words)
        } else {
            let mut spans = vec![];
            styled_text(&words, Span::new(0, words.len()), k, &mut spans);
            rich(words, spans)
        }
        .color(k.c.text_base)
        .wrap()
        .selectable(true);
        return if full { el.w_full() } else { el };
    }
    let revealed = preview.is_none() && is_revealed(s, message);
    let mut words = String::new();
    let mut spans = Vec::new();
    let mut links = Vec::new();
    let mut strikes = Vec::new();
    let mut hiding = false;
    let mut mention_gaps = Vec::new();
    let mut after_channel = false;
    for run in runs {
        // Leave room for the mention background outside its clickable range.
        if (run.kind == RunKind::Channel && words.ends_with(' '))
            || (after_channel
                && run.kind == RunKind::Plain
                && run.text.starts_with(|ch: char| ch.is_ascii_punctuation()))
        {
            mention_gaps.push(words.len());
        }
        after_channel = run.kind == RunKind::Channel && (revealed || !run.is(Run::SPOILER));
        let start = words.len();
        if run.is(Run::SPOILER) && !revealed {
            // Styles inside a spoiler split it, but it is still one.
            if !hiding {
                words.push_str("mostrar spoiler");
                let range = start..words.len();
                spans.push(span(&range).color(k.c.text_muted).bg(k.c.bg_deep, 3.0));
                let press = Press::Reveal(&message.id).write();
                links.push(Link::new(range, press).role("button"));
            }
            hiding = true;
            continue;
        }
        hiding = false;
        let can_open = append_run_text(s, message, run, &mut words);
        let range = start..words.len();
        let mut style = span(&range);
        if run.is(Run::STRONG) {
            style = style.bold();
        }
        if run.is(Run::EMPHASIS) {
            style = style.italic();
        }
        if run.is(Run::UNDERLINE) {
            style.underline = Some(k.c.text_base);
        }
        if run.is(Run::CODE) {
            style = style.mono().bg(k.c.bg_deep, 3.0);
        }
        if run.is(Run::STRIKE) {
            strikes.push((range.start, range.end, None));
        }
        match run.kind {
            RunKind::Plain | RunKind::Emoji => {}
            RunKind::Time => {
                style = style.bg(k.c.bg_deep, 3.0);
                if let Some(tip) = embeds::format_tooltip(&run.target, &s.zone) {
                    links.push(Link::new(range, String::new()).help(tip));
                }
            }
            RunKind::Link => {
                style = style.color(k.c.text_accent);

                let press = Press::Open(&run.target).write();
                let link = Link::new(range, press).href(run.target.as_str());
                // A name can say one address and go to another.
                links.push(if run.text == run.target {
                    link
                } else {
                    link.help(run.target.as_str())
                });
            }
            RunKind::User | RunKind::Role | RunKind::Everyone | RunKind::Channel => {
                let accent = k.c.text_accent;
                style = style.color(accent).weight(600.0).bg(accent.alpha(0.20), 3.);
                if can_open {
                    links.push(Link::new(range, Press::GoTo(&run.target).write()));
                }
            }
        }
        if s.prefs.now.always_underline_links && run.kind == RunKind::Link {
            style.underline = Some(k.c.text_accent);
        }
        if s.prefs.now.dim_strikethrough && run.is(Run::STRIKE) {
            let color = style.color.unwrap_or(k.c.text_base);
            style = style.color(color.alpha(0.55));
        }
        if matches!(run.kind, RunKind::Plain | RunKind::Emoji) && !run.is(Run::CODE) {
            styled_text(&run.text, style, k, &mut spans);
            continue;
        }
        spans.push(style);
    }
    if let Some(term) = preview {
        let highlights = crate::search::highlights(&words, term, k);
        return rich(words, spans)
            .strikes(strikes)
            .text_highlights(highlights);
    }
    let mut out = rich(words, spans)
        .color(k.c.text_base)
        .selectable(true)
        .strikes(strikes);
    if full {
        out = out.w_full();
    }
    // Inline boxes leave the original message intact when selecting and copying.
    for at in mention_gaps {
        out = out.inline(
            at,
            rune::InlineBox::new(k.text_size(4.), 1.),
            rune::el().a11y_hidden(),
        );
    }
    for link in links {
        out = out.link(link);
    }
    out.on_link(|s: &mut State, id, tx: &mut Tx| match Press::read(id) {
        Some(Press::Open(url)) => {
            let _ = tx.open_url(url);
        }
        Some(Press::Reveal(message)) => {
            s.reveal(message);
        }
        Some(Press::GoTo(channel)) => s.go_to_channel(channel, tx),
        None => {}
    })
}

fn span(range: &Range<usize>) -> Span {
    Span::new(range.start, range.end)
}

fn person<'a>(message: &'a Message, id: &str) -> &'a str {
    let known = message.people.iter().find(|p| p.id == id);
    known.map_or("pessoa desconhecida", display_name)
}

pub fn display_name(person: &Person) -> &str {
    if person.name.is_empty() {
        "pessoa desconhecida"
    } else {
        &person.name
    }
}

pub fn announcement(s: &State, message: &Message) -> String {
    let mut summary = String::new();
    for block in &message.blocks {
        for run in &block.runs {
            if run.is(Run::SPOILER) {
                if !summary.ends_with(" [spoiler] ") {
                    summary.push_str(" [spoiler] ");
                }
            } else {
                append_run_text(s, message, run, &mut summary);
            }
        }
        summary.push(' ');
    }
    let mut chars = summary.trim().chars();
    let mut content: String = chars.by_ref().take(160).collect();
    if chars.next().is_some() {
        content.push('…');
    }
    if content.is_empty() {
        content = if !message.stickers.is_empty() {
            "Figurinha"
        } else if !message.files.is_empty() {
            "Anexo"
        } else {
            "Nova mensagem"
        }
        .into();
    }
    format!("{}: {content}", display_name(&message.author))
}

/// What a system message says.
fn system(message: &Message) -> String {
    let author = display_name(&message.author);
    let other = message
        .people
        .first()
        .filter(|person| person.id != message.author.id)
        .map(display_name);
    match (message.kind, other) {
        (1, Some(other)) => format!("{author} adicionou {other}"),
        (1, None) => format!("{author} entrou na conversa"),
        (2, Some(other)) => format!("{author} removeu {other}"),
        (2, None) => format!("{author} saiu da conversa"),
        (3, _) => format!("{author} começou uma chamada"),
        (4, _) => format!("{author} mudou o nome da conversa"),
        (5, _) => format!("{author} mudou o ícone da conversa"),
        (6, _) => format!("{author} fixou uma mensagem"),
        (7, _) => format!("{author} entrou na comunidade"),
        (12, _) => format!("{author} fez o canal seguir um canal de anúncios"),
        (18, _) => format!("{author} criou um tópico"),
        _ => "O fluxer-red ainda não mostra este tipo de mensagem".into(),
    }
}

fn local(message: &Message, zone: &TimeZone) -> Option<ZonedDateTime> {
    let time: Timestamp = message.time.parse().ok()?;
    Some(time.to_zoned_datetime(zone.clone()))
}

pub fn timestamp(t: &ZonedDateTime, today: Date) -> String {
    let date = t.date();
    let day = if date == today || date.tomorrow().is_ok_and(|next| next == today) {
        day_name(date, today)
    } else {
        format!("{:02}/{:02}/{}", date.day(), date.month(), date.year())
    };
    format!("{day} às {}", clock(t))
}

fn clock(time: &ZonedDateTime) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

fn day_name(day: Date, today: Date) -> String {
    if day == today {
        return "Hoje".into();
    }
    if day.tomorrow().is_ok_and(|next| next == today) {
        return "Ontem".into();
    }
    full_date(day)
}

fn full_date(day: Date) -> String {
    const MONTHS: [&str; 12] = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ];
    let month = MONTHS[(day.month() - 1) as usize];
    format!("{} de {month} de {}", day.day(), day.year())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Loaded;
    use jiff::civil::date;

    #[test]
    fn announcement_formats_mentions_and_timestamps_without_reading_spoilers() {
        let mut state = State::new();
        let spec = crate::app::spec();
        let (_, setup) = spec
            .scenes
            .iter()
            .find(|(name, _)| *name == "chat")
            .unwrap();
        setup(&mut state);
        state.zone = TimeZone::UTC;
        state.directory_mut().unwrap().communities[0]
            .roles
            .push(fluxer_red_net::Role {
                id: "90".into(),
                name: "Equipe".into(),
                color: 0,
                position: 0,
                permissions: 0,
                managed: false,
            });
        let mut message = crate::chat::sample("1", "Texto");
        message.author.name = "Marina".into();
        message.people.push(Person {
            id: "12".into(),
            name: "Bia".into(),
            avatar: String::new(),
            mention: 0,
        });
        let run = |kind, text: &str, target: &str| Run {
            kind,
            text: text.into(),
            target: target.into(),
            style: 0,
        };
        message.blocks[0].runs = vec![
            run(RunKind::User, "", "12"),
            run(RunKind::Plain, " em ", ""),
            run(RunKind::Channel, "", "102"),
            run(RunKind::Plain, " com ", ""),
            run(RunKind::Role, "", "90"),
            run(RunKind::Plain, " às ", ""),
            run(RunKind::Time, "t", "3660"),
            Run {
                style: Run::SPOILER,
                ..run(RunKind::User, "", "12")
            },
        ];
        assert_eq!(
            announcement(&state, &message),
            "Marina: @Bia em # geral com @Equipe às 01:01 [spoiler]"
        );
        let mut missing = State::new();
        missing.zone = TimeZone::UTC;
        assert_eq!(
            announcement(&missing, &message),
            "Marina: @Bia em #canal desconhecido com @cargo às 01:01 [spoiler]"
        );
        message.blocks.clear();
        assert_eq!(announcement(&state, &message), "Marina: Nova mensagem");
    }

    fn chat_runtime() -> rune::Runtime<State> {
        let spec = crate::app::spec();
        let (_, set) = spec
            .scenes
            .iter()
            .find(|(name, _)| *name == "chat")
            .unwrap();
        let mut state = State::new();
        set(&mut state);
        let mut rt =
            rune::Runtime::new(state, spec.view, (1000.0, 700.0), rune::Env::new(true, 1.0));
        reset_builds();
        rt.frame(1.0 / 60.0);
        assert!(builds() > 1);
        rt
    }

    #[test]
    fn inline_twemoji_preserves_formatting_and_hidden_content() {
        let plain = |s: &str, style| Run {
            text: s.into(),
            style,
            kind: RunKind::Plain,
            target: String::new(),
        };
        let input = [
            plain("Olá 👩🏽‍💻🇧🇷!\n❤️", Run::STRONG),
            plain("🎉", Run::SPOILER),
            plain("👍", Run::CODE),
        ];
        let symbols = [plain("Produto™ © 2026 ©️", 0)];
        let split = unicode_runs(&symbols, false);
        assert_eq!(split[0], plain("Produto™ © 2026 ", 0));
        assert_eq!(split[1].kind, RunKind::Emoji);
        let parts = unicode_runs(&input, false);
        assert_eq!(
            parts
                .iter()
                .filter(|r| r.kind == RunKind::Emoji)
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>(),
            ["👩🏽‍💻", "🇧🇷", "❤️"]
        );
        assert_eq!(parts[0], plain("Olá ", Run::STRONG));
        assert_eq!(parts[3], plain("!\n", Run::STRONG));
        assert_eq!(&parts[5..], &input[1..]);
        assert_eq!(unicode_runs(&input, true)[5].kind, RunKind::Emoji);
    }

    #[test]
    fn days_have_names() {
        let today = date(2027, 1, 1);
        assert_eq!(day_name(today, today), "Hoje");
        assert_eq!(day_name(date(2026, 12, 31), today), "Ontem");
        assert_eq!(day_name(date(2026, 3, 2), today), "2 de março de 2026");
    }

    #[test]
    fn typing_does_not_rebuild_messages() {
        let mut rt = chat_runtime();
        let (x, y) = rt.find("compose").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        reset_builds();
        for ch in ["o", "l", "á", " ", "m", "u", "n", "d", "o"] {
            rt.paste(ch);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(builds(), 0);
    }

    #[test]
    fn editing_one_message_rebuilds_only_that_row() {
        let mut rt = chat_runtime();
        reset_builds();
        rt.update(|s, _| {
            let chat = s.chat.as_mut().unwrap();
            let Loaded::Ready { page, .. } = &mut chat.page else {
                panic!("chat scene should be ready");
            };
            let last = page.messages.last_mut().unwrap();
            last.edited = true;
            last.source.push_str(" (editada)");
            if let Some(block) = last.blocks.first_mut()
                && let Some(run) = block.runs.first_mut()
            {
                run.text.push_str(" (editada)");
            }
            chat.row_prep.get_mut().remove(&last.id);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(builds(), 1);
    }

    #[test]
    fn opening_menu_rebuilds_only_its_message() {
        let mut rt = chat_runtime();
        let target = {
            let Loaded::Ready { page, .. } = &rt.state.chat.as_ref().unwrap().page else {
                panic!("chat scene should be ready");
            };
            page.messages
                .iter()
                .rev()
                .find(|m| rt.find(&format!("more-{}", m.id)).is_some())
                .map(|m| m.id.clone())
                .unwrap()
        };
        let (x, y) = rt.find(&format!("more-{target}")).unwrap();
        reset_builds();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(builds(), 1);
    }

    #[test]
    fn removing_previous_message_rebuilds_grouped_successor() {
        let mut rt = chat_runtime();
        let (removed_idx, successor_id) = {
            let Loaded::Ready { page, .. } = &rt.state.chat.as_ref().unwrap().page else {
                panic!("chat scene should be ready");
            };
            let idx = page
                .messages
                .windows(2)
                .position(|w| w[0].author.id == w[1].author.id && w[1].reply.is_none())
                .expect("chat scene should have a grouped continuation message");
            (idx, page.messages[idx + 1].id.clone())
        };
        reset_builds();
        rt.update(|s, _| {
            let Loaded::Ready { page, .. } = &mut s.chat.as_mut().unwrap().page else {
                panic!("chat scene should be ready");
            };
            page.messages.remove(removed_idx);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            builds(),
            1,
            "only grouped successor {successor_id} should rebuild"
        );
    }
}
