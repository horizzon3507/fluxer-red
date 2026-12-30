//! A person's profile card, opened from the member list, a message author or the account bar.

mod full;

use fluxer_red_net::{
    AVATAR_UNSET, Asset, BANNER_UNSET, Badge, GuildMemberProfile, MutualGuild, NetError, Profile,
    ProfileDetails, ProfileUser, Relationship,
};
use jiff::Timestamp;
use rune::{
    Align, Color, El, Icon, ScrollSpec, Side, TextStyle, Tx, col, el, icon, image::SurfaceFit, row,
    text,
};
use rune_kit::{Button, Kit};

use crate::{app::State, avatars, login, session::Session, settings::profile::Upload, social};

/// What is already known about a person before their profile arrives from the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSeed {
    pub user_id: String,
    pub community: Option<String>,
    pub name: String,
    pub username: Option<String>,
    pub avatar: Option<Asset>,
    pub status: Option<String>,
    pub color: u64,
    pub focus_return: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Loading,
    Ready(Box<Profile>),
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    Preview,
    Popout,
    Menu,
    Full,
    Mutual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileCard {
    seed: ProfileSeed,
    phase: Phase,
    view: View,
}

impl ProfileCard {
    fn expanded(&self) -> bool {
        matches!(self.view, View::Full | View::Mutual)
    }

    #[cfg(test)]
    pub fn user_id(&self) -> &str {
        &self.seed.user_id
    }

    pub fn banner_asset(&self) -> Option<Asset> {
        let Phase::Ready(profile) = &self.phase else {
            return None;
        };
        if self.unset(profile, BANNER_UNSET) {
            return None;
        }
        let member = profile
            .guild_member_profile
            .as_ref()
            .and_then(|p| p.banner.as_deref());
        let (community, hash) = match (&self.seed.community, member) {
            (Some(id), Some(hash)) if !hash.is_empty() => (Some(id.clone()), hash),
            _ => (
                None,
                profile
                    .user_profile
                    .as_ref()
                    .and_then(|p| p.banner.as_deref())
                    .filter(|h| !h.is_empty())
                    .or(profile.user.banner.as_deref())
                    .filter(|h| !h.is_empty())?,
            ),
        };
        Some(Asset::Banner {
            user: profile.user.id.clone(),
            community,
            hash: hash.into(),
        })
    }

    /// Whether the community profile shows nothing here, not even the global image.
    fn unset(&self, profile: &Profile, bit: u64) -> bool {
        self.seed.community.is_some()
            && profile
                .guild_member
                .as_ref()
                .and_then(|member| member.profile_flags)
                .is_some_and(|flags| flags & bit != 0)
    }

    pub fn avatar_asset(&self) -> Option<Asset> {
        if let Phase::Ready(profile) = &self.phase {
            if self.unset(profile, AVATAR_UNSET) {
                return None;
            }
            if let (Some(community), Some(hash)) = (&self.seed.community, profile.guild_avatar()) {
                return Some(Asset::MemberAvatar {
                    community: community.clone(),
                    user: profile.user.id.clone(),
                    hash: hash.to_owned(),
                });
            }
            if let Some(hash) = profile.avatar() {
                return Some(Asset::Avatar {
                    user: profile.user.id.clone(),
                    hash: hash.to_owned(),
                });
            }
        }
        self.seed.avatar.clone()
    }
}

impl State {
    /// Opens the profile card for a person and asks the server for their full profile.
    pub fn open_profile(&mut self, seed: ProfileSeed) {
        self.show_profile(seed, View::Popout);
    }

    pub fn profile_menu(&mut self, seed: ProfileSeed) {
        self.show_profile(seed, View::Menu);
    }

    fn show_profile(&mut self, seed: ProfileSeed, view: View) {
        let user_id = seed.user_id.clone();
        let community = seed.community.clone();
        self.profile = Some(ProfileCard {
            seed,
            view,
            phase: Phase::Loading,
        });
        self.show_avatars();
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.profile(
                account.user.id.clone(),
                account.token.clone(),
                user_id,
                community,
            );
        }
    }

    pub fn close_profile(&mut self) {
        self.profile = None;
    }

    pub fn on_profile(
        &mut self,
        requester: &str,
        user: &str,
        community: Option<&str>,
        result: Result<Profile, NetError>,
    ) {
        let Session::SignedIn { account, .. } = &self.session else {
            return;
        };
        if account.user.id != requester {
            return;
        }
        let Some(card) = &mut self.profile else {
            return;
        };
        if card.seed.user_id != user || card.seed.community.as_deref() != community {
            return;
        }
        card.phase = match result {
            Ok(profile) => Phase::Ready(Box::new(profile)),
            Err(_) => Phase::Failed,
        };
        self.show_avatars();
    }
}

