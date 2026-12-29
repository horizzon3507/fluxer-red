//! Composer popout. Its search and selection never replace the channel draft.
use std::sync::Arc;

use fluxer_red_net::{Asset, Gif, GifAction, GifPage, Sticker};
use rune::{
    Color, El, Mods, ScrollSpec, TextEdit, Tx, col, el, icon, image::SurfaceFit, row, text,
};
use rune_kit::{Kit, Placement, Popover, TextArea};

use super::{Draft, FIELD, Outgoing, Session, State, Timestamp};
use crate::{embeds::Playback, glyphs};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Gifs,
    Favorites,
    Stickers,
    Emoji,
}

#[derive(Default)]
pub struct Picker {
    tab: Option<Tab>,
    query: TextEdit,
    request: Arc<()>,
    page: Option<GifPage>,
    results: Option<Result<Vec<Gif>, ()>>,
    selected: Option<Sticker>,
    pending: std::collections::HashSet<Asset>,
}

impl Picker {
    pub fn close(&mut self) {
        *self = Self::default();
    }
    #[cfg(test)]
    pub(super) fn request(&self) -> Arc<()> {
        self.request.clone()
    }

    fn gifs(&self) -> &[Gif] {
        self.results
            .as_ref()
            .and_then(|r| r.as_deref().ok())
            .unwrap_or_default()
    }
}

fn sticker_asset(sticker: &Sticker) -> Asset {
    Asset::Sticker {
        id: sticker.id.clone(),
        format: sticker.format,
    }
}

fn groups(s: &State) -> impl Iterator<Item = &fluxer_red_net::Community> {
    s.directory()
        .and_then(|d| s.home.community(d))
        .into_iter()
        .filter(|g| {
            g.available
                && !g.stickers.is_empty()
                && s.chat
                    .as_ref()
                    .is_some_and(|chat| g.channels.iter().any(|c| c.id == chat.channel))
        })
}

fn stickers(s: &State) -> impl Iterator<Item = &Sticker> {
    let p = &s.desk.expressions;
    let q = p.query.text.trim().to_lowercase();
    groups(s)
        .flat_map(|g| &g.stickers)
        .filter(move |v| v.name.to_lowercase().contains(&q))
}

fn preview(tile: El, asset: Asset) -> El {
    tile.on_visible(move |s: &mut State, visible, _| {
        if visible && s.avatars.version(Some(&asset)).0 == 0 {
            s.desk.expressions.pending.insert(asset.clone());
            s.show_avatars();
        } else {
            s.desk.expressions.pending.remove(&asset);
        }
    })
}

impl Picker {
    pub fn pending(&self) -> impl Iterator<Item = Asset> + '_ {
        self.pending.iter().cloned()
    }
    pub fn loaded(&mut self, asset: &Asset) {
        self.pending.remove(asset);
    }
}

