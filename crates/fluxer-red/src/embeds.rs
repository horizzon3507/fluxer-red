//! Message embeds, stickers, and formatted `<t:unix:style>` timestamps.

use fluxer_red_net::{Asset, Embed, EmbedMedia, Sticker};
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use rune::{
    Color, El, Tx, col, el,
    image::{AnimationControl, Image, SurfaceFit},
    row, text,
};
use rune_kit::Kit;

use crate::{app::State, prefs::StickerAnimation};

const EMBED_MAX_WIDTH: f32 = EMBED_IMAGE_MAX_W + 30.0;
const EMBED_IMAGE_MAX_W: f32 = 400.0;
const EMBED_IMAGE_MAX_H: f32 = 260.0;
const THUMB_SIZE: f32 = 72.0;
const STICKER_SIZE: f32 = 128.0;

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

const WEEKDAYS: [&str; 7] = [
    "segunda-feira",
    "terça-feira",
    "quarta-feira",
    "quinta-feira",
    "sexta-feira",
    "sábado",
    "domingo",
];

/// Cache key in `Pictures` for an embed image or thumbnail URL.
pub fn media_key(url: &str) -> String {
    format!("embed:{url}")
}

/// CDN asset for a sticker, if it is a raster/GIF format (`1`, `2`, `4`).
pub fn sticker_asset(sticker: &Sticker) -> Option<Asset> {
    if sticker.id.is_empty() || !matches!(sticker.format, 1 | 2 | 4) {
        return None;
    }
    Some(Asset::Sticker {
        id: sticker.id.clone(),
        format: sticker.format,
    })
}

/// Formats a `<t:UNIX:STYLE>` timestamp in Portuguese for display inside a message.
pub fn format_timestamp(unix_str: &str, style: &str, now: Timestamp, zone: &TimeZone) -> String {
    let Ok(secs) = unix_str.parse::<i64>() else {
        return format!("<t:{unix_str}>");
    };
    let Ok(ts) = Timestamp::from_second(secs) else {
        return format!("<t:{unix_str}>");
    };
    let dt = ts.to_zoned_datetime(zone.clone());
    match style {
        "t" => format!("{:02}:{:02}", dt.hour(), dt.minute()),
        "T" => format!("{:02}:{:02}:{:02}", dt.hour(), dt.minute(), dt.second()),
        "d" => format!("{:02}/{:02}/{:04}", dt.day(), dt.month(), dt.year()),
        "D" => format_long_date(&dt),
        "F" => format!(
            "{}, {} às {:02}:{:02}",
            WEEKDAYS[dt.weekday().to_monday_zero_offset() as usize],
            format_long_date(&dt),
            dt.hour(),
            dt.minute()
        ),
        "R" => format_relative(secs - now.as_second()),
        _ => format!(
            "{} às {:02}:{:02}",
            format_long_date(&dt),
            dt.hour(),
            dt.minute()
        ),
    }
}

/// Full date string used as tooltip (`help`) on `<t:UNIX:STYLE>` pills.
pub fn format_tooltip(unix_str: &str, zone: &TimeZone) -> Option<String> {
    let secs = unix_str.parse::<i64>().ok()?;
    let ts = Timestamp::from_second(secs).ok()?;
    let dt = ts.to_zoned_datetime(zone.clone());
    Some(format!(
        "{}, {} às {:02}:{:02}",
        WEEKDAYS[dt.weekday().to_monday_zero_offset() as usize],
        format_long_date(&dt),
        dt.hour(),
        dt.minute()
    ))
}

fn format_long_date(dt: &ZonedDateTime) -> String {
    let month = MONTHS[(dt.month() - 1) as usize];
    format!("{} de {month} de {}", dt.day(), dt.year())
}

fn format_relative(delta: i64) -> String {
    let abs = delta.unsigned_abs();
    let future = delta > 0;
    if abs < 45 {
        return if future {
            "em alguns segundos".into()
        } else {
            "agora".into()
        };
    }
    let (n, singular, plural) = if abs < 3600 {
        ((abs + 30) / 60, "minuto", "minutos")
    } else if abs < 86_400 {
        ((abs + 1800) / 3600, "hora", "horas")
    } else if abs < 2_592_000 {
        ((abs + 43_200) / 86_400, "dia", "dias")
    } else if abs < 31_536_000 {
        ((abs + 1_296_000) / 2_592_000, "mês", "meses")
    } else {
        ((abs + 15_768_000) / 31_536_000, "ano", "anos")
    };
    let unit = if n == 1 { singular } else { plural };
    if future {
        format!("em {n} {unit}")
    } else {
        format!("há {n} {unit}")
    }
}