pub fn overlays(s: &State, k: &Kit, cx: &rune::Cx<State>, layer: &mut Vec<El>) {
    let Some(card) = &s.profile else {
        return;
    };
    let is_self = matches!(&s.session, Session::SignedIn {account,..} if account.user.id == card.seed.user_id);
    let mut panel = if card.view == View::Menu {
        let mut menu = col()
            .key("profile-menu")
            .role("dialog")
            .label("Ações do perfil")
            .w((cx.window_width() - 16.).clamp(1., 220.))
            .padding(8.)
            .gap(4.)
            .radius(8.)
            .fill(k.c.bg_base)
            .modal(true, State::close_profile)
            .child(
                Button::new("Ver perfil")
                    .on_press(show_full)
                    .build(k)
                    .key("view-profile"),
            );
        if !is_self {
            menu = menu.child(relationship(s, k, &card.seed.user_id));
        }
        menu
    } else {
        profile_panel(s, card, k, cx, is_self)
    };
    if let Some(target) = &card.seed.focus_return {
        panel = panel.focus_return(target.clone());
        if !card.expanded() && cx.window_width() >= 650. {
            let side = if target == "account-profile" {
                Side::Top
            } else if target.starts_with("profile-author-") {
                Side::Right
            } else {
                Side::Left
            };
            layer.push(panel.anchored(target.clone(), side, Align::Start, 0.));
            return;
        }
    }
    if card.expanded() {
        layer.push(
            el().absolute(0., 0.)
                .w_full()
                .h_full()
                .fill(Color::srgb(0).alpha(0.8)),
        );
    }
    layer.push(
        col()
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .padding(8.)
            .center()
            .child(panel),
    );
}

/// An image chosen and not saved yet, the hash of the global one and that of the community one.
pub type PreviewImage = (Option<Upload>, Option<String>, Option<String>);

/// The profile as the settings have it, saved or not.
pub struct Preview {
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    pub accent: Option<u64>,
    pub community: Option<String>,
    pub avatar: PreviewImage,
    pub banner: PreviewImage,
    pub joined_at: Option<String>,
    pub custom: String,
    pub timezone: String,
    pub badges: Vec<Badge>,
}

/// The colour of a badge that has a caption in place of an image.
pub fn caption_ink(k: &Kit) -> Color {
    Color::srgb(if k.dark { 0xb0adff } else { 0x413cdd })
}

pub fn settings_preview(s: &State, preview: Preview, k: &Kit) -> El {
    let Session::SignedIn { account, .. } = &s.session else {
        return el();
    };
    let user = &account.user;
    let (avatar_upload, avatar_hash, member_avatar) = preview.avatar;
    let (banner_upload, banner_hash, member_banner) = preview.banner;
    let profile = Profile {
        user: ProfileUser {
            id: user.id.clone(),
            username: user.username.clone(),
            discriminator: s
                .own
                .as_ref()
                .map(|own| own.discriminator.clone())
                .filter(|number| !number.is_empty())
                .or_else(|| user.discriminator.clone()),
            global_name: Some(preview.name.clone()),
            avatar: avatar_hash,
            banner: banner_hash,
            pronouns: Some(preview.pronouns),
            bio: Some(preview.bio),
            accent_color: preview.accent,
            ..ProfileUser::default()
        },
        guild_member: preview.community.as_ref().map(|_| GuildMemberProfile {
            avatar: member_avatar,
            joined_at: preview.joined_at,
            ..GuildMemberProfile::default()
        }),
        guild_member_profile: preview.community.as_ref().map(|_| ProfileDetails {
            banner: member_banner,
            ..ProfileDetails::default()
        }),
        ..Profile::default()
    };
    let card = ProfileCard {
        seed: ProfileSeed {
            user_id: user.id.clone(),
            community: preview.community,
            name: preview.name.clone(),
            username: None,
            avatar: None,
            status: s.status().map(str::to_owned),
            color: 0,
            focus_return: None,
        },
        phase: Phase::Ready(Box::new(profile)),
        view: View::Preview,
    };
    let (loaded, name, accent) = card_info(&card, k);
    let mut top = banner(s, &card, accent, 105.);
    if let Some(upload) = &banner_upload {
        top = top.pixels_fit(upload.image.pixels(), SurfaceFit::Fill);
    }
    let mut face = avatar(s, &card, name, k, 80.);
    if let Some(upload) = &avatar_upload {
        face = face.child(
            el().key("preview-avatar-upload")
                .absolute(4., 4.)
                .size(80., 80.)
                .radius(40.)
                .clip_rounded(40.)
                .pixels_fit(upload.image.pixels(), SurfaceFit::Fill),
        );
    }
    let mut badges = row()
        .key("preview-badges")
        .items_center()
        .gap(6.)
        .px(4.)
        .py(4.)
        .radius(6.)
        .fill(k.c.bg_deep.alpha(0.8));
    for badge in &preview.badges {
        let image = badge
            .image
            .clone()
            .and_then(|url| s.avatars.get(&Asset::Badge(url)));
        badges = badges.child(match image {
            Some(image) => el()
                .size(24., 24.)
                .label(badge.label.clone())
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
            None => text(badge.caption.clone().unwrap_or_else(|| badge.label.clone()))
                .font(TextStyle {
                    size: 20.,
                    line_height: 24.,
                    weight: 700.,
                    ..k.ty.ui
                })
                .color(caption_ink(k)),
        });
    }
    let mut under_banner = row().w_full().h(35.).px(12.).items_center();
    if !preview.badges.is_empty() {
        under_banner = under_banner.child(col().grow(1.)).child(badges);
    }
    let mut content = col()
        .fill(background(k))
        .radius(5.5)
        .clip_rounded(5.5)
        .w_full()
        .shrink_by(0.)
        .child(
            col()
                .w_full()
                .h(140.)
                .child(top)
                .child(under_banner)
                .child(face.absolute(10., 55.)),
        );
    let status = (!preview.custom.is_empty()).then(|| {
        text(preview.custom)
            .key("preview-custom")
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
    });
    let time = jiff::tz::TimeZone::get(&preview.timezone)
        .ok()
        .filter(|_| !preview.timezone.is_empty() && card.seed.community.is_none())
        .map(|zone| local_time(zone, k));
    content = content.child(details(s, &card, loaded, name, false, [status, time], k));
    let content = content.child(
        col()
            .key("profile-actions")
            .px(12.)
            .pt(20.)
            .pb(12.)
            .child(action(&card, true, k)),
    );
    col()
        .key("settings-preview")
        .w_full()
        .padding(2.5)
        .radius(8.)
        .clip_rounded(8.)
        .fill(accent)
        .border(2.5, accent)
        .child(content)
}

