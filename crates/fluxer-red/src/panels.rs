//! Shared shell and message previews for the channel popouts and search sidebar.
use crate::{app::State, avatars, chat, home, message};
use fluxer_red_net::Message;
use rune::{El, Icon, ScrollSpec, col, icon, row, text};
use rune_kit::Kit;

// Phosphor Icons (MIT, see assets/LICENSE-Phosphor.txt).
pub static FLAG: Icon = Icon {
    name: "panel-FlagCheckered",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M227.32,48.75A8,8,0,0,0,218.76,50c-28,24.22-51.72,12.48-79.21-1.13C111.07,34.76,78.78,18.79,42.76,50h0A8,8,0,0,0,40,56V224a8,8,0,0,0,16,0V179.77c26.79-21.16,49.87-9.75,76.45,3.41,16.4,8.11,34.06,16.85,53,16.85,13.93,0,28.54-4.75,43.82-18a8,8,0,0,0,2.76-6V56A8,8,0,0,0,227.32,48.75ZM56,160.44V109.88c16.85-11.28,32.64-11.59,48-7.34v51.74C88.87,150.47,72.87,150.71,56,160.44ZM104,50.87c9.25,2.83,18.61,7.45,28.45,12.32,11.26,5.57,23.11,11.43,35.55,14.56v51.74c15.35,4.25,31.14,3.94,48-7.35v50.11c-16.87,13.32-32.27,13.72-48,8.91V129.49c-21.62-6-42.38-21-64-26.95Z"></path></g>"#,
};
pub static BOOKMARK: Icon = Icon {
    name: "panel-BookmarkSimple",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M184,32H72A16,16,0,0,0,56,48V224a8,8,0,0,0,12.24,6.78L128,193.43l59.77,37.35A8,8,0,0,0,200,224V48A16,16,0,0,0,184,32Z"></path></g>"#,
};
pub static HASH: Icon = Icon {
    name: "panel-Hash",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M224,88H175.4l8.47-46.57a8,8,0,0,0-15.74-2.86l-9,49.43H111.4l8.47-46.57a8,8,0,0,0-15.74-2.86L95.14,88H48a8,8,0,0,0,0,16H92.23L83.5,152H32a8,8,0,0,0,0,16H80.6l-8.47,46.57a8,8,0,0,0,6.44,9.3A7.79,7.79,0,0,0,80,224a8,8,0,0,0,7.86-6.57l9-49.43H144.6l-8.47,46.57a8,8,0,0,0,6.44,9.3A7.79,7.79,0,0,0,144,224a8,8,0,0,0,7.86-6.57l9-49.43H208a8,8,0,0,0,0-16H163.77l8.73-48H224a8,8,0,0,0,0-16Zm-76.5,64H99.77l8.73-48h47.73Z"></path></g>"#,
};
pub static NEWEST: Icon = Icon {
    name: "panel-ClockClockwise",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M136,80v43.47l36.12,21.67a8,8,0,0,1-8.24,13.72l-40-24A8,8,0,0,1,120,128V80a8,8,0,0,1,16,0Zm88-24a8,8,0,0,0-8,8V82c-6.35-7.36-12.83-14.45-20.12-21.83a96,96,0,1,0-2,137.7,8,8,0,0,0-11-11.64A80,80,0,1,1,184.54,71.4C192.68,79.64,199.81,87.58,207,96H184a8,8,0,0,0,0,16h40a8,8,0,0,0,8-8V64A8,8,0,0,0,224,56Z"></path></g>"#,
};
pub static OLDEST: Icon = Icon {
    name: "panel-ClockCounterClockwise",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M136,80v43.47l36.12,21.67a8,8,0,0,1-8.24,13.72l-40-24A8,8,0,0,1,120,128V80a8,8,0,0,1,16,0Zm-8-48A95.44,95.44,0,0,0,60.08,60.15C52.81,67.51,46.35,74.59,40,82V64a8,8,0,0,0-16,0v40a8,8,0,0,0,8,8H72a8,8,0,0,0,0-16H49c7.15-8.42,14.27-16.35,22.39-24.57a80,80,0,1,1,1.66,114.75,8,8,0,1,0-11,11.64A96,96,0,1,0,128,32Z"></path></g>"#,
};
pub static RELEVANT: Icon = Icon {
    name: "panel-Sparkle",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M197.58,129.06,146,110l-19-51.62a15.92,15.92,0,0,0-29.88,0L78,110l-51.62,19a15.92,15.92,0,0,0,0,29.88L78,178l19,51.62a15.92,15.92,0,0,0,29.88,0L146,178l51.62-19a15.92,15.92,0,0,0,0-29.88ZM137,164.22a8,8,0,0,0-4.74,4.74L112,223.85,91.78,169A8,8,0,0,0,87,164.22L32.15,144,87,123.78A8,8,0,0,0,91.78,119L112,64.15,132.22,119a8,8,0,0,0,4.74,4.74L191.85,144ZM144,40a8,8,0,0,1,8-8h16V16a8,8,0,0,1,16,0V32h16a8,8,0,0,1,0,16H184V64a8,8,0,0,1-16,0V48H152A8,8,0,0,1,144,40ZM248,88a8,8,0,0,1-8,8h-8v8a8,8,0,0,1-16,0V96h-8a8,8,0,0,1,0-16h8V72a8,8,0,0,1,16,0v8h8A8,8,0,0,1,248,88Z"></path></g>"#,
};
pub static CLIP: Icon = Icon {
    name: "panel-Paperclip",
    view: 256.,
    body: r#"<g fill="currentColor"><path d="M209.66,122.34a8,8,0,0,1,0,11.32l-82.05,82a56,56,0,0,1-79.2-79.21L147.67,35.73a40,40,0,1,1,56.61,56.55L105,193A24,24,0,1,1,71,159L154.3,74.38A8,8,0,1,1,165.7,85.6L82.39,170.31a8,8,0,1,0,11.27,11.36L192.93,81A24,24,0,1,0,159,47L59.76,147.68a40,40,0,1,0,56.53,56.62l82.06-82A8,8,0,0,1,209.66,122.34Z"></path></g>"#,
};

