//! Full profile opened from the popout or a person's context menu.
use super::*;

pub(super) struct Content<'a> {
    pub loaded: Option<&'a Profile>,
    pub name: &'a str,
    pub accent: Color,
    pub is_self: bool,
}

pub(super) fn panel(
    s: &State,
    card: &ProfileCard,
    k: &Kit,
    cx: &rune::Cx<State>,
    info: Content<'_>,
) -> El {
    let room = (cx.window_height() - 48.).max(1.);
    let width = (cx.window_width() - 48.)
        .min((room / 1.3).max(360.))
        .clamp(1., 640.);
    let height = (width * 1.3).max(480.).min(room);
    let inner = (width - 8.).max(1.);
    let scale = inner / 600.;
    let banner_height = inner * 0.35;
    let tight = inner < 430. * k.ty.ui.size / 14.;
    let mut actions = row()
        .key("profile-actions")
        .items_center()
        .gap(8.)
        .child(action(card, info.is_self, k));
    if !info.is_self {
        actions = actions.child(relationship(s, k, &card.seed.user_id));
    }
    let count = info.loaded.map_or(0, |profile| profile.mutual_guilds.len());
    let mut content = col()
        .w_full()
        .shrink_by(0.)
        .child(banner(s, card, info.accent, banner_height))
        .child(
            row()
                .w_full()
                .pr(17.)
                .pt(if tight { 65. * scale + 8. } else { 21. })
                .child(el().grow(1.))
                .child(actions),
        )
        .child(
            avatar(s, card, info.name, k, 120. * scale)
                .absolute(16. * scale, banner_height - 65. * scale),
        )
        .child(
            col()
                .w_full()
                .px(29.)
                .pt(20.)
                .child(identity(card, info.loaded, info.name, k)),
        );
    let mut body = col().w_full().px(17.).pt(15.).pb(17.);
    if !info.is_self && info.loaded.is_some() {
        let mut tabs = if tight { col() } else { row() };
        tabs = tabs
            .role("tablist")
            .focus_group()
            .focus_group_active(if card.view == View::Mutual {
                "profile-mutual"
            } else {
                "profile-overview"
            })
            .label("Perfil")
            .child(tab(
                "profile-overview",
                "Visão geral".into(),
                View::Full,
                card,
                k,
            ))
            .child(tab(
                "profile-mutual",
                format!("Comunidades em comum ({count})"),
                View::Mutual,
                card,
                k,
            ));
        body = body
            .child(tabs)
            .child(el().w_full().h(1.).fill(k.c.border_base));
    }
    let page = match (&card.view, info.loaded) {
        (View::Mutual, Some(profile)) => communities(s, profile, k),
        _ => details(
            s,
            card,
            info.loaded,
            info.name,
            tight,
            Default::default(),
            k,
        ),
    };
    content = content
        .child(body.child(page))
        .min_h((height - 8.).max(0.))
        .fill(background(k))
        .radius(4.)
        .clip_rounded(4.);
    col()
        .key("profile-card")
        .role("dialog")
        .label("Perfil")
        .size(width, height)
        .padding(4.)
        .radius(8.)
        .clip_rounded(8.)
        .fill(info.accent)
        .modal(true, State::close_profile)
        .child(
            col()
                .key("profile-scroll")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

fn tab(key: &'static str, label: String, view: View, card: &ProfileCard, k: &Kit) -> El {
    let active = card.view == view;
    let accent = Color::srgb(if k.dark { 0xb5b2ff } else { 0x413cdd });
    let mut tab = col()
        .key(key)
        .role("tab")
        .label(label.clone())
        .a11y_selected(active)
        .focusable(true)
        .focus_ring(2., -2., k.c.border_focus)
        .center()
        .px(16.)
        .min_h(40.)
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some(card) = &mut s.profile {
                card.view = view.clone();
            }
        })
        .child(
            text(label)
                .font(font(k, 14., 500., 20.))
                .color(if active { accent } else { k.c.text_muted })
                .wrap(),
        );
    if active {
        tab = tab.child(
            el().pin(Some(0.), None, Some(0.), Some(-1.))
                .h(3.)
                .fill(accent),
        );
    }
    tab
}

fn communities(s: &State, profile: &Profile, k: &Kit) -> El {
    let mut list = col().key("profile-communities").w_full().pt(12.).gap(4.);
    if profile.mutual_guilds.is_empty() {
        return list.child(
            text("Nenhuma comunidade em comum.")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    for mutual in &profile.mutual_guilds {
        let guild = s
            .directory()
            .and_then(|d| d.communities.iter().find(|c| c.id == mutual.id));
        let Some(guild) = guild else {
            list = list.child(
                text("Comunidade indisponível")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            );
            continue;
        };
        let id = guild.id.clone();
        let mut item = row()
            .w_full()
            .items_center()
            .padding(8.)
            .gap(12.)
            .radius(6.)
            .child(avatars::face(
                s,
                avatars::community_asset(guild),
                &guild.name,
                40.,
                k,
            ))
            .child(
                text(guild.name.clone())
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .min_w(0.)
                    .truncate(),
            );
        if guild.available {
            item = item
                .key(format!("profile-community-{id}"))
                .role("button")
                .label(guild.name.clone())
                .focusable(true)
                .focus_ring(2., -2., k.c.border_focus)
                .hover_fill(k.c.layer_03)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.close_profile();
                    s.social.friends_open = false;
                    s.home.go_to(Some(id.clone()));
                    s.follow_home(tx);
                });
        }
        list = list.child(item);
    }
    list
}

pub(super) fn default_avatar(user: &str, size: f32, k: &Kit) -> El {
    let palette = [0x4641d9, 0xf0b100, 0x00bba7, 0x2b7fff, 0xad46ff, 0x6a7282];
    let index = user.parse::<u64>().unwrap_or_default() % palette.len() as u64;
    col()
        .size(size, size)
        .radius(size / 2.)
        .fill(Color::srgb(palette[index as usize]))
        .child(icon(&FLUXER, size).color(k.c.white))
}

static REMOVE: Icon = Icon {
    name: "profile-remove-friend",
    view: 16.,
    body: r#"<g fill="currentColor"><circle cx="6.5" cy="6" r="4"/><path d="M1 13Q6.5 5 12 13ZM11 8h5v1h-5Z"/></g>"#,
};

pub(super) fn relationship_button(
    k: &Kit,
    kind: Option<u64>,
    label: &'static str,
    change: impl Fn(&mut State) + 'static,
) -> El {
    let glyph = match kind {
        Some(Relationship::FRIEND | Relationship::OUTGOING) => &REMOVE,
        _ => &crate::glyphs::USER_PLUS,
    };
    row()
        .key("profile-relationship")
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .size(34., 34.)
        .radius(8.)
        .fill(if k.dark { k.c.layer_02 } else { background(k) })
        .border(1., k.c.border_base)
        .hover_fill(k.c.layer_03)
        .center()
        .on_press(move |s: &mut State, _: &mut Tx| change(s))
        .child(icon(glyph, 16.).color(k.c.text_base))
}
