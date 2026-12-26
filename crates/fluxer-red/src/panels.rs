//! Shared shell and message previews for the channel popouts and search sidebar.
use crate::{app::State, avatars, chat, home, message};
use fluxer_red_net::Message;
use rune::{El, Icon, ScrollSpec, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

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
        let (key, width, height) = match self {
            Self::Search => ("search", 420., f32::INFINITY),
            Self::Pins => ("pins", 480., 640.),
            Self::Favorites => ("favorites", 600., 900.),
        };
        let sidebar = matches!(self, Self::Search);
        const PIN: Icon = Icon {
            name: "panel-pin",
            view: 24.,
            body: r#"<path d="M3 21l6-6m-5-4 4-1 6-6 1-2 7 7-2 1-6 6-1 4z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
        };
        const BOOKMARK: Icon = Icon {
            name: "panel-bookmark",
            view: 24.,
            body: r#"<path d="M5 3h14v18l-7-4-7 4z" fill="currentColor" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
        };
        let close = Button::new("×")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| self.close(s))
            .build(k)
            .key(format!("{key}-close"))
            .label("Fechar");
        let mut header = row()
            .w_full()
            .px(12.)
            .gap(4.)
            .items_center()
            .min_h(if sidebar { 56. } else { 68. });
        if matches!(self, Self::Pins) {
            header = header.px(16.).child(icon(&PIN, 24.).color(k.c.text_muted));
        }
        if !matches!(self, Self::Favorites) {
            header = header.child(
                text(title.to_owned())
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .truncate(),
            );
        }
        if let Some(toolbar) = toolbar {
            header = header.child(toolbar.grow(1.).min_w(0.));
        } else {
            header = header.child(row().grow(1.));
        }
        header = header.child(close);
        let mut content = col().h_full().grow(1.).min_w(0.).child(header);
        if sidebar {
            content = content.child(row().w_full().h(1.).fill(k.c.border_base));
        }
        let mut panel = row()
            .key(key)
            .w_full()
            .max_w(width)
            .h_full()
            .fill(if sidebar { k.c.page } else { k.c.bg_base })
            .border(1., k.c.border_base)
            .modal(true, move |s: &mut State| self.close(s))
            .label(title.to_owned());
        if !sidebar {
            panel = panel.max_h(height).radius(8.);
        }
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
                            .child(icon(&BOOKMARK, 18.).color(k.c.text_base)),
                    ),
                )
                .child(col().w(1.).h_full().fill(k.c.border_base));
        }
        let edge = if sidebar { 0. } else { 8. };
        layer.push(
            row()
                .pin(Some(edge), Some(52.), Some(edge), Some(edge))
                .justify_end()
                .child(panel.child(content.child(body))),
        );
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
                format!(
                    "{:02}/{:02}/{} {:02}:{:02}",
                    t.day(),
                    t.month(),
                    t.year(),
                    t.hour(),
                    t.minute()
                )
            })
            .unwrap_or_default();
        let search = matches!(self, Self::Search);
        let mut card = row()
            .w_full()
            .px(16.)
            .py(8.)
            .gap(12.)
            .hover_group()
            .radius(if search { 6. } else { 8. })
            .border(1., k.c.border_base);
        if search {
            card = card.fill(k.c.layer_01);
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
                    text(preview(m))
                        .font(k.ty.body)
                        .color(k.c.text_muted)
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

pub fn channel(s: &State, k: &Kit, id: &str) -> Option<El> {
    let (guild, c) = chat::find_channel(s.directory()?, id)?;
    let label = home::channel_name(c, guild.is_some());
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
}