impl State {
    fn switch_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.desk.expressions.close();
        self.close_picker();
        self.desk.expressions.tab = Some(tab);
        self.expression_search();
        tx.focus_when_shown(
            if tab == Tab::Emoji {
                "reaction-search"
            } else {
                "expression-search"
            },
            false,
        );
    }

    fn expression_search(&mut self) {
        let p = &mut self.desk.expressions;
        let query = p.query.text.trim();
        match p.tab {
            Some(Tab::Gifs) => {
                let page = if query.is_empty() {
                    GifPage::Featured
                } else {
                    GifPage::Search(query.chars().take(256).collect())
                };
                self.fetch_gifs(page);
            }
            Some(Tab::Favorites) => self.fetch_gifs(GifPage::Favorites),
            Some(Tab::Stickers) => {
                let first = stickers(self).next().cloned();
                self.desk.expressions.selected = first;
                self.show_avatars();
            }
            _ => {}
        }
    }

    fn fetch_gifs(&mut self, page: GifPage) {
        let p = &mut self.desk.expressions;
        p.request = Arc::new(());
        p.page = Some(page.clone());
        p.results = None;
        p.pending.clear();
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.gifs(Arc::downgrade(&p.request), account.token.clone(), page);
        }
    }

    pub fn receive_gifs(&mut self, request: Arc<()>, result: Option<Vec<Gif>>) {
        let p = &mut self.desk.expressions;
        if Arc::ptr_eq(&request, &p.request) {
            p.results = Some(result.ok_or(()));
            self.show_avatars();
        }
    }

    fn choose_gif(&mut self, action: &GifAction, tx: &mut Tx) {
        match action {
            GifAction::Share(url) => self.send_expression(url.clone(), None, tx),
            GifAction::Browse(GifPage::Favorites) => self.switch_tab(Tab::Favorites, tx),
            GifAction::Browse(page) => {
                if let GifPage::Search(q) = page {
                    self.desk.expressions.query = TextEdit::new(q.clone());
                }
                self.fetch_gifs(page.clone());
                tx.focus("expression-search", false);
            }
        }
    }

    fn send_expression(&mut self, text: String, sticker: Option<Sticker>, tx: &mut Tx) {
        if !self.can_write()
            || sticker
                .as_ref()
                .is_some_and(|v| !stickers(self).any(|current| current.id == v.id))
        {
            return;
        }
        let Some(channel) = self.chat.as_ref().map(|c| c.channel.clone()) else {
            return;
        };
        let Some(c) = self.compose().filter(|c| c.edit.is_none()) else {
            return;
        };
        let answer = c.answer.take();
        c.queue.push_back(Outgoing {
            draft: Draft {
                nonce: Timestamp::now().as_nanosecond().to_string(),
                text,
                sticker,
                files: vec![],
                reply: answer.as_ref().map(|a| a.id.clone()),
                reply_mention: answer.as_ref().and_then(|a| a.mention).unwrap_or(false),
            },
            answer,
        });
        self.desk.expressions.close();
        self.send_next(&channel);
        tx.scroll_to_bottom(format!("chat-{channel}"));
        tx.focus_when_shown(FIELD, false);
    }
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Gifs, "GIFs"),
    (Tab::Favorites, "Favoritos"),
    (Tab::Stickers, "Figurinhas"),
    (Tab::Emoji, "Emojis"),
];

fn button(label: &str, k: &Kit) -> El {
    row()
        .center()
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .radius(6.)
        .hover_fill(k.c.layer_03)
}

pub fn buttons(s: &State, k: &Kit, editing: bool) -> El {
    let mut bar = row().gap(4.);
    for ((tab, label), (glyph, key)) in TABS.into_iter().zip([
        (&glyphs::GIF, "insert-gif"),
        (&glyphs::STAR, "insert-favorite"),
        (&glyphs::STICKER, "insert-sticker"),
        (&glyphs::SMILEY_FILL, "insert-emoji"),
    ]) {
        if editing && tab != Tab::Emoji {
            continue;
        }
        let active = s.desk.expressions.tab == Some(tab);
        let mut b = button(label, k)
            .key(key)
            .w(32.)
            .h(32.)
            .child(icon(glyph, 22.).color(if active { k.c.text_base } else { k.c.icon_base }));
        if active {
            b = b.fill(k.c.text_base.alpha(0.07));
        }
        bar = bar.child(b.on_press(move |s: &mut State, tx: &mut Tx| {
            if s.desk.expressions.tab == Some(tab) {
                s.desk.expressions.close();
            } else {
                s.switch_tab(tab, tx);
            }
        }));
    }
    bar
}