pub enum Panel {
    Search,
    Pins,
    Favorites,
}

impl Panel {
    fn close(&self, s: &mut State) {
        match self {
            Self::Search => s.search.close(),
            Self::Pins => s.close_pins(),
            Self::Favorites => s.favorites.close(),
        };
    }

    pub fn show(
        &'static self,
        k: &Kit,
        layer: &mut Vec<El>,
        title: &str,
        toolbar: Option<El>,
        body: El,
    ) {
        let panel = self
            .surface(k, title, toolbar, body)
            .modal(true, move |s: &mut State| self.close(s));
        let panel = k
            .shadow_layers(&k.elevation.floating)
            .fold(panel, |el, shadow| el.box_shadow(shadow));
        if matches!(self, Self::Pins) {
            layer.push(panel.anchored_fit(
                "pins-button",
                rune::Side::Bottom,
                rune::Align::End,
                16.,
            ));
            return;
        }
        layer.push(
            row()
                .pin(Some(8.), Some(52.), Some(8.), Some(8.))
                .justify_end()
                .child(panel),
        );
    }

    pub fn surface(&self, k: &Kit, title: &str, toolbar: Option<El>, body: El) -> El {
        let sidebar = matches!(self, Self::Search);
        let mut header = row()
            .w_full()
            .px(if sidebar { 16. } else { 12. })
            .gap(4.)
            .items_center()
            .min_h(if matches!(self, Self::Pins) { 68. } else { 56. });
        if matches!(self, Self::Pins) {
            header = header
                .px(16.)
                .child(icon(&crate::glyphs::PUSH_PIN, 24.).color(k.c.text_muted));
        }
        if !matches!(self, Self::Favorites) {
            header = header.child(
                text(title.to_owned())
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .truncate(),
            );
        }
        let toolbar_visible = toolbar.is_some();
        if let Some(toolbar) = toolbar {
            header = header.child(toolbar.grow(1.).min_w(0.));
        } else {
            header = header.child(row().grow(1.));
        }

        let mut content = col().h_full().grow(1.).min_w(0.);
        if !matches!(self, Self::Favorites) || toolbar_visible {
            content = content.child(header);
        }
        if sidebar {
            content = content.child(row().w_full().h(1.).fill(k.c.border_base));
        }
        let mut panel = match self {
            Self::Search => row().key("search").fill(k.c.page),
            Self::Pins => row()
                .key("pins")
                .max_w(480.)
                .max_h(640.)
                .h_full()
                .radius(8.)
                .fill(if k.dark {
                    k.c.layer_02
                } else {
                    rune::Color::WHITE
                }),
            Self::Favorites => row()
                .key("favorites")
                .max_w(600.)
                .max_h(900.)
                .h_full()
                .radius(8.)
                .fill(if k.dark {
                    k.c.layer_02
                } else {
                    rune::Color::WHITE
                }),
        }
        .w_full()
        .border(1., k.c.border_base)
        .label(title.to_owned());
        if matches!(self, Self::Favorites) {
            panel = panel
                .child(
                    col().w(45.).py(8.).items_center().child(
                        row()
                            .w(30.)
                            .h(30.)
                            .items_center()
                            .justify_center()
                            .radius(6.)
                            .fill(k.c.layer_03)
                            .child(icon(&BOOKMARK, 16.).color(k.c.text_base)),
                    ),
                )
                .child(col().w(1.).h_full().fill(k.c.border_base));
        }
        panel.child(content.child(body))
    }