fn local_time(zone: jiff::tz::TimeZone, k: &Kit) -> El {
    let now = Timestamp::now();
    let there = now.to_zoned_datetime(zone);
    let here = now.to_zoned_datetime(jiff::tz::TimeZone::system());
    let minutes = (there.offset().seconds() - here.offset().seconds()) / 60;
    col()
        .key("preview-time")
        .gap(4.)
        .child(text("Hora local").font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            text(format!("{:02}:{:02}", there.hour(), there.minute()))
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .child(
            text(time_difference(minutes))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        )
}

fn time_difference(minutes: i32) -> String {
    if minutes == 0 {
        return "Mesmo fuso horário que o seu".to_owned();
    }
    let plural = |n: i32, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
    let duration = match (hours, rest) {
        (0, _) => plural(rest, "minuto"),
        (_, 0) => plural(hours, "hora"),
        _ => format!("{} {}", plural(hours, "hora"), plural(rest, "minuto")),
    };
    let side = if minutes > 0 {
        "à sua frente"
    } else {
        "atrás de você"
    };
    format!("{duration} {side}")
}

fn card_info<'a>(card: &'a ProfileCard, k: &Kit) -> (Option<&'a Profile>, &'a str, Color) {
    let loaded = match &card.phase {
        Phase::Ready(profile) => Some(profile.as_ref()),
        _ => None,
    };
    let name = loaded
        .map(Profile::display_name)
        .filter(|n| !n.is_empty())
        .unwrap_or(&card.seed.name);
    let name = if name.is_empty() {
        "Pessoa desconhecida"
    } else {
        name
    };
    let accent = loaded
        .and_then(Profile::accent_color)
        .map(rgb_color)
        .unwrap_or(k.c.layer_03);
    (loaded, name, accent)
}

fn card_content(s: &State, card: &ProfileCard, is_self: bool, k: &Kit) -> (El, Color) {
    let (loaded, name, accent) = card_info(card, k);
    let content = col()
        .fill(background(k))
        .radius(5.5)
        .clip_rounded(5.5)
        .w_full()
        .shrink_by(0.)
        .child(header(s, card, name, accent, k))
        .child(details(s, card, loaded, name, false, Default::default(), k))
        .child(
            col()
                .key("profile-actions")
                .px(12.)
                .pt(20.)
                .pb(12.)
                .child(action(card, is_self, k)),
        );
    (content, accent)
}

fn show_full(s: &mut State) {
    if let Some(card) = &mut s.profile {
        card.view = View::Full;
    }
}

fn full_profile_link(el: El, card: &ProfileCard, k: &Kit) -> El {
    if card.view != View::Popout {
        return el;
    }
    el.role("button")
        .label(format!("Ver perfil de {}", card.seed.name))
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .on_press(|s: &mut State, _: &mut Tx| show_full(s))
}

fn profile_panel(
    s: &State,
    card: &ProfileCard,
    k: &Kit,
    cx: &rune::Cx<State>,
    is_self: bool,
) -> El {
    if card.expanded() {
        let (loaded, name, accent) = card_info(card, k);
        return full::panel(
            s,
            card,
            k,
            cx,
            full::Content {
                loaded,
                name,
                accent,
                is_self,
            },
        );
    }
    let (content, accent) = card_content(s, card, is_self, k);
    col()
        .key("profile-card")
        .role("dialog")
        .label("Perfil")
        .w((cx.window_width() - 16.).clamp(1., 305.))
        .max_h((cx.window_height() - 16.).clamp(1., 525.))
        .padding(2.5)
        .min_h(0.)
        .radius(8.)
        .clip_rounded(8.)
        .fill(accent)
        .border(2.5, accent)
        .scroll(ScrollSpec::default())
        .modal(true, State::close_profile)
        .child(content)
}

fn background(k: &Kit) -> Color {
    Color::srgb(if k.dark { 0x0c0b0e } else { 0xfbfbfc })
}

fn font(k: &Kit, size: f32, weight: f32, line: f32) -> TextStyle {
    let scale = k.ty.ui.size / 14.;
    TextStyle::new(size * scale, weight)
        .family(k.ty.ui.family)
        .lh(line * scale)
}