pub fn overlay(s: &State, k: &Kit, cx: &rune::Cx<State>, layer: &mut Vec<El>) {
    let (w, h) = (cx.window_width(), cx.window_height());
    let p = &s.desk.expressions;
    let editing = s.compose_ref().is_some_and(|c| c.edit.is_some());
    let Some(tab) = p.tab.filter(|t| {
        if editing {
            *t == Tab::Emoji
        } else {
            s.can_write()
        }
    }) else {
        return;
    };
    let width = (w - 20.).min(590.);
    let height = (h - 108.).clamp(200., 688.);
    let mut nav = row().gap(if width < 360. { 2. } else { 8. });
    for (t, label) in TABS {
        if editing && t != Tab::Emoji {
            continue;
        }
        let active = tab == t;
        let mut b = button(label, k)
            .key(format!("tab-{label}"))
            .px(if width < 360. { 4. } else { 8. })
            .h(28.);
        if active {
            b = b.fill(k.c.layer_04);
        }
        nav = nav.child(
            b.child(
                text(label)
                    .font(if width < 360. {
                        k.ty.small_medium
                    } else {
                        k.ty.ui_medium
                    })
                    .color(if active {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    }),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| s.switch_tab(t, tx)),
        );
    }
    let panel = if tab == Tab::Emoji {
        let (_, body) = super::emoji_panel(
            s,
            k,
            width + 2.,
            height - 40.,
            Playback::emoji(s, cx.is_reduced_motion()),
            |s, tx, emoji| {
                let code = if emoji.id.is_empty() {
                    emoji.name
                } else {
                    let animated = s
                        .directory()
                        .into_iter()
                        .flat_map(|d| &d.communities)
                        .flat_map(|g| &g.emojis)
                        .any(|e| e.id == emoji.id && e.animated);
                    let prefix = if animated { "a" } else { "" };
                    format!("<{prefix}:{}:{}>", emoji.name, emoji.id)
                };
                if let Some(c) = s.compose() {
                    c.text.insert_user(&code);
                }
                s.desk.expressions.close();
                tx.focus_when_shown(FIELD, false);
            },
            |s| s.desk.expressions.close(),
        );
        col()
            .w(width)
            .h(height)
            .child(row().px(12.).h(40.).items_center().child(nav))
            .child(body)
    } else {
        let placeholder = match tab {
            Tab::Stickers => p
                .selected
                .as_ref()
                .map_or("Pesquisar figurinhas", |v| v.name.as_str()),
            Tab::Favorites => "Pesquisar favoritos",
            _ => "Pesquisar Klipy",
        };
        let mut field_theme = k.clone();
        if tab == Tab::Stickers && p.selected.is_some() {
            field_theme.c.text_faint = k.c.text_base;
        }
        let field = TextArea::new(&p.query)
            .plain()
            .width(None)
            .label("Pesquisar")
            .placeholder(placeholder.to_owned())
            .auto_grow(1, 1)
            .on_edit(|s: &mut State| &mut s.desk.expressions.query)
            .on_change(|s: &mut State, _| {
                if s.desk.expressions.tab != Some(Tab::Favorites) {
                    s.expression_search();
                }
            })
            .on_submit(|s: &mut State, tx: &mut Tx| {
                if let Some(v) = s.desk.expressions.selected.clone() {
                    s.send_expression(String::new(), Some(v), tx);
                } else if let Some(g) = visible_gifs(&s.desk.expressions)
                    .first()
                    .map(|g| g.action.clone())
                {
                    s.choose_gif(&g, tx);
                } else {
                    s.expression_search();
                }
            })
            .build(&field_theme)
            .key("expression-search")
            .grow(1.)
            .min_w(0.);
        let back = matches!(p.page, Some(GifPage::Search(_) | GifPage::Trending));
        let leading = if back {
            button("Voltar às categorias", k)
                .key("gif-back")
                .w(24.)
                .h(24.)
                .child(icon(&glyphs::ARROW_LEFT_REGULAR, 18.).color(k.c.text_muted))
                .on_press(|s: &mut State, tx: &mut Tx| s.switch_tab(Tab::Gifs, tx))
        } else {
            icon(&glyphs::MAGNIFYING_GLASS, 18.).color(k.c.text_faint)
        };
        let search = row()
            .w_full()
            .h(44.)
            .px(12.)
            .items_center()
            .gap(0.)
            .radius(6.)
            .fill(Color::srgb(if k.dark { 0x242129 } else { 0xd5d5d6 }))
            .border(1., k.c.border_base)
            .child(leading)
            .child(field);
        let header = col()
            .padding(12.)
            .gap(12.)
            .w_full()
            .child(nav)
            .child(search);
        let content = if tab == Tab::Stickers {
            sticker_grid(
                s,
                k,
                width,
                height - 108.,
                Playback::sticker(s, cx.is_reduced_motion()),
            )
        } else {
            gif_grid(
                s,
                k,
                width,
                height - 108.,
                Playback::gif(s, true, cx.is_reduced_motion()),
            )
        };
        col().w(width).h(height).child(header).child(content)
    };
    let mut theme = k.clone();
    theme.metrics.popover = Some(rune_kit::PopoverMetrics {
        border_color: Some(k.c.text_base.alpha(0.07)),
        ..rune_kit::PopoverMetrics::kit(k)
    });
    Popover::new("expressions")
        .shadows(vec![rune::Shadow {
            y: 6.,
            blur: 24.,
            color: Color::BLACK.alpha(if k.dark { 0.35 } else { 0.16 }),
            ..Default::default()
        }])
        .anchor_key("composer")
        .placement(Placement::TopEnd)
        .gutter(-3.)
        .padding(0.)
        .width(width + 2.)
        .max_width(width + 2.)
        .surface_fill(Color::srgb(if k.dark { 0x2a2730 } else { 0xfbfbfc }))
        .label("Expressões")
        .non_blocking_dismiss(true)
        .exclude_dismiss_keys([
            "insert-gif",
            "insert-favorite",
            "insert-sticker",
            "insert-emoji",
        ])
        .close_on_escape(true)
        .open(true)
        .focus_return_key(FIELD)
        .on_close(|s: &mut State| s.desk.expressions.close())
        .child(panel)
        .build_overlay(&theme, layer);
}