    pub fn list(&self) -> El {
        col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default())
            .gap(8.)
            .px(if matches!(self, Self::Search) {
                8.
            } else {
                12.
            })
            .py(8.)
    }

    pub fn card(&self, s: &State, k: &Kit, m: &Message, actions: El) -> El {
        let name = message::display_name(&m.author);
        let time = m
            .time
            .parse::<jiff::Timestamp>()
            .map(|ts| {
                let t = ts.to_zoned_datetime(s.zone.clone());
                message::timestamp(
                    &t,
                    jiff::Timestamp::now()
                        .to_zoned_datetime(s.zone.clone())
                        .date(),
                )
            })
            .unwrap_or_default();
        let search = matches!(self, Self::Search);
        let mut card = row()
            .w_full()
            .px(16.)
            .py(9.)
            .gap(12.)
            .hover_group()
            .radius(if search { 6. } else { 8. })
            .border(1., k.c.border_base);
        if search {
            card = card.fill(if k.dark {
                k.c.layer_01
            } else {
                rune::Color::WHITE
            });
        }
        card.child(avatars::face(
            s,
            avatars::person_asset(&m.author),
            name,
            40.,
            k,
        ))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.)
                        .child(
                            text(name.to_owned())
                                .font(k.ty.body_medium)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(text(time).font(k.ty.small).color(k.c.text_faint).truncate()),
                )
                .child(
                    message::card_preview(s, m, if search { s.search.term() } else { "" }, k)
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .w_full()
                        .max_lines(4)
                        .wrap(),
                ),
        )
        .child(
            actions
                .pin(None, Some(8.), Some(12.), None)
                .fill(k.c.bg_base)
                .radius(4.)
                .group_opacity(0., 1.),
        )
    }
}

pub fn notice(k: &Kit, symbol: &'static Icon, size: f32, title: &str, detail: &str) -> El {
    let mut font = k.ty.body_medium;
    font.size *= 1.25;
    col()
        .w_full()
        .grow(1.)
        .min_h(160.)
        .items_center()
        .justify_center()
        .gap(8.)
        .child(icon(symbol, size).color(k.c.text_muted))
        .child(
            text(title.to_owned())
                .font(font)
                .color(k.c.text_base)
                .wrap(),
        )
        .child(
            text(detail.to_owned())
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
}

pub fn channel(s: &State, k: &Kit, id: &str) -> Option<El> {
    let (guild, c) = chat::find_channel(s.directory()?, id)?;
    let label = home::channel_name(c, guild.is_some())
        .trim_start()
        .to_owned();
    if let Some(name) = label.strip_prefix("# ") {
        return Some(
            row()
                .items_center()
                .gap(6.)
                .child(icon(&HASH, 20.).color(k.c.text_muted))
                .child(
                    text(name.to_owned())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                ),
        );
    }
    Some(
        text(label)
            .font(k.ty.ui_medium)
            .color(k.c.text_muted)
            .truncate(),
    )
}

pub fn preview(m: &Message) -> String {
    if m.source.contains("||") {
        return "[spoiler]".into();
    }
    if !m.source.is_empty() {
        return m.source.clone();
    }
    for block in &m.blocks {
        let line: String = block
            .runs
            .iter()
            .map(|r| {
                if r.is(fluxer_red_net::Run::SPOILER) {
                    "[spoiler]"
                } else {
                    &r.text
                }
            })
            .collect();
        if !line.is_empty() {
            return line;
        }
    }
    if !m.embeds.is_empty() {
        "[embed]".into()
    } else {
        "[anexo]".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_mask_spoilers_and_use_parsed_content_when_source_is_empty() {
        assert_eq!(preview(&chat::sample("1", "||segredo||")), "[spoiler]");
        assert_eq!(preview(&chat::samples()[0]), "Novidades da semana");
    }

    #[test]
    fn panels_stay_below_the_header_and_inside_the_window() {
        let spec = crate::app::spec();
        for (name, width, edge) in [
            ("pins", 480., 8.),
            ("favorites", 600., 8.),
            ("search", 420., 0.),
        ] {
            for (window, escape) in [(360., true), (360., false), (1080., false)] {
                let mut state = State::new();
                let (_, set) = spec
                    .scenes
                    .iter()
                    .find(|(scene, _)| *scene == format!("chat-{name}"))
                    .unwrap();
                set(&mut state);
                let mut rt =
                    rune::Runtime::new(state, spec.view, (window, 640.), rune::Env::new(true, 1.));
                rt.frame(0.);
                let [x, y, w, h] = rt.presented(name).unwrap().0;
                let gutter = if name == "search" { 32. } else { 2. * edge };
                assert_eq!(w, f32::min(width, window - gutter));
                if name == "pins" && window > 600. {
                    let [left, _, width, _] = rt.presented("pins-button").unwrap().0;
                    assert_eq!(x + w, left + width);
                } else {
                    assert_eq!(x + w, window - edge);
                }
                assert!(y >= 48. && y + h <= 640.);
                if !escape {
                    rt.pointer_down(4., 100.);
                    rt.pointer_up(4., 100.);
                } else {
                    rt.key(rune::KeyEvent {
                        key: rune::Key::Escape,
                        mods: Default::default(),
                    });
                }
                rt.frame(0.016);
                assert!(!rt.state.pins.open && !rt.state.search.open && !rt.state.favorites.open);
            }
        }
    }
}