fn identity(card: &ProfileCard, loaded: Option<&Profile>, name: &str, k: &Kit) -> El {
    let username = loaded
        .map(|p| p.user.username.as_str())
        .filter(|u| !u.is_empty())
        .or(card.seed.username.as_deref());
    let pronouns = loaded.map(Profile::pronouns).unwrap_or("");
    let is_bot = loaded.is_some_and(|p| p.user.bot);
    let title_font = if card.expanded() {
        font(k, 24., 600., 30.)
    } else {
        font(
            k,
            (480. / name.chars().count() as f32).clamp(17., 20.),
            500.,
            24.,
        )
    };
    let mut title = row().items_center().gap(6.).child(full_profile_link(
        text(name.to_owned())
            .key("profile-name")
            .font(title_font)
            .color(k.c.text_base)
            .min_w(0.)
            .truncate(),
        card,
        k,
    ));
    if is_bot {
        title = title.child(
            row()
                .px(4.)
                .radius(4.)
                .fill(Color::srgb(0x413cdd))
                .child(text("BOT").font(k.ty.small_medium).color(k.c.white)),
        );
    }
    let mut identity = col().w_full().gap(4.).child(title);
    if let Some(username) = username {
        let tag = loaded
            .and_then(|p| p.user.discriminator.as_deref())
            .filter(|d| !d.is_empty() && *d != "0")
            .map_or_else(|| username.to_owned(), |d| format!("{username}#{d}"));
        identity = identity.child(
            text(tag)
                .key("profile-handle")
                .font(k.ty.ui_compact)
                .color(k.c.text_faint)
                .truncate(),
        );
    }
    if !pronouns.is_empty() {
        identity = identity.child(
            col().pt(4.).child(
                text(pronouns.to_owned())
                    .font(font(k, 13., 400., 20.))
                    .color(k.c.text_faint)
                    .wrap(),
            ),
        );
    }
    identity
}

fn membership(
    s: &State,
    card: &ProfileCard,
    profile: &Profile,
    stack_dates: bool,
    k: &Kit,
) -> Option<El> {
    let joined = profile
        .joined_at()
        .and_then(|iso| iso.parse::<Timestamp>().ok());
    // Fluxer snowflakes store milliseconds since 2015 above the 22 worker/sequence bits.
    let created = profile
        .user
        .id
        .parse::<u64>()
        .ok()
        .and_then(|id| Timestamp::from_millisecond(1_420_070_400_000 + (id >> 22) as i64).ok());
    if card.view == View::Preview
        && joined.is_none()
        && let Some(created) = created
    {
        return Some(
            col()
                .key("profile-meta")
                .gap(4.)
                .child(
                    text("Membro do Fluxer desde")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(date_row("Fluxer", None, created, false, k)),
        );
    }
    if created.is_none() && joined.is_none() {
        return None;
    }
    let mut dates = if stack_dates || k.ty.ui.size > 14. {
        col()
    } else {
        row().items_center()
    }
    .gap(0.);
    if let Some(created) = created {
        let mark = col()
            .w(16.)
            .h(16.)
            .shrink_by(0.)
            .radius(8.)
            .fill(Color::srgb(0x413cdd))
            .child(icon(&FLUXER, 16.).color(k.c.white));
        dates = dates.child(date_row("Fluxer", Some(mark), created, card.expanded(), k));
    }
    if let Some(joined) = joined {
        let guild = s.directory().and_then(|d| {
            d.communities
                .iter()
                .find(|c| Some(&c.id) == card.seed.community.as_ref())
        });
        let mark = guild.map(|c| {
            if card.expanded() && c.icon.is_empty() {
                col()
                    .size(16., 16.)
                    .radius(8.)
                    .center()
                    .fill(k.c.layer_03)
                    .child(
                        text(crate::home::initials(&c.name))
                            .font(font(k, 8., 500., 10.))
                            .color(k.c.text_faint),
                    )
            } else {
                avatars::face(s, avatars::community_asset(c), &c.name, 16., k)
            }
        });
        dates = dates.child(date_row(
            guild.map_or("Comunidade", |c| &c.name),
            mark,
            joined,
            card.expanded(),
            k,
        ));
    }
    Some(
        col()
            .key("profile-meta")
            .gap(4.)
            .child(
                text("Membro desde")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(dates),
    )
}

fn details(
    s: &State,
    card: &ProfileCard,
    loaded: Option<&Profile>,
    name: &str,
    stack_dates: bool,
    [after_name, after_bio]: [Option<El>; 2],
    k: &Kit,
) -> El {
    let bio = loaded.map(Profile::bio).unwrap_or("");
    let mut body = col().key("profile-body").w_full().shrink_by(0.);
    body = if card.expanded() {
        body.px(17.).pt(20.).pb(17.).gap(13.)
    } else {
        body.px(16.)
            .pt(14.)
            .gap(8.)
            .child(identity(card, loaded, name, k))
    };
    if let Some(row) = after_name {
        body = body.child(row);
    }
    if !bio.is_empty() {
        body = body.child(
            text(bio.to_owned())
                .key("profile-bio")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap(),
        );
    }
    if let Some(section) = after_bio {
        body = body.child(section);
    }
    if let Some(meta) = loaded.and_then(|profile| membership(s, card, profile, stack_dates, k)) {
        body = body.child(meta);
    }
    if card.view != View::Preview
        && let Some(member) = loaded.and_then(|p| p.guild_member.as_ref())
    {
        let roles = match member.roles.len() {
            0 => text("Este usuário não tem cargos nesta comunidade.")
                .font(font(k, 12., 400., 16.).italic())
                .color(k.c.text_faint),
            n => text(if n == 1 {
                "1 cargo".to_owned()
            } else {
                format!("{n} cargos")
            })
            .font(k.ty.small)
            .color(k.c.text_muted),
        };
        body = body.child(
            col()
                .key("profile-roles")
                .gap(4.)
                .child(text("Cargos").font(k.ty.ui_medium).color(k.c.text_base))
                .child(roles.wrap()),
        );
    }
    match &card.phase {
        Phase::Loading => {
            body = body.child(login::busy("Carregando perfil…", k).key("profile-loading"));
        }
        Phase::Failed => {
            body = body.child(
                text("Não foi possível carregar mais detalhes.")
                    .key("profile-failed")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            );
        }
        Phase::Ready(_) => {}
    }

    body
}

fn action(card: &ProfileCard, is_self: bool, k: &Kit) -> El {
    let preview = card.view == View::Preview;
    let scale = k.ty.ui.size / 14.;
    let uid = card.seed.user_id.clone();
    let (key, label, glyph) = if is_self && !preview {
        ("profile-edit", "Editar perfil", &PENCIL)
    } else {
        ("profile-dm", "Enviar mensagem", &CHAT)
    };
    let button = row()
        .h(34. * scale.max(1.))
        .border(1., k.c.white.alpha(0.18))
        .center()
        .gap(6.)
        .radius(8.)
        .fill(Color::srgb(0x413cdd))
        .child(icon(glyph, 16.).color(k.c.white))
        .child(text(label).font(font(k, 13., 600., 18.)).color(k.c.white));
    let button = if card.expanded() {
        button.px(11.)
    } else {
        button.w_full()
    };
    if preview {
        return button.opacity(0.45).a11y_hidden();
    }
    button
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2., 2., k.c.border_focus)
        .hover(Color::srgb(0x3530bb))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.close_profile();
            if is_self {
                s.open_tab(crate::settings::Tab::Profile)
            } else {
                s.start_dm(uid.clone(), tx)
            }
        })
}