fn insert_link(field: &mut TextEdit, url: &str) {
    let start = field.anchor.min(field.focus);
    let end = field.anchor.max(field.focus);
    let mut link = String::new();
    if field.text[..start].ends_with(|c: char| !c.is_whitespace()) {
        link.push(' ');
    }
    link.push_str(url);
    if field.text[end..].starts_with(|c: char| !c.is_whitespace()) {
        link.push(' ');
    }
    field.insert_user(&link);
}

#[test]
fn link_replaces_selection_without_joining_adjacent_words() {
    let mut field = TextEdit::new("Olá!todos");
    field.anchor = "Olá!".len();
    field.focus = "Olá".len();
    insert_link(&mut field, "https://example.org/gif");
    assert_eq!(field.text, "Olá https://example.org/gif todos");
}

fn visible_gifs(p: &Picker) -> Vec<&Gif> {
    let query = p.query.text.to_lowercase();
    p.gifs()
        .iter()
        .filter(|g| p.tab != Some(Tab::Favorites) || g.title.to_lowercase().contains(&query))
        .collect()
}

fn gif_grid(s: &State, k: &Kit, width: f32, height: f32, playback: Playback) -> El {
    let p = &s.desk.expressions;
    let mut grid = col()
        .key(format!("gif-grid-{:?}", p.page))
        .w(width)
        .h(height)
        .padding(12.)
        .gap(8.)
        .fill(if k.dark {
            k.c.bg_deep
        } else {
            Color::srgb(0xfbfbfc)
        })
        .scroll(ScrollSpec::default());
    let items = visible_gifs(p);
    if items.is_empty() {
        let msg = match p.results {
            None => "Carregando…",
            Some(Err(_)) => "Não foi possível carregar. Tentar novamente",
            _ => "Nenhum resultado",
        };
        return grid.child(
            button(msg, k)
                .child(text(msg).font(k.ty.ui).color(k.c.text_muted))
                .on_press(|s: &mut State| {
                    if let Some(page) = s.desk.expressions.page.clone() {
                        s.fetch_gifs(page)
                    }
                }),
        );
    }
    let size = (width - 32.) / 2.;
    for (i, pair) in items.chunks(2).enumerate() {
        let mut line = row().gap(8.).shrink_by(0.);
        for (j, gif) in pair.iter().enumerate() {
            let action = gif.action.clone();
            let mut tile = button(&gif.title, k)
                .w(size)
                .h(size * 0.48)
                .key(format!("gif-{}", i * 2 + j))
                .fill(k.c.layer_01)
                .border(1., k.c.text_base.alpha(0.15));
            let asset = Asset::Gif(gif.preview.clone());
            let img = s.avatars.get(&asset);
            if !gif.preview.is_empty() {
                tile = preview(tile, asset);
            }
            if let Some(img) = img {
                tile = playback.draw(
                    s,
                    format!("gif-picker/{}", i * 2 + j),
                    tile,
                    img,
                    SurfaceFit::Fill,
                );
            }
            let mut caption = row().w_full().h_full().center().gap(4.).radius(6.);
            let mut color = k.c.text_base;
            match &action {
                GifAction::Browse(GifPage::Favorites) => {
                    color = Color::srgb(0xffffff);
                    caption = caption
                        .fill(Color::srgb(0x4641d9))
                        .child(icon(&glyphs::STAR, 20.).color(color));
                }
                GifAction::Browse(page) => {
                    caption =
                        caption.fill(
                            Color::srgb(if k.dark { 0x000000 } else { 0xffffff })
                                .alpha(if k.dark { 0.68 } else { 0.56 }),
                        );
                    if *page == GifPage::Trending {
                        caption = caption.child(icon(&glyphs::TREND_UP, 20.).color(color));
                    }
                }
                GifAction::Share(url) => {
                    let url = url.clone();
                    tile = tile.on_press_with(Mods::SHIFT, move |s: &mut State| {
                        if let Some(c) = s.compose() {
                            insert_link(&mut c.text, &url);
                        }
                    });
                }
            }
            if matches!(action, GifAction::Browse(_)) || img.is_none() {
                tile = tile.child(
                    caption.child(
                        text(gif.title.clone())
                            .font(k.ty.body_medium)
                            .color(color)
                            .truncate(),
                    ),
                );
            }
            line = line
                .child(tile.on_press(move |s: &mut State, tx: &mut Tx| s.choose_gif(&action, tx)));
        }
        grid = grid.child(line);
    }
    grid
}