pub fn standalone(embed: &Embed) -> Option<&EmbedMedia> {
    if !embed.title.is_empty()
        || !embed.description.is_empty()
        || !embed.author.is_empty()
        || !embed.footer.is_empty()
        || !embed.timestamp.is_empty()
        || !embed.fields.is_empty()
    {
        return None;
    }
    embed.image.as_ref().or(embed.thumbnail.as_ref())
}

pub fn visible(s: &State, embed: &Embed) -> bool {
    if standalone(embed).is_some() {
        s.prefs.now.inline_embed_media
    } else {
        s.prefs.now.render_embeds
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    Auto,
    Hover,
    Still,
}

pub struct HoveredMedia {
    key: String,
    control: AnimationControl,
}

impl Playback {
    pub fn gif(s: &State, picker: bool, reduced_motion: bool) -> Self {
        let auto = if picker {
            s.prefs.now.gif_picker_auto_play
        } else {
            s.prefs.now.gif_auto_play
        };
        if !s.allow_unfocused_interaction() {
            Self::Still
        } else if auto && !reduced_motion {
            Self::Auto
        } else {
            Self::Hover
        }
    }

    pub fn sticker(s: &State, reduced_motion: bool) -> Self {
        if !s.allow_unfocused_interaction() {
            return Self::Still;
        }
        match s.prefs.now.sticker_animation {
            StickerAnimation::Always if !reduced_motion => Self::Auto,
            StickerAnimation::Always | StickerAnimation::Interact => Self::Hover,
            StickerAnimation::Never => Self::Still,
        }
    }

    pub fn emoji(s: &State, reduced_motion: bool) -> Self {
        if s.prefs.now.animate_emojis && !reduced_motion && s.allow_unfocused_interaction() {
            Self::Auto
        } else {
            Self::Still
        }
    }

    pub fn draw(self, s: &State, key: String, view: El, img: &Image, fit: SurfaceFit) -> El {
        if self == Self::Auto || !img.is_animated() {
            return view.pixels_fit(img.pixels(), fit);
        }
        let key = (self == Self::Hover).then(|| format!("{key}/{}", img.pixels().id()));
        let control = s
            .hovered_media
            .as_ref()
            .filter(|hover| key.as_ref() == Some(&hover.key))
            .map_or_else(
                || {
                    let control = AnimationControl::new();
                    control.pause();
                    control.seek_frame(0);
                    control
                },
                |hover| hover.control.clone(),
            );
        let view = view.pixels_fit(&img.controlled(&control), fit);
        if let Some(key) = key {
            view.on_hover_change(move |s: &mut State, hovered, _| {
                if hovered {
                    control.play();
                    s.hovered_media = Some(HoveredMedia {
                        key: key.clone(),
                        control: control.clone(),
                    });
                } else {
                    control.pause();
                    control.seek_frame(0);
                    if s.hovered_media
                        .as_ref()
                        .is_some_and(|hover| hover.key == key)
                    {
                        s.hovered_media = None;
                    }
                }
            })
        } else {
            view
        }
    }
}

fn animated_media<'a>(s: &State, embed: &'a Embed) -> Option<&'a EmbedMedia> {
    standalone(embed).filter(|m| {
        s.pictures
            .image(&media_key(&m.url))
            .is_some_and(|img| img.is_animated())
    })
}

pub fn only_media_link(s: &State, message: &fluxer_red_net::Message) -> bool {
    let source = message.source.trim();
    s.prefs.now.inline_embed_media
        && (source.starts_with("https://") || source.starts_with("http://"))
        && !source.contains(char::is_whitespace)
        && !message.embeds.is_empty()
        && message
            .embeds
            .iter()
            .all(|e| animated_media(s, e).is_some())
}