// FluxerIconMark.tsx, fluxerapp/fluxer (AGPL-3.0-or-later).
static FLUXER: Icon = Icon {
    name: "profile-fluxer",
    view: 512.,
    body: r#"<path fill="currentColor" d="M121.272 233.143C107.829 233.143 96.5983 222.277 98.2527 208.935C100.041 194.517 103.743 182.243 109.359 172.114C118.044 156.724 129.321 145.524 143.187 138.514C157.206 131.505 171.987 128 187.53 128C203.073 128 217.168 131.505 229.816 138.514C242.616 145.371 257.473 155.886 274.387 170.057C285.816 179.657 294.806 186.514 301.359 190.629C308.063 194.59 315.53 196.571 323.759 196.571C337.016 196.571 347.454 191.848 355.073 182.4C358.706 177.895 361.421 172.385 363.218 165.87C366.904 152.504 377.243 140.8 391.107 140.8V140.8C404.499 140.8 415.745 151.539 414.202 164.842C412.521 179.332 408.811 191.661 403.073 201.829C394.387 217.219 383.035 228.419 369.016 235.429C354.997 242.438 340.216 245.943 324.673 245.943C309.13 245.943 294.959 242.667 282.159 236.114C269.359 229.41 254.578 218.667 237.816 203.886C226.844 194.286 217.93 187.505 211.073 183.543C204.216 179.429 196.673 177.371 188.444 177.371C176.101 177.371 165.892 181.638 157.816 190.171C153.612 194.613 150.564 200.623 148.673 208.202C145.336 221.569 135.05 233.143 121.272 233.143V233.143ZM121.272 371.2C107.829 371.2 96.5983 360.334 98.2527 346.993C100.041 332.574 103.743 320.3 109.359 310.171C118.044 294.781 129.321 283.581 143.187 276.571C157.206 269.562 171.987 266.057 187.53 266.057C203.073 266.057 217.168 269.562 229.816 276.571C242.616 283.429 257.473 293.943 274.387 308.114C285.816 317.714 294.806 324.571 301.359 328.686C308.063 332.648 315.53 334.629 323.759 334.629C337.016 334.629 347.454 329.905 355.073 320.457C358.706 315.952 361.421 310.442 363.218 303.927C366.904 290.561 377.243 278.857 391.107 278.857V278.857C404.499 278.857 415.745 289.597 414.202 302.899C412.521 317.389 408.811 329.718 403.073 339.886C394.387 355.276 383.035 366.476 369.016 373.486C354.997 380.495 340.216 384 324.673 384C309.13 384 294.959 380.724 282.159 374.171C269.359 367.467 254.578 356.724 237.816 341.943C226.844 332.343 217.93 325.562 211.073 321.6C204.216 317.486 196.673 315.429 188.444 315.429C176.101 315.429 165.892 319.695 157.816 328.229C153.612 332.67 150.564 338.68 148.673 346.259C145.336 359.626 135.05 371.2 121.272 371.2V371.2Z"/>"#,
};

static CHAT: Icon = Icon {
    name: "profile-message",
    view: 16.,
    body: r#"<path fill="currentColor" d="M2 8a6 6 0 1 1 6 6H2Z"/>"#,
};
pub(crate) static PENCIL: Icon = Icon {
    name: "profile-pencil",
    view: 16.,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.2" d="M2 11l9-9 3 3-9 9H2ZM9 4l3 3"/>"#,
};
fn header(s: &State, card: &ProfileCard, name: &str, accent: Color, k: &Kit) -> El {
    let banner = banner(s, card, accent, 105.);
    let avatar = avatar(s, card, name, k, 80.).absolute(10., 55.);
    col()
        .w_full()
        .h(140.)
        .child(banner)
        .child(full_profile_link(avatar, card, k))
}