fn sticker_image(
    s: &State,
    v: &Sticker,
    size: f32,
    surface: &str,
    k: &Kit,
    playback: Playback,
) -> El {
    match s.avatars.get(&sticker_asset(v)) {
        Some(img) => playback.draw(
            s,
            format!("{surface}/{}", v.id),
            el().w(size).h(size),
            img,
            SurfaceFit::Fit,
        ),
        None => text(v.name.clone())
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate(),
    }
}

fn sticker_grid(s: &State, k: &Kit, width: f32, height: f32, playback: Playback) -> El {
    let p = &s.desk.expressions;
    let surface = Color::srgb(if k.dark { 0x0c0b0e } else { 0xfbfbfc });
    let mut rail = col()
        .fill(surface)
        .w(46.)
        .h(height)
        .items_center()
        .py(8.)
        .gap(8.)
        .scroll(ScrollSpec::default());
    let mut grid = col()
        .w(width - 46.)
        .h(height - 48.)
        .padding(8.)
        .gap(8.)
        .fill(Color::srgb(if k.dark { 0x2a2730 } else { 0xdee0e4 }))
        .scroll(ScrollSpec::default());
    let columns = if width < 460. { 3 } else { 4 };
    let size = ((width - 78.) / columns as f32 - 8.).min(120.);
    let query = p.query.text.to_lowercase();
    let mut any = false;
    for g in groups(s) {
        let face = |size: f32| {
            let asset = crate::avatars::community_asset(g);
            if asset.as_ref().is_some_and(|a| s.avatars.get(a).is_some()) {
                return crate::avatars::face(s, asset, &g.name, size, k);
            }
            col()
                .w(size)
                .h(size)
                .radius(size / 2.)
                .center()
                .fill(Color::srgb(if k.dark { 0x2a2730 } else { 0xdee0e4 }))
                .child(
                    text(crate::home::initials(&g.name))
                        .font(rune::TextStyle {
                            size: size * 0.39,
                            ..k.ty.ui_medium
                        })
                        .color(k.c.text_muted),
                )
        };
        rail = rail.child(
            col()
                .w(32.)
                .h(32.)
                .center()
                .label(g.name.clone())
                .child(face(24.)),
        );
        let matches: Vec<_> = g
            .stickers
            .iter()
            .filter(|v| v.name.to_lowercase().contains(query.trim()))
            .collect();
        if matches.is_empty() {
            continue;
        }
        any = true;
        grid = grid.child(
            row()
                .h(36.)
                .items_center()
                .px(12.)
                .gap(8.)
                .child(face(16.))
                .child(
                    text(g.name.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_muted)
                        .truncate(),
                )
                .child(icon(&glyphs::CARET_DOWN, 14.).color(k.c.icon_base)),
        );
        for chunk in matches.chunks(columns) {
            let mut line = row().gap(8.).shrink_by(0.);
            for &v in chunk {
                let mut b = button(&v.name, k)
                    .w(size)
                    .h(size)
                    .key(format!("sticker-{}", v.id))
                    .child(sticker_image(s, v, size, "sticker-picker", k, playback));
                b = preview(b, sticker_asset(v));
                if p.selected.as_ref() == Some(v) {
                    b = b.fill(k.c.layer_04);
                }
                let hovered = v.clone();
                let sent = v.clone();
                line = line.child(
                    b.on_hover(move |s: &mut State| {
                        s.desk.expressions.selected = Some(hovered.clone())
                    })
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.send_expression(String::new(), Some(sent.clone()), tx)
                    }),
                );
            }
            grid = grid.child(line);
        }
    }
    if !any {
        grid = grid.child(
            text("Nenhuma figurinha encontrada")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    let mut inspector = row().fill(surface).h(48.).px(16.).gap(8.).items_center();
    if let Some(v) = &p.selected {
        inspector = inspector
            .child(sticker_image(s, v, 32., "sticker-inspector", k, playback))
            .child(
                text(v.name.clone())
                    .font(k.ty.body)
                    .color(k.c.text_base)
                    .truncate(),
            );
    }
    row().child(rail).child(col().child(grid).child(inspector))
}

pub fn sample(s: &mut State, stickers: bool) {
    use crate::session::Link;
    let Session::SignedIn {
        link: Link::Live(d),
        ..
    } = &mut s.session
    else {
        return;
    };
    let g = &mut d.communities[0];
    g.name = "Estúdio Aurora".into();
    g.icon.clear();
    macro_rules! fixture {
        ($code:literal,$name:literal) => {
            (
                $code,
                $name,
                include_bytes!(concat!(
                    "../../../fluxer-red-mock/assets/expressions/",
                    $code,
                    ".png"
                ))
                .as_slice(),
            )
        };
    }
    let cache = rune::image::ImageCache::new(Arc::new(|| {}));
    for (id, name, bytes) in [
        fixture!("1f44b", "Olá"),
        fixture!("1f914", "Pensando"),
        fixture!("1f525", "Fogo"),
        fixture!("2b50", "Estrela"),
        fixture!("1f680", "Foguete"),
        fixture!("1f60e", "Legal"),
        fixture!("1f62d", "Tristeza"),
        fixture!("1f634", "Sono"),
        fixture!("1f60d", "Amor"),
        fixture!("1f389", "Festa"),
        fixture!("1f44d", "Aplausos"),
        fixture!("1f602", "Risadas"),
    ] {
        let sticker = Sticker {
            id: id.into(),
            name: name.into(),
            format: 1,
        };
        let img = cache.load(bytes);
        img.wait().unwrap();
        s.avatars.put(sticker_asset(&sticker), img.clone());
        s.avatars.put(Asset::Gif(id.into()), img);
        g.stickers.push(sticker);
    }
    let p = &mut s.desk.expressions;
    if stickers {
        p.tab = Some(Tab::Stickers);
        p.selected = g.stickers.first().cloned();
    } else {
        p.tab = Some(Tab::Gifs);
        let mut tiles = vec![
            Gif {
                title: "Favoritos".into(),
                preview: String::new(),
                action: GifAction::Browse(GifPage::Favorites),
            },
            Gif {
                title: "GIFs em alta".into(),
                preview: "1f602".into(),
                action: GifAction::Browse(GifPage::Trending),
            },
        ];
        tiles.extend(g.stickers.iter().rev().map(|v| Gif {
            title: v.name.clone(),
            preview: v.id.clone(),
            action: GifAction::Browse(GifPage::Search(v.name.clone())),
        }));
        p.results = Some(Ok(tiles));
    }
}