/// Renders one embed card.
pub fn embed_view(
    s: &State,
    message: &str,
    embed: &Embed,
    index: usize,
    k: &Kit,
    reduced_motion: bool,
) -> El {
    let key = format!("message/{message}/embed/{index}");
    let playback = Playback::gif(s, false, reduced_motion);
    if let Some(media) = standalone(embed) {
        return embed_image(s, key, media, k, playback).key(format!("embed-{index}"));
    }
    let stripe = if embed.color != 0 && embed.color <= 0xFF_FFFF {
        Color::srgb(embed.color as u32)
    } else {
        k.c.border_strong
    };

    let mut body = col().grow(1.0).min_w(0.0).gap(6.0);
    if !embed.author.is_empty() {
        let author = text(embed.author.clone())
            .font(k.ty.small_medium)
            .color(k.c.text_muted)
            .wrap();
        if !embed.author_url.is_empty() {
            let url = embed.author_url.clone();
            body = body.child(
                el().role("link")
                    .label(embed.author.clone())
                    .focusable(true)
                    .child(author)
                    .on_press(move |_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(&url);
                    }),
            );
        } else {
            body = body.child(author);
        }
    }
    if !embed.title.is_empty() {
        let title_color = if embed.url.is_empty() {
            k.c.text_base
        } else {
            k.c.text_accent
        };
        let title = text(embed.title.clone())
            .font(k.ty.body_medium)
            .color(title_color)
            .w_full()
            .wrap();
        if !embed.url.is_empty() {
            let url = embed.url.clone();
            body = body.child(
                el().role("link")
                    .label(embed.title.clone())
                    .focusable(true)
                    .w_full()
                    .child(title)
                    .on_press(move |_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(&url);
                    }),
            );
        } else {
            body = body.child(title);
        }
    }
    if !embed.description.is_empty() {
        body = body.child(
            text(embed.description.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .w_full()
                .wrap()
                .selectable(true),
        );
    }
    if !embed.fields.is_empty() {
        body = body.child(embed_fields(embed, k));
    }

    let mut content = col().grow(1.0).min_w(0.0).gap(12.0).padding(12.0);
    if let Some(thumb) = &embed.thumbnail {
        let mut header = row().w_full().gap(10.0).items_start().child(body);
        if let Some(img) = s.pictures.image(&media_key(&thumb.url)) {
            header = header.child(
                playback.draw(
                    s,
                    format!("{key}/thumbnail"),
                    el().w(THUMB_SIZE)
                        .h(THUMB_SIZE)
                        .shrink_by(0.0)
                        .radius(k.radius.sm),
                    img,
                    SurfaceFit::Fit,
                ),
            );
        }
        content = content.child(header);
    } else {
        content = content.child(body);
    }

    if let Some(media) = &embed.image {
        content = content.child(embed_image(s, key, media, k, playback));
    }

    let footer_text = embed_footer_text(embed, &s.zone);
    if !footer_text.is_empty() {
        content = content.child(
            text(footer_text)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .w_full()
                .wrap(),
        );
    }

    row()
        .key(format!("embed-{index}"))
        .max_w(EMBED_MAX_WIDTH)
        .w_full()
        .radius(k.radius.md)
        .fill(k.c.bg_deep)
        .border(1.0, k.c.border_muted)
        .child(el().w(4.0).shrink_by(0.0).fill(stripe).self_stretch())
        .child(content)
}

fn embed_fields(embed: &Embed, k: &Kit) -> El {
    let mut rows = col().w_full().gap(6.0);
    let mut i = 0;
    while i < embed.fields.len() {
        if embed.fields[i].inline {
            let mut line = row().w_full().gap(12.0).items_start();
            let mut count = 0;
            while i < embed.fields.len() && embed.fields[i].inline && count < 3 {
                line = line.child(field_cell(&embed.fields[i], true, k));
                i += 1;
                count += 1;
            }
            rows = rows.child(line);
        } else {
            rows = rows.child(field_cell(&embed.fields[i], false, k));
            i += 1;
        }
    }
    rows
}

fn field_cell(field: &fluxer_red_net::EmbedField, inline: bool, k: &Kit) -> El {
    let mut cell = col().min_w(0.0).gap(2.0);
    if inline {
        cell = cell.grow(1.0);
    } else {
        cell = cell.w_full();
    }
    if !field.name.is_empty() {
        cell = cell.child(
            text(field.name.clone())
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .w_full()
                .wrap(),
        );
    }
    if !field.value.is_empty() {
        cell = cell.child(
            text(field.value.clone())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .w_full()
                .wrap()
                .selectable(true),
        );
    }
    cell
}