fn banner(s: &State, card: &ProfileCard, accent: Color, height: f32) -> El {
    let mut banner = el().key("profile-banner").w_full().h(height).fill(accent);
    if let Some(asset) = card.banner_asset()
        && let Some(image) = s.avatars.get(&asset)
    {
        banner = banner.pixels_fit(image.pixels(), SurfaceFit::Fill);
    }
    banner
}

fn avatar(s: &State, card: &ProfileCard, name: &str, k: &Kit, size: f32) -> El {
    let scale = size / 80.;
    let border = if card.expanded() { size / 24. } else { 4. };
    let outer = size + 2. * border;
    let face = if card.expanded() && card.avatar_asset().is_none() {
        full::default_avatar(&card.seed.user_id, size, k)
    } else {
        avatars::face(s, card.avatar_asset(), name, size, k)
    };
    let mut avatar = col()
        .key("profile-avatar")
        .size(outer, outer)
        .radius(outer / 2.)
        .fill(background(k))
        .center()
        .child(face);
    if let Some(status) = card.seed.status.as_deref() {
        let dot = col()
            .size(16. * scale, 16. * scale)
            .radius(8. * scale)
            .center();
        let (label, mark) = match status {
            "online" => ("Online", dot.fill(Color::srgb(0x1aaf6e))),
            "idle" => (
                "Ausente",
                dot.fill(Color::srgb(0xf0b232)).child(
                    el().absolute(0., 0.)
                        .size(11. * scale, 11. * scale)
                        .radius(6. * scale)
                        .fill(background(k)),
                ),
            ),
            "dnd" => (
                "Não perturbe",
                dot.fill(k.c.danger.icon).child(
                    el().size(10. * scale, 3. * scale)
                        .radius(2. * scale)
                        .fill(background(k)),
                ),
            ),
            _ => ("Offline", dot.border(4. * scale, k.c.text_faint)),
        };
        avatar = avatar.child(
            col()
                .absolute(outer - 28. * scale, outer - 28. * scale)
                .key("profile-status")
                .role("img")
                .label(label)
                .size(24. * scale, 24. * scale)
                .radius(12. * scale)
                .center()
                .fill(background(k))
                .child(mark),
        );
    }
    avatar
}

fn relationship(s: &State, k: &Kit, user: &str) -> El {
    let kind = s
        .directory()
        .and_then(|dir| social::relationship_of(dir, user))
        .map(|r| r.kind);
    let label = match kind {
        Some(Relationship::FRIEND) => "Remover amigo",
        Some(Relationship::INCOMING) => "Aceitar pedido",
        Some(Relationship::OUTGOING) => "Cancelar pedido",
        Some(Relationship::BLOCKED) => "Desbloquear",
        _ => "Adicionar amigo",
    };
    let uid = user.to_owned();
    let change = move |s: &mut State| match kind {
        Some(Relationship::FRIEND | Relationship::OUTGOING | Relationship::BLOCKED) => {
            s.remove_friend(uid.clone())
        }
        Some(Relationship::INCOMING) => s.accept_friend(uid.clone()),
        _ => {
            s.send_friend_request_by_id(uid.clone());
        }
    };
    if s.profile.as_ref().is_some_and(ProfileCard::expanded) {
        return full::relationship_button(k, kind, label, change);
    }
    Button::new(label)
        .on_press(change)
        .build(k)
        .key("profile-relationship")
}

fn rgb_color(rgb: u64) -> Color {
    Color::srgb((rgb & 0xFF_FFFF) as u32)
}

fn date_row(label: &str, mark: Option<El>, ts: Timestamp, expanded: bool, k: &Kit) -> El {
    let d = ts.to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
    let month = match d.month() {
        1 => "jan",
        2 => "fev",
        3 => "mar",
        4 => "abr",
        5 => "mai",
        6 => "jun",
        7 => "jul",
        8 => "ago",
        9 => "set",
        10 => "out",
        11 => "nov",
        _ => "dez",
    };
    let value = format!("{} de {}. de {}", d.day(), month, d.year());
    let mut line = row()
        .pr(8.)
        .shrink_by(1.)
        .items_center()
        .gap(4.)
        .min_w(0.)
        .label(format!("{label}: {value}"));
    if let Some(mark) = mark {
        line = line.child(mark);
    }
    if expanded {
        return line.child(
            text(value)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .min_w(0.)
                .wrap(),
        );
    }
    line.w_full().child(
        text(value)
            .w(0.)
            .grow(1.)
            .font(k.ty.ui)
            .color(k.c.text_base)
            .min_w(0.)
            .wrap(),
    )
}

pub const LUNA: &str = "1459154740838400001";

pub fn sample_full(s: &mut State) {
    sample(s);
    let Some(card) = s.profile.as_mut() else {
        return;
    };
    card.view = View::Full;
    card.seed.user_id = LUNA.into();
    card.seed.name = "Luna".into();
    card.seed.username = Some("luna".into());
    card.seed.status = Some("online".into());
    card.seed.avatar = None;
    card.seed.focus_return = None;
    if let Phase::Ready(p) = &mut card.phase {
        p.user.id = LUNA.into();
        p.user.username = "luna".into();
        p.user.global_name = Some("Luna".into());
        p.user.avatar = None;
        p.user_profile = Some(ProfileDetails {
            bio: Some("Design e ilustração.".into()),
            ..Default::default()
        });
        p.guild_member = Some(GuildMemberProfile {
            joined_at: Some("2026-11-30T12:00:00Z".into()),
            ..Default::default()
        });
        p.mutual_guilds.truncate(1);
    }
}

/// Opens a sample profile card with rich details, for scenes.
pub fn sample(s: &mut State) {
    s.profile = Some(ProfileCard {
        seed: ProfileSeed {
            user_id: "2".into(),
            community: Some("10".into()),
            name: "Bia".into(),
            username: Some("bia".into()),
            avatar: Some(Asset::Avatar {
                user: "2".into(),
                hash: "ava-bia".into(),
            }),
            status: Some("idle".into()),
            color: 0x6457cc,
            focus_return: Some("person-2".into()),
        },
        view: View::Popout,
        phase: Phase::Ready(Box::new(Profile {
            user: ProfileUser {
                id: "2".into(),
                username: "bia".into(),
                discriminator: Some("1201".into()),
                global_name: Some("Bia".into()),
                avatar: Some("ava-bia".into()),
                accent_color: Some(0x6457cc),
                ..ProfileUser::default()
            },
            user_profile: Some(ProfileDetails {
                bio: Some("Design, café e tipografia.".into()),
                pronouns: None,
                accent_color: Some(0x6457cc),
                banner: None,
            }),
            guild_member: Some(GuildMemberProfile {
                nick: Some("Bia (Design)".into()),
                avatar: None,
                roles: vec![],
                joined_at: Some("2025-03-14T12:00:00Z".into()),
                ..GuildMemberProfile::default()
            }),
            guild_member_profile: None,
            mutual_guilds: vec![
                MutualGuild {
                    id: "10".into(),
                    nick: None,
                },
                MutualGuild {
                    id: "12".into(),
                    nick: None,
                },
            ],
        })),
    });
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Runtime};

    use super::*;
    use crate::{app, session::Event};

    #[test]
    fn the_offset_is_told_from_the_viewers_side() {
        assert_eq!(time_difference(0), "Mesmo fuso horário que o seu");
        assert_eq!(time_difference(60), "1 hora à sua frente");
        assert_eq!(time_difference(-330), "5 horas 30 minutos atrás de você");
    }

    fn scene(name: &str) -> Runtime<State> {
        let spec = app::spec();
        let (_, set) = spec
            .scenes
            .iter()
            .find(|(n, _)| *n == name)
            .expect("scene exists");
        let mut state = State::new();
        set(&mut state);
        let mut rt = Runtime::new(state, spec.view, (1080.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn opening_a_profile_from_the_member_list_shows_the_card_and_escape_closes_it() {
        let mut rt = scene("chat-people");
        assert!(rt.state.profile.is_none());

        press(&mut rt, "person-2");
        assert_eq!(
            rt.state.profile.as_ref().map(ProfileCard::user_id),
            Some("2")
        );
        assert!(rt.find("profile-body").is_some());
        assert!(rt.find("profile-loading").is_some());

        rt.key(KeyEvent::from(Key::Escape));
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.profile.is_none());
        assert!(rt.find("profile-body").is_none());
    }

    #[test]
    fn opening_a_profile_from_a_message_author_and_account_footer() {
        let mut rt = scene("chat");
        rt.update(|_, tx| {
            tx.instant();
            tx.scroll_center("author");
        });
        rt.frame(1.0 / 60.0);
        press(&mut rt, "author");
        assert!(rt.state.profile.is_some());
        assert!(rt.find("profile-body").is_some());

        rt.update(|s, _| s.close_profile());
        rt.frame(1.0 / 60.0);

        press(&mut rt, "account-profile");
        assert_eq!(
            rt.state.profile.as_ref().map(ProfileCard::user_id),
            Some("1")
        );
        assert!(rt.find("profile-body").is_some());
        assert!(rt.find("profile-dm").is_none());
        press(&mut rt, "profile-edit");
        assert!(rt.state.profile.is_none());
        assert_eq!(rt.state.settings.open, Some(crate::settings::Tab::Profile));
    }

    #[test]
    fn member_context_menu_links_to_the_full_profile() {
        let mut rt = scene("chat-people");
        let (x, y) = rt.find("person-2").unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(1. / 60.);
        assert!(rt.find("profile-relationship").is_some());
        press(&mut rt, "view-profile");
        assert!(rt.find("profile-menu").is_none());
        assert!(rt.find("profile-body").is_some());
        assert!(rt.find("profile-relationship").is_some());
    }

    #[test]
    fn avatar_opens_the_full_profile_with_mutual_communities() {
        let mut rt = scene("profile");
        assert!(rt.find("profile-relationship").is_none());
        press(&mut rt, "profile-avatar");
        assert!(rt.find("profile-relationship").is_some());
        assert!(rt.find("profile-mutual").is_some());
    }

    #[test]
    fn full_profile_switches_tabs_and_opens_a_mutual_community() {
        let mut rt = scene("profile-full");
        assert!(rt.find("profile-bio").is_some());
        press(&mut rt, "profile-mutual");
        assert!(rt.find("profile-bio").is_none());
        assert!(rt.find("profile-community-10").is_some());
        press(&mut rt, "profile-overview");
        assert!(rt.find("profile-bio").is_some());
        press(&mut rt, "profile-mutual");
        press(&mut rt, "profile-community-10");
        assert!(rt.state.profile.is_none());
        assert_eq!(
            rt.state
                .home
                .community(rt.state.directory().unwrap())
                .unwrap()
                .name,
            "Estúdio Aurora"
        );
    }

    #[test]
    fn banner_prefers_the_member_image_then_falls_back_to_the_user() {
        let mut rt = scene("profile");
        assert!(rt.find("profile-roles").is_some());
        let card = rt.state.profile.as_mut().unwrap();
        let Phase::Ready(profile) = &mut card.phase else {
            unreachable!()
        };
        profile.user.banner = Some("global".into());
        profile.guild_member_profile = Some(ProfileDetails {
            banner: Some("local".into()),
            ..Default::default()
        });
        assert_eq!(
            card.banner_asset(),
            Some(Asset::Banner {
                user: "2".into(),
                community: Some("10".into()),
                hash: "local".into()
            })
        );
        card.seed.community = None;
        assert_eq!(
            card.banner_asset(),
            Some(Asset::Banner {
                user: "2".into(),
                community: None,
                hash: "global".into()
            })
        );
    }

    #[test]
    fn clicking_outside_dismisses_the_anchored_card() {
        let mut rt = scene("chat-people");
        press(&mut rt, "person-2");
        let (avatar_x, avatar_y) = rt.find("profile-avatar").unwrap();
        let (banner_x, banner_y) = rt.find("profile-banner").unwrap();
        assert!(avatar_x < banner_x);
        assert!((avatar_y - banner_y - 46.5).abs() < 1.);
        rt.pointer_down(3., 3.);
        rt.pointer_up(3., 3.);
        rt.frame(1. / 60.);
        assert!(rt.state.profile.is_none());
    }

    #[test]
    fn profile_card_updates_when_server_response_arrives_and_ignores_stale_ones() {
        let mut rt = scene("chat-people");
        press(&mut rt, "person-2");

        // Response for a different user is ignored.
        rt.update(|s, _| {
            s.on_profile(
                "1",
                "3",
                Some("10"),
                Ok(Profile {
                    user: ProfileUser {
                        id: "3".into(),
                        username: "caio".into(),
                        ..ProfileUser::default()
                    },
                    ..Profile::default()
                }),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("profile-loading").is_some());

        // Response from a previous signed-in account is ignored.
        rt.update(|s, _| {
            s.on_profile(
                "999",
                "2",
                Some("10"),
                Ok(Profile {
                    user: ProfileUser {
                        id: "2".into(),
                        username: "bia".into(),
                        ..ProfileUser::default()
                    },
                    ..Profile::default()
                }),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("profile-loading").is_some());

        // Matching response populates bio and metadata.
        rt.update(|s, _| {
            s.on_profile(
                "1",
                "2",
                Some("10"),
                Ok(Profile {
                    user: ProfileUser {
                        id: "2".into(),
                        username: "bia".into(),
                        global_name: Some("Bia".into()),
                        ..ProfileUser::default()
                    },
                    user_profile: Some(ProfileDetails {
                        bio: Some("Design e café.".into()),
                        pronouns: Some("ela/dela".into()),
                        accent_color: Some(0x61AFEF),
                        banner: None,
                    }),
                    guild_member: Some(GuildMemberProfile {
                        nick: Some("Bia (Design)".into()),
                        joined_at: Some("2025-03-14T12:00:00Z".into()),
                        ..GuildMemberProfile::default()
                    }),
                    guild_member_profile: None,
                    mutual_guilds: vec![MutualGuild {
                        id: "10".into(),
                        nick: None,
                    }],
                }),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("profile-loading").is_none());
        assert!(rt.find("profile-bio").is_some());
        assert!(rt.find("profile-meta").is_some());
    }

    #[test]
    fn profile_card_shows_fallback_on_failure_and_clears_on_sign_out() {
        let mut rt = scene("chat-people");
        press(&mut rt, "person-2");
        rt.update(|s, _| {
            s.on_profile(
                "1",
                "2",
                Some("10"),
                Err(NetError::Unreachable(String::new())),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("profile-failed").is_some());

        rt.update(|s, tx| s.on(Event::SignOut, tx));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.profile.is_none());
    }

    #[test]
    fn a_hidden_community_picture_does_not_fall_back_to_the_global_one() {
        let profile: Profile = serde_json::from_str(
            r#"{"user":{"id":"2","username":"bia","avatar":"a","banner":"b"},
                "guild_member":{"profile_flags":3}}"#,
        )
        .unwrap();
        let mut card = ProfileCard {
            seed: ProfileSeed {
                user_id: "2".into(),
                community: Some("10".into()),
                name: "Bia".into(),
                username: None,
                avatar: None,
                status: None,
                color: 0,
                focus_return: None,
            },
            phase: Phase::Ready(Box::new(profile)),
            view: View::Popout,
        };
        assert!(card.avatar_asset().is_none() && card.banner_asset().is_none());
        card.seed.community = None;
        assert!(card.avatar_asset().is_some() && card.banner_asset().is_some());
    }
}