fn embed_image(
    s: &State,
    playback_key: String,
    media: &EmbedMedia,
    k: &Kit,
    playback: Playback,
) -> El {
    let [w, h] = fit_media(media, EMBED_IMAGE_MAX_W, EMBED_IMAGE_MAX_H);
    let key = media_key(&media.url);
    let frame = el().w(w).h(h).radius(k.radius.sm).fill(k.c.bg_base);
    if let Some(img) = s.pictures.image(&key) {
        let item = crate::pictures::Lightbox {
            id: key,
            name: "Imagem do embed".into(),
            url: media.url.clone(),
            width: media.width,
            height: media.height,
            size: 0,
            external: true,
        };
        let mut frame = frame
            .role("button")
            .label("Ampliar imagem do embed")
            .focusable(true)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .on_press(move |s: &mut State, _: &mut Tx| s.open_lightbox(item.clone()));
        frame = playback.draw(s, playback_key, frame, img, SurfaceFit::Fit);
        if img.is_animated() {
            frame = frame.child(
                col()
                    .pin(Some(8.), Some(8.), None, None)
                    .w(32.)
                    .h(20.)
                    .center()
                    .radius(4.)
                    .fill(Color::BLACK.alpha(0.8))
                    .child(
                        text("GIF")
                            .font(rune::TextStyle {
                                size: 12.,
                                ..k.ty.ui_medium
                            })
                            .color(Color::WHITE),
                    ),
            );
        }
        frame
    } else {
        frame
    }
}

pub fn fit_media(media: &EmbedMedia, max_w: f32, max_h: f32) -> [f32; 2] {
    if media.width == 0 || media.height == 0 {
        return [max_w.min(320.0), max_h.min(180.0)];
    }
    let scale = (max_w / media.width as f32)
        .min(max_h / media.height as f32)
        .min(1.0);
    [
        (media.width as f32 * scale).max(48.0),
        (media.height as f32 * scale).max(48.0),
    ]
}

fn embed_footer_text(embed: &Embed, zone: &TimeZone) -> String {
    let date = embed.timestamp.parse::<Timestamp>().ok().map(|ts| {
        let dt = ts.to_zoned_datetime(zone.clone());
        format!(
            "{:02}/{:02}/{:04} {:02}:{:02}",
            dt.day(),
            dt.month(),
            dt.year(),
            dt.hour(),
            dt.minute()
        )
    });
    match (embed.footer.is_empty(), date) {
        (false, Some(date)) => format!("{} · {date}", embed.footer),
        (false, None) => embed.footer.clone(),
        (true, Some(date)) => date,
        (true, None) => String::new(),
    }
}

/// Renders one sticker.
pub fn sticker_view(
    s: &State,
    message: &str,
    sticker: &Sticker,
    index: usize,
    k: &Kit,
    reduced_motion: bool,
) -> El {
    let label = if sticker.name.is_empty() {
        "Figurinha".to_owned()
    } else {
        format!("Figurinha: {}", sticker.name)
    };
    if let Some(asset) = sticker_asset(sticker)
        && let Some(img) = s.avatars.get(&asset)
    {
        return Playback::sticker(s, reduced_motion).draw(
            s,
            format!("message/{message}/sticker/{index}"),
            el().key(format!("sticker-{index}"))
                .w(STICKER_SIZE)
                .h(STICKER_SIZE)
                .radius(k.radius.md)
                .role("img")
                .label(label),
            img,
            SurfaceFit::Fit,
        );
    }
    let name = if sticker.name.is_empty() {
        "Figurinha".to_owned()
    } else {
        sticker.name.clone()
    };
    col()
        .key(format!("sticker-{index}"))
        .w(STICKER_SIZE)
        .h(72.0)
        .center()
        .padding(8.0)
        .gap(2.0)
        .radius(k.radius.md)
        .fill(k.c.bg_deep)
        .border(1.0, k.c.border_muted)
        .role("img")
        .label(label)
        .child(text("Figurinha").font(k.ty.caption()).color(k.c.text_muted))
        .child(
            text(name)
                .font(k.ty.small_medium)
                .color(k.c.text_base)
                .truncate(),
        )
}

/// Sample messages with formatted timestamps, an embed card, and stickers for scenes and tests.
pub fn sample_scene(s: &mut State) {
    use fluxer_red_net::{Block, BlockKind, EmbedField, Run, RunKind};
    let mut m1 = crate::chat::sample_of("2", "Bia", "801", "");
    m1.blocks = vec![Block {
        kind: BlockKind::Text,
        level: 0,
        marker: String::new(),
        runs: vec![
            Run {
                text: "Lançamento marcado para ".into(),
                style: 0,
                kind: RunKind::Plain,
                target: String::new(),
            },
            Run {
                text: "F".into(),
                style: 0,
                kind: RunKind::Time,
                target: "1798212645".into(),
            },
            Run {
                text: " (".into(),
                style: 0,
                kind: RunKind::Plain,
                target: String::new(),
            },
            Run {
                text: "t".into(),
                style: 0,
                kind: RunKind::Time,
                target: "1798212645".into(),
            },
            Run {
                text: ").".into(),
                style: 0,
                kind: RunKind::Plain,
                target: String::new(),
            },
        ],
    }];
    m1.embeds = vec![Embed {
        title: "Notas da versão 0.4".into(),
        description: "Embeds com campos em linha, imagem, rodapé e datas formatadas no chat."
            .into(),
        url: "https://fluxer.com/releases".into(),
        color: 0xE06C75,
        author: "Equipe Fluxer".into(),
        author_url: String::new(),
        footer: "fluxer-red".into(),
        timestamp: "2026-12-25T15:30:00.000Z".into(),
        image: Some(EmbedMedia {
            url: "https://cdn.fluxer.local/release.png".into(),
            width: 180,
            height: 96,
        }),
        thumbnail: None,
        fields: vec![
            EmbedField {
                name: "Status".into(),
                value: "Pronto".into(),
                inline: true,
            },
            EmbedField {
                name: "Plataformas".into(),
                value: "Linux, macOS, Windows".into(),
                inline: true,
            },
        ],
    }];
    let mut m2 = crate::chat::sample_of("3", "Caio", "802", "");
    m2.blocks.clear();
    m2.stickers = vec![
        Sticker {
            id: "901".into(),
            name: "aceno".into(),
            format: 1,
        },
        Sticker {
            id: "902".into(),
            name: "festa".into(),
            format: 3,
        },
    ];
    s.avatars.put(
        Asset::Sticker {
            id: "901".into(),
            format: 1,
        },
        crate::avatars::sample_image([0x98, 0xC3, 0x79], [0x56, 0xB6, 0xC2]),
    );
    #[cfg(any(test, feature = "tooling"))]
    s.pictures.put(
        media_key("https://cdn.fluxer.local/release.png"),
        crate::avatars::sample_image([0xE0, 0x6C, 0x75], [0x61, 0xAF, 0xEF]),
    );
    let gif = "https://example.org/ola.gif";
    let mut m3 = crate::chat::sample_of("1", "Marina", "803", gif);
    m3.embeds = vec![Embed {
        url: gif.into(),
        thumbnail: Some(EmbedMedia {
            url: gif.into(),
            width: 120,
            height: 120,
        }),
        ..Default::default()
    }];
    #[cfg(any(test, feature = "tooling"))]
    {
        let image = rune::image::ImageCache::new(std::sync::Arc::new(|| {}))
            .load(include_bytes!("../assets/ola.gif").as_slice());
        if image.wait().is_ok() {
            s.pictures.put(media_key(gif), image);
        }
    }
    s.chat = Some(crate::app::sample_chat(vec![m1, m2, m3]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_disables_media_autoplay_but_allows_hover() {
        let mut state = State::new();
        for (reduced, expected) in [(false, Playback::Auto), (true, Playback::Hover)] {
            assert_eq!(Playback::gif(&state, false, reduced), expected);
            assert_eq!(Playback::gif(&state, true, reduced), expected);
            assert_eq!(Playback::sticker(&state, reduced), expected);
        }
        state.prefs.now.sticker_animation = StickerAnimation::Never;
        assert_eq!(Playback::sticker(&state, true), Playback::Still);
        assert_eq!(Playback::emoji(&state, false), Playback::Auto);
        assert_eq!(Playback::emoji(&state, true), Playback::Still);
        state.prefs.now.animate_emojis = false;
        assert_eq!(Playback::emoji(&state, false), Playback::Still);
    }

    #[test]
    fn hovered_media_keeps_the_same_control_after_rebuilding() {
        let image = rune::image::ImageCache::new(std::sync::Arc::new(|| {}))
            .load(include_bytes!("service/formats/motion.gif").as_slice());
        image.wait().unwrap();
        let mut state = State::new();
        state.pictures.put("preview".into(), image);
        let mut rt = rune::Runtime::new(
            state,
            |s, _| {
                col().child(Playback::Hover.draw(
                    s,
                    "preview".into(),
                    el().key("preview").w(40.).h(40.),
                    s.pictures.image("preview").unwrap(),
                    SurfaceFit::Fit,
                ))
            },
            (100., 100.),
            rune::Env::new(true, 1.),
        );
        rt.frame(1. / 60.);
        assert!(rt.state.hovered_media.is_none());
        rt.pointer_move(20., 20.);
        rt.frame(1. / 60.);
        let control = rt.state.hovered_media.as_ref().unwrap().control.clone();
        assert!(control.is_playing());
        rt.update(|_, _| {});
        rt.pointer_move(80., 80.);
        rt.frame(1. / 60.);
        assert!(rt.state.hovered_media.is_none());
        assert!(!control.is_playing());
        assert_eq!(control.current_frame(), 0);
    }

    #[test]
    fn media_and_website_previews_use_independent_settings() {
        let mut state = State::new();
        let media = Embed {
            thumbnail: Some(EmbedMedia::default()),
            ..Default::default()
        };
        let site = Embed {
            title: "Um site".into(),
            ..media.clone()
        };
        assert!(visible(&state, &media));
        assert!(visible(&state, &site));
        state.prefs.now.render_embeds = false;
        assert!(visible(&state, &media));
        assert!(!visible(&state, &site));
        state.prefs.now.inline_embed_media = false;
        state.prefs.now.render_embeds = true;
        assert!(!visible(&state, &media));
        assert!(visible(&state, &site));
    }

    #[test]
    fn standalone_gif_hides_only_a_bare_link_with_a_loaded_preview() {
        let mut state = State::new();
        let url = "https://example.org/ola.gif";
        let mut message = crate::chat::sample("1", url);
        message.embeds.push(Embed {
            thumbnail: Some(EmbedMedia {
                url: url.into(),
                width: 120,
                height: 120,
            }),
            ..Default::default()
        });
        assert!(!only_media_link(&state, &message));
        state.pictures.put(
            media_key(url),
            crate::avatars::sample_image([0; 3], [255; 3]),
        );
        assert!(!only_media_link(&state, &message));
        let image = rune::image::ImageCache::new(std::sync::Arc::new(|| {}))
            .load(include_bytes!("service/formats/motion.gif").as_slice());
        image.wait().unwrap();
        state.pictures.put(media_key(url), image);
        assert!(only_media_link(&state, &message));
        message.source.push_str(" oi");
        assert!(!only_media_link(&state, &message));
        message.source = url.into();
        message.embeds[0].timestamp = "2026-12-25T12:00:00Z".into();
        assert!(!only_media_link(&state, &message));
        message.embeds[0].timestamp.clear();
        message.embeds[0].title = "Título".into();
        assert!(!only_media_link(&state, &message));
    }

    #[test]
    fn formatted_timestamps_cover_every_style_in_portuguese() {
        let zone = TimeZone::UTC;
        // 2026-12-25T15:30:45Z (Friday)
        let ts = "1798212645";
        let now = Timestamp::from_second(1798212645 + 300).unwrap();
        assert_eq!(format_timestamp(ts, "t", now, &zone), "15:30");
        assert_eq!(format_timestamp(ts, "T", now, &zone), "15:30:45");
        assert_eq!(format_timestamp(ts, "d", now, &zone), "25/12/2026");
        assert_eq!(
            format_timestamp(ts, "D", now, &zone),
            "25 de dezembro de 2026"
        );
        assert_eq!(
            format_timestamp(ts, "f", now, &zone),
            "25 de dezembro de 2026 às 15:30"
        );
        assert_eq!(
            format_timestamp(ts, "F", now, &zone),
            "sexta-feira, 25 de dezembro de 2026 às 15:30"
        );
        assert_eq!(format_timestamp(ts, "R", now, &zone), "há 5 minutos");

        let future_now = Timestamp::from_second(1798212645 - 7200).unwrap();
        assert_eq!(format_timestamp(ts, "R", future_now, &zone), "em 2 horas");
    }

    #[test]
    fn sticker_asset_skips_lottie_and_empty_ids() {
        let png = Sticker {
            id: "90".into(),
            name: "aceno".into(),
            format: 1,
        };
        assert_eq!(
            sticker_asset(&png),
            Some(Asset::Sticker {
                id: "90".into(),
                format: 1,
            })
        );
        let lottie = Sticker {
            id: "91".into(),
            name: "animado".into(),
            format: 3,
        };
        assert_eq!(sticker_asset(&lottie), None);
    }
}
