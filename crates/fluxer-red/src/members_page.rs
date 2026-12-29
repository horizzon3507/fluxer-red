use std::collections::BTreeSet;

use fluxer_red_net::{
    Asset, Community, MemberSearchParams, MemberSearchResponse, Role, SearchableMember,
};
use jiff::Timestamp;
use rune::{Color, Cx, El, Icon, ScrollSpec, TextEdit, TextStyle, Tx, col, icon, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, Menu, MenuItem, TextInput};

use crate::{app::State, avatars, glyphs, profile::ProfileSeed, session::Session};

#[path = "members_moderation.rs"]
mod moderation;

const SEARCH: &str = "Pesquisar por nome de usuário ou ID";
const JOIN_METHOD: &str = "Método de entrada";
const MAX_QUERY_UTF16_UNITS: usize = 100;
const MAX_ROLE_FILTERS: usize = 10;
const MIN_TABLE_WIDTH: f32 = 646.;
const CELL_PADDING: f32 = 6.;
const SIZES: [u32; 4] = [12, 25, 50, 100];
const DATE_RANGES: [(&str, Option<i64>); 8] = [
    ("Todos", None),
    ("Última 1 hora", Some(3600)),
    ("Últimas 24 horas", Some(86400)),
    ("Últimos 7 dias", Some(7 * 86400)),
    ("Últimas 2 semanas", Some(14 * 86400)),
    ("Últimas 3 semanas", Some(21 * 86400)),
    ("Últimas 4 semanas", Some(28 * 86400)),
    ("Últimos 3 meses", Some(90 * 86400)),
];
const FUNNEL: Icon = Icon {
    name: "members-funnel",
    view: 24.,
    body: r#"<path d="M3 4h18l-7 8v6l-4 2v-8z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
const SORT: Icon = Icon {
    name: "members-sort",
    view: 24.,
    body: r#"<path d="M4 7h10M4 12h8M4 17h5m9-11v12m-3-3 3 3 3-3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
const CROWN: Icon = Icon {
    name: "members-crown",
    view: 24.,
    body: r#"<path d="M2 6l5 4 5-7 5 7 5-4-3 13H5z" fill="currentColor"/>"#,
};
const DOTS: Icon = Icon {
    name: "member-actions",
    view: 24.,
    body: r#"<circle cx="12" cy="5" r="1.5" fill="currentColor"/><circle cx="12" cy="12" r="1.5" fill="currentColor"/><circle cx="12" cy="19" r="1.5" fill="currentColor"/>"#,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pick {
    Sort,
    Joined,
    Created,
    Invite,
    Roles,
    Size,
    RowRoles(String),
    Actions(String),
}

impl Pick {
    fn key(&self) -> String {
        match self {
            Self::Sort => "members-sort",
            Self::Joined => "members-joined",
            Self::Created => "members-created",
            Self::Invite => "members-invite",
            Self::Roles => "members-roles",
            Self::Size => "members-page-size",
            Self::RowRoles(id) => return format!("member-roles-{id}"),
            Self::Actions(id) => return format!("member-actions-{id}"),
        }
        .to_owned()
    }
}

#[derive(Default)]
enum Phase {
    #[default]
    Loading,
    Indexing,
    Ready(MemberSearchResponse),
    Error,
}

pub struct MembersPage {
    guild: String,
    invite_permission: bool,
    request: u64,
    wake: Option<f64>,
    retries: u8,
    input: TextEdit,
    oldest: bool,
    joined: usize,
    created: usize,
    invite: Option<String>,
    invite_codes: BTreeSet<String>,
    roles: BTreeSet<String>,
    page: u32,
    size: u32,
    phase: Phase,
    menu: Option<Pick>,
    moderation: moderation::State,
    scene_now: Option<i64>,
}

impl Default for MembersPage {
    fn default() -> Self {
        Self {
            guild: String::new(),
            invite_permission: false,
            request: 0,
            wake: None,
            retries: 0,
            input: TextEdit::default(),
            oldest: false,
            joined: 0,
            created: 0,
            invite: None,
            invite_codes: BTreeSet::new(),
            roles: BTreeSet::new(),
            page: 1,
            size: 25,
            phase: Phase::Loading,
            menu: None,
            moderation: moderation::State::default(),
            scene_now: None,
        }
    }
}

impl MembersPage {
    fn reset(&mut self) {
        *self = Self {
            request: self.request.wrapping_add(1),
            ..Self::default()
        };
    }

    fn params(&self, now: i64) -> MemberSearchParams {
        let query = self.input.text.trim();
        let mut units = 0;
        let end = query
            .char_indices()
            .find_map(|(index, ch)| {
                units += ch.len_utf16();
                (units > MAX_QUERY_UTF16_UNITS).then_some(index)
            })
            .unwrap_or(query.len());
        MemberSearchParams {
            query: (!query.is_empty()).then(|| query[..end].to_owned()),
            limit: Some(self.size),
            offset: Some(self.page.saturating_sub(1).saturating_mul(self.size)),
            sort_by: Some("joinedAt".into()),
            sort_order: Some(if self.oldest { "asc" } else { "desc" }.into()),
            joined_at_gte: DATE_RANGES[self.joined].1.map(|ago| now - ago),
            user_created_at_gte: DATE_RANGES[self.created].1.map(|ago| now - ago),
            source_invite_code: if self.invite_permission {
                self.invite.iter().cloned().collect()
            } else {
                Vec::new()
            },
            role_ids: self.roles.iter().take(MAX_ROLE_FILTERS).cloned().collect(),
            ..MemberSearchParams::default()
        }
    }

    fn toggle_role(&mut self, id: &str) -> bool {
        self.roles.remove(id)
            || (self.roles.len() < MAX_ROLE_FILTERS && self.roles.insert(id.to_owned()))
    }

    fn result(&self) -> Option<&MemberSearchResponse> {
        if let Phase::Ready(answer) = &self.phase {
            Some(answer)
        } else {
            None
        }
    }

    fn pages(&self, total: u64) -> u32 {
        u32::try_from(total.div_ceil(u64::from(self.size)))
            .unwrap_or(u32::MAX)
            .max(1)
    }
}

impl State {
    pub fn open_members_page(&mut self, tx: &mut Tx) {
        let Some(community) = self
            .directory()
            .and_then(|d| self.home.community(d))
            .filter(|c| c.available && c.can_view_members_page)
        else {
            return;
        };
        let (guild, invites) = (community.id.clone(), community.can_view_invites);
        self.note_covered();
        self.home.open_members();
        self.members_page.reset();
        self.members_page.guild = guild;
        self.members_page.invite_permission = invites;
        self.favorites.close();
        self.search.close();
        self.follow_home(tx);
        self.refresh_members(1, tx);
    }

    pub fn reconcile_members_page(&mut self, tx: &mut Tx) {
        let access = self
            .home
            .members_open
            .then(|| {
                self.directory()
                    .and_then(|d| self.home.community(d))
                    .filter(|c| {
                        c.available && c.can_view_members_page && c.id == self.members_page.guild
                    })
                    .map(|c| c.can_view_invites)
            })
            .flatten();
        if !self.home.members_open || access.is_none() {
            self.home.members_open = false;
            if !self.members_page.guild.is_empty() {
                self.members_page.reset();
            }
        } else if let Some(invites) = access
            && invites != self.members_page.invite_permission
        {
            self.members_page.invite_permission = invites;
            self.members_page.invite = None;
            self.members_page.invite_codes.clear();
            self.members_page.menu = None;
            self.refresh_members(1, tx);
        }
    }

    fn refresh_members(&mut self, page: u32, tx: &mut Tx) {
        if !self.home.members_open {
            return;
        }
        self.members_page.page = page;
        self.members_page.menu = None;
        self.members_page.retries = 0;
        self.members_page.wake = None;
        self.send_members(false, tx);
    }

    fn send_members(&mut self, keep_rows: bool, tx: &mut Tx) {
        let page = &mut self.members_page;
        page.request = page.request.wrapping_add(1);
        if !keep_rows && !matches!(page.phase, Phase::Indexing) {
            page.phase = Phase::Loading;
        }
        tx.instant();
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.search_members(
                page.request,
                account.token.clone(),
                page.guild.clone(),
                page.params(Timestamp::now().as_second()),
            );
        }
    }

    fn edit_members_query(&mut self, tx: &mut Tx) {
        let page = &mut self.members_page;
        page.page = 1;
        page.retries = 0;
        page.phase = Phase::Loading;
        page.request = page.request.wrapping_add(1);
        let due = tx.clock() + 0.25;
        page.wake = Some(due);
        tx.wake_at(due);
    }

    pub fn poll_members(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(due) = self.members_page.wake else {
            return false;
        };
        if !self.home.members_open {
            return false;
        }
        if clock < due {
            tx.wake_at(due);
            return false;
        }
        self.members_page.wake = None;
        self.send_members(false, tx);
        true
    }

    pub fn receive_members(
        &mut self,
        request: u64,
        answer: Option<MemberSearchResponse>,
        tx: &mut Tx,
    ) {
        let p = &mut self.members_page;
        if !self.home.members_open || p.request != request {
            return;
        }
        match answer.filter(|answer| answer.guild_id == p.guild) {
            Some(answer) if answer.indexing && p.retries < 5 => {
                p.phase = Phase::Indexing;
                p.retries += 1;
                let due = tx.clock() + f64::from(p.retries) * 2.;
                p.wake = Some(due);
                tx.wake_at(due);
            }
            Some(answer) if !answer.indexing => {
                let last = p.pages(answer.total_result_count);
                if p.page > last {
                    self.refresh_members(last, tx);
                    return;
                }
                if p.invite_permission {
                    p.invite_codes.extend(
                        answer
                            .members
                            .iter()
                            .filter_map(|m| m.supplemental.source_invite_code.clone()),
                    );
                }
                p.phase = Phase::Ready(answer);
                self.show_avatars();
            }
            _ => p.phase = Phase::Error,
        }
        tx.instant();
    }
}

fn ink(content: impl Into<String>, font: TextStyle, color: Color) -> El {
    text(content.into())
        .font(font)
        .color(color)
        .truncate()
        .min_w(0.)
}

fn compact_text(k: &Kit) -> TextStyle {
    TextStyle {
        size: 13. * k.text_scale(),
        ..k.ty.ui_compact
    }
}

fn table_fill(k: &Kit) -> Color {
    if k.dark { k.c.layer_01 } else { k.c.layer_02 }
}

fn control_fill(k: &Kit) -> Color {
    if k.dark { k.c.layer_02 } else { k.c.layer_01 }
}

fn menu_trigger(s: &State, pick: Pick, button: El, k: &Kit) -> El {
    Menu::new(pick.key())
        .open(s.members_page.menu.as_ref() == Some(&pick))
        .trigger(
            button
                .key(pick.key())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let menu = &mut s.members_page.menu;
                    *menu = (menu.as_ref() != Some(&pick)).then(|| pick.clone());
                    s.members_page.moderation.roles_open = false;
                    if let Some(Pick::Actions(id)) = menu.clone() {
                        s.check_member_timeout(&id, tx);
                    }
                }),
        )
        .build_trigger(k)
}

fn button(label: &'static str, content: El, k: &Kit) -> El {
    row()
        .min_h(28.)
        .px(8.)
        .gap(6.)
        .items_center()
        .radius(6.)
        .fill(control_fill(k))
        .hover_fill(k.c.layer_03)
        .border(1., k.c.border_base)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .child(content)
}

fn toolbar(s: &State, width: f32, k: &Kit) -> El {
    let p = &s.members_page;
    let title = ink(
        "Membros recentes",
        TextStyle {
            weight: 600.,
            ..k.ty.body_medium
        },
        k.c.text_base,
    )
    .shrink_by(0.);
    let mut left = if width < 800. {
        col().gap(2.)
    } else {
        row().items_center().gap(8.)
    }
    .min_w(0.)
    .child(title);
    if let Some(answer) = p.result().filter(|r| r.total_result_count > 0) {
        let total = answer.total_result_count;
        let displayed = answer.members.len();
        let label = if total == 1 { "membro" } else { "membros" };
        left = left.child(ink(
            format!("Mostrando {displayed} de {total} {label} no total"),
            compact_text(k),
            k.c.text_muted,
        ));
    }
    let search = TextInput::new(&p.input)
        .label(SEARCH)
        .placeholder(SEARCH)
        .width(None)
        .height(44.)
        .text_style(k.ty.ui_compact)
        .leading_icon(&glyphs::MAGNIFYING_GLASS)
        .on_edit(|s: &mut State| &mut s.members_page.input)
        .on_change(State::edit_members_query)
        .on_submit(|s: &mut State, tx| s.refresh_members(1, tx))
        .build(k)
        .fill(control_fill(k))
        .border(1., k.c.border_base)
        .key("members-search");
    let sort = row()
        .gap(6.)
        .items_center()
        .child(icon(&SORT, 16.).color(k.c.text_muted))
        .child(ink("Ordenar", k.ty.ui_medium, k.c.text_base));
    let controls = row()
        .items_center()
        .gap(8.)
        .shrink_by(0.)
        .child(row().w((width - 110.).clamp(120., 224.)).child(search))
        .child(menu_trigger(
            s,
            Pick::Sort,
            button("Ordenar", sort, k).h(44.).px(12.),
            k,
        ));
    if width < 610. {
        col().gap(8.).child(left).child(controls)
    } else {
        row()
            .w_full()
            .items_center()
            .gap(12.)
            .child(left.grow(1.))
            .child(controls)
    }
}

struct Columns {
    name: f32,
    joined: f32,
    created: f32,
    invite: f32,
    roles: f32,
    actions: f32,
}

impl Columns {
    fn new(width: f32) -> Self {
        let extra = width - MIN_TABLE_WIDTH;
        Self {
            name: 140. + extra * 0.445,
            joined: 108. + extra * 0.08,
            created: 116. + extra * 0.08,
            invite: 124. + extra * 0.06,
            roles: 118. + extra * 0.21,
            actions: 40. + extra * 0.125,
        }
    }
}

fn cell(width: f32, content: El) -> El {
    row()
        .w(width)
        .shrink_by(0.)
        .px(CELL_PADDING)
        .items_center()
        .min_w(0.)
        .clip_x()
        .child(content)
}

fn header(s: &State, c: &Community, widths: &Columns, k: &Kit) -> El {
    let label = |name: &'static str| {
        ink(
            name,
            TextStyle {
                size: k.ty.small.size * 0.9,
                weight: 600.,
                ..k.ty.small
            },
            k.c.text_faint,
        )
    };
    let filter = |name, pick: Pick, active| {
        let color = if active {
            k.c.border_focus
        } else {
            k.c.text_muted
        };
        let content = row()
            .min_w(0.)
            .gap(4.)
            .items_center()
            .child(label(name))
            .child(
                icon(&FUNNEL, 13.)
                    .key(format!("{}-funnel", pick.key()))
                    .color(color)
                    .shrink_by(0.),
            );
        menu_trigger(
            s,
            pick,
            row()
                .min_h(26.)
                .min_w(0.)
                .radius(4.)
                .hover_fill(k.c.layer_02)
                .items_center()
                .role("button")
                .label(format!("Filtrar: {name}"))
                .focusable(true)
                .focus_ring(2., 0., k.c.border_focus)
                .child(content),
            k,
        )
    };
    let p = &s.members_page;
    row()
        .w_full()
        .h(29.)
        .shrink_by(0.)
        .items_center()
        .key("members-table-header")
        .border_sides([0., 0., 1., 0.], k.c.border_muted)
        .child(cell(widths.name, label("Nome")))
        .child(cell(
            widths.joined,
            filter("Membro desde", Pick::Joined, p.joined != 0),
        ))
        .child(cell(
            widths.created,
            filter("Entrou no Fluxer", Pick::Created, p.created != 0),
        ))
        .child(cell(
            widths.invite,
            if c.can_view_invites {
                filter(JOIN_METHOD, Pick::Invite, p.invite.is_some())
            } else {
                label(JOIN_METHOD)
            },
        ))
        .child(cell(
            widths.roles,
            filter("Cargos", Pick::Roles, !p.roles.is_empty()),
        ))
        .child(row().w(widths.actions).shrink_by(0.).label("Ações"))
}

fn role_color(role: &Role, k: &Kit) -> Color {
    match role.color {
        1..=0xff_ffff => Color::srgb(role.color as u32),
        _ => k.c.text_faint,
    }
}

fn dot(role: &Role, k: &Kit) -> El {
    row()
        .size(9., 9.)
        .radius(4.5)
        .shrink_by(0.)
        .fill(role_color(role, k))
}

fn member_roles<'a>(
    community: &'a Community,
    member: &SearchableMember,
) -> impl Iterator<Item = &'a Role> {
    let ids = &member.role_ids;
    community.roles.iter().filter(move |r| ids.contains(&r.id))
}

fn display_name(member: &SearchableMember) -> &str {
    member
        .nickname
        .as_deref()
        .filter(|name| !name.is_empty())
        .or(member
            .global_name
            .as_deref()
            .filter(|name| !name.is_empty()))
        .unwrap_or(&member.username)
}

fn member_asset(s: &State, id: &str) -> Option<Asset> {
    if let Session::SignedIn { account, .. } = &s.session
        && account.user.id == id
    {
        return avatars::account_asset(&account.user);
    }
    let directory = s.directory()?;
    directory
        .relationships
        .iter()
        .map(|r| &r.user)
        .chain(directory.direct.iter().flat_map(|c| &c.people))
        .find_map(|p| (p.id == id).then(|| avatars::person_asset(p)).flatten())
}

pub fn assets(s: &State) -> impl Iterator<Item = Asset> {
    s.members_page
        .result()
        .into_iter()
        .flat_map(|answer| &answer.members)
        .filter_map(|member| member_asset(s, &member.user_id))
}

fn seed(s: &State, c: &Community, member: &SearchableMember) -> ProfileSeed {
    ProfileSeed {
        user_id: member.user_id.clone(),
        community: Some(c.id.clone()),
        name: display_name(member).into(),
        username: Some(member.username.clone()),
        avatar: member_asset(s, &member.user_id),
        status: None,
        color: member_roles(c, member).next().map_or(0, |r| r.color),
        focus_return: Some(format!("member-{}", member.user_id)),
    }
}

fn relative_date(seconds: i64, now: i64) -> String {
    if Timestamp::from_second(seconds).is_err() {
        return "—".into();
    }
    let elapsed = now.saturating_sub(seconds).max(0);
    let days = elapsed / 86_400;
    match days {
        365..=729 => "ano passado".into(),
        730.. => format!("há {} anos", days / 365),
        30..=59 => "mês passado".into(),
        60..=364 => format!("há {} meses", days / 30),
        7..=13 => "semana passada".into(),
        14..=29 => format!("há {} semanas", days / 7),
        1 => "ontem".into(),
        2 => "anteontem".into(),
        3..=6 => format!("há {days} dias"),
        _ => match elapsed / 60 {
            0..=1 => "há 1 minuto".into(),
            2..=59 => format!("há {} minutos", elapsed / 60),
            60..=119 => "há 1 hora".into(),
            _ => format!("há {} horas", elapsed / 3600),
        },
    }
}

fn account_date(id: &str, now: i64) -> String {
    id.parse::<u64>().ok().map_or_else(
        || "—".into(),
        |id| relative_date(((id >> 22) / 1000) as i64 + 1_420_070_400, now),
    )
}

fn join_source(member: &SearchableMember) -> String {
    match member.supplemental.join_source_type {
        Some(0) => "Criador da comunidade",
        Some(1) => {
            return member
                .supplemental
                .source_invite_code
                .as_ref()
                .map_or_else(|| "Convite".into(), |code| format!("Convite ({code})"));
        }
        Some(2) => "URL personalizada",
        Some(3) => "Convite de bot",
        Some(4) => "Administrador da plataforma",
        Some(6) => "Explorar",
        _ => "—",
    }
    .into()
}

fn pill(content: El, k: &Kit) -> El {
    row()
        .min_w(0.)
        .min_h(22.)
        .px(8.)
        .gap(4.)
        .items_center()
        .radius(8.)
        .fill(k.c.page)
        .child(content)
}

fn role_badge_fill(role: &Role, k: &Kit) -> Color {
    if !(1..=0xff_ffff).contains(&role.color) {
        return k.c.page;
    }
    let bg = table_fill(k).premul_srgb(1.);
    let fg = role_color(role, k).premul_srgb(1.);
    let channel = |i: usize| ((0.8 * bg[i] + 0.2 * fg[i]) * 255.).round() as u8;
    Color::srgb_u8(channel(0), channel(1), channel(2))
}

fn member_tag(member: &SearchableMember) -> String {
    if member.discriminator.is_empty() {
        format!("@{}", member.username)
    } else {
        format!("{}#{}", member.username, member.discriminator)
    }
}

fn member_row(
    s: &State,
    c: &Community,
    member: &SearchableMember,
    widths: &Columns,
    k: &Kit,
    now: i64,
    last: bool,
) -> El {
    let profile = seed(s, c, member);
    let name_color = match profile.color {
        1..=0xff_ffff => Color::srgb(profile.color as u32),
        _ => k.c.text_base,
    };
    let mut name = row().items_center().min_w(0.).gap(4.).child(ink(
        profile.name.clone(),
        k.ty.ui_medium,
        name_color,
    ));
    if member.user_id == c.owner {
        name = name.child(
            icon(&CROWN, 12.)
                .color(Color::srgb(0xdba640))
                .shrink_by(0.)
                .label("Dono da comunidade")
                .key("members-owner"),
        );
    }
    if moderation::timed_out(c, &member.user_id) {
        name = name.child(
            ink("Suspenso temporariamente", k.ty.small, k.c.danger.fg)
                .key(format!("member-timeout-{}", member.user_id)),
        );
    }
    let tag = member_tag(member);
    let name_cell =
        row()
            .w_full()
            .gap(8.)
            .min_w(0.)
            .items_center()
            .child(avatars::member_face(
                s,
                profile.avatar.clone(),
                &member.user_id,
                32.,
            ))
            .child(col().min_w(0.).shrink().child(name).child(ink(
                tag,
                k.ty.small,
                k.c.text_faint,
            )));
    let mut role_cell = row().w_full().gap(4.).items_center().min_w(0.);
    let mut roles = member_roles(c, member);
    if let Some(role) = roles.next() {
        let label = row()
            .gap(6.)
            .min_w(0.)
            .items_center()
            .child(dot(role, k))
            .child(ink(role.name.clone(), k.ty.small, k.c.text_base));
        role_cell = role_cell.child(
            pill(label, k)
                .radius(4.)
                .fill(role_badge_fill(role, k))
                .key(format!("member-top-role-{}", member.user_id)),
        );
        let extra = roles.count();
        if extra > 0 {
            role_cell = role_cell.child(
                menu_trigger(
                    s,
                    Pick::RowRoles(member.user_id.clone()),
                    pill(
                        text(format!("+{extra}"))
                            .font(k.ty.small)
                            .color(k.c.text_base),
                        k,
                    )
                    .px(6.)
                    .radius(4.)
                    .hover_fill(k.c.layer_03)
                    .role("button")
                    .label("Ver todos os cargos")
                    .focusable(true)
                    .focus_ring(2., 0., k.c.border_focus),
                    k,
                )
                .shrink_by(0.),
            );
        }
    }
    let join = if c.can_view_invites {
        join_source(member)
    } else {
        "—".into()
    };
    let join = if join == "—" {
        ink(join, k.ty.ui, k.c.text_muted)
    } else {
        pill(ink(join.clone(), k.ty.small_medium, k.c.text_muted), k)
            .max_w(widths.invite - 2. * CELL_PADDING)
            .label(join)
    };
    let actions = row()
        .size(28., 28.)
        .radius(14.)
        .center()
        .fill(k.c.page)
        .hover_fill(k.c.layer_03)
        .role("button")
        .label("Ações do membro")
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .child(icon(&DOTS, 16.).color(k.c.text_muted));
    row()
        .key(format!("member-{}", member.user_id))
        .w_full()
        .min_h(49.)
        .py(6.)
        .shrink_by(0.)
        .items_center()
        .border_sides([0., 0., if last { 0. } else { 1. }, 0.], k.c.border_muted)
        .hover_fill(k.c.surface_hover)
        .role("button")
        .label(format!("Ver perfil de {}", profile.name))
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .on_press(move |s: &mut State, _: &mut Tx| s.open_profile(profile.clone()))
        .child(cell(widths.name, name_cell))
        .child(cell(
            widths.joined,
            ink(
                relative_date(member.joined_at, now),
                compact_text(k),
                k.c.text_muted,
            ),
        ))
        .child(cell(
            widths.created,
            ink(
                account_date(&member.user_id, now),
                compact_text(k),
                k.c.text_muted,
            ),
        ))
        .child(cell(widths.invite, join))
        .child(cell(widths.roles, role_cell))
        .child(
            row()
                .w(widths.actions)
                .shrink_by(0.)
                .center()
                .child(menu_trigger(
                    s,
                    Pick::Actions(member.user_id.clone()),
                    actions,
                    k,
                )),
        )
}

fn footer(s: &State, total: u64, k: &Kit) -> El {
    let p = &s.members_page;
    let size = row()
        .w_full()
        .items_center()
        .child(ink(p.size.to_string(), k.ty.ui_compact, k.c.text_base))
        .child(row().grow(1.))
        .child(icon(&glyphs::CARET_DOWN, 12.).color(k.c.text_muted));
    let mut bar = row()
        .key("members-footer")
        .w_full()
        .min_h(69.)
        .px(14.)
        .gap(8.)
        .items_center()
        .shrink_by(0.)
        .border_sides([1., 0., 0., 0.], k.c.border_muted)
        .child(ink("Linhas por página", compact_text(k), k.c.text_muted))
        .child(menu_trigger(
            s,
            Pick::Size,
            button("Linhas por página", size, k).w(88.).h(44.).px(16.),
            k,
        ))
        .child(row().grow(1.));
    let pages = p.pages(total);
    if pages > 1 {
        let arrow = |key: &'static str, label, glyph, page: Option<u32>| {
            IconButton::from_el(ink(glyph, k.ty.body_medium, k.c.text_muted))
                .size_px(28., 28.)
                .variant(IconButtonVariant::Ghost)
                .label(label)
                .disabled(page.is_none())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Some(page) = page {
                        s.refresh_members(page, tx);
                    }
                })
                .build(k)
                .key(key)
        };
        bar = bar
            .child(arrow(
                "members-prev",
                "Página anterior",
                "‹",
                (p.page > 1).then(|| p.page - 1),
            ))
            .child(ink(
                format!("{} / {pages}", p.page),
                k.ty.ui_compact,
                k.c.text_muted,
            ))
            .child(arrow(
                "members-next",
                "Próxima página",
                "›",
                (p.page < pages).then(|| p.page + 1),
            ));
    }
    bar
}

pub fn view(s: &State, community: &Community, width: f32, k: &Kit, _cx: &mut Cx<State>) -> El {
    let padding = if width < 460. { 12. } else { 20. };
    let table_width = (width - 2. * padding - 2.).max(MIN_TABLE_WIDTH);
    let widths = Columns::new(table_width);
    let p = &s.members_page;
    let now = p.scene_now.unwrap_or_else(|| Timestamp::now().as_second());
    let mut table = col()
        .w(table_width)
        .h_full()
        .shrink_by(0.)
        .child(header(s, community, &widths, k));
    if matches!(p.phase, Phase::Loading | Phase::Indexing) {
        table = table.child(
            row()
                .w(width - 2. * padding - 2.)
                .h(2.)
                .shrink_by(0.)
                .key("members-progress")
                .label("Carregando membros")
                .fill(k.c.bg_accent),
        );
    }
    let note = match &p.phase {
        Phase::Error => Some("Algo deu errado ao carregar os membros. Tente novamente mais tarde."),
        Phase::Ready(answer) if answer.members.is_empty() => {
            Some("Ninguém corresponde a essa busca.")
        }
        _ => None,
    };
    if let Some(note) = note {
        table = table.child(
            row()
                .key("members-table-viewport")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .padding(18.)
                .items_center()
                .justify_center()
                .child(text(note).font(k.ty.body).color(k.c.text_muted)),
        );
    } else if let Some(answer) = p.result() {
        table = table.child(
            col()
                .key(format!("members-body-{}", p.request))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .children(answer.members.iter().enumerate().map(|(i, member)| {
                    member_row(
                        s,
                        community,
                        member,
                        &widths,
                        k,
                        now,
                        i + 1 == answer.members.len(),
                    )
                })),
        );
    }
    let mut card = col()
        .key("members-table")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_rounded(8.)
        .fill(table_fill(k))
        .border(1., k.c.border_muted)
        .child(
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .min_w(0.)
                .scroll_x()
                .child(table),
        );
    if let Some(answer) = p.result().filter(|r| r.total_result_count > 0) {
        card = card.child(footer(s, answer.total_result_count, k));
    }
    col()
        .key("members-page")
        .w_full()
        .h_full()
        .px(padding)
        .py(16.)
        .gap(12.)
        .child(toolbar(s, width, k))
        .child(card)
}

pub fn overlay(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if !s.home.members_open {
        return;
    }
    let p = &s.members_page;
    let Some(c) = s.directory().and_then(|d| s.home.community(d)) else {
        return;
    };
    moderation::overlay(s, k, layer);
    let Some(pick) = &p.menu else {
        return;
    };
    let mut menu = Menu::new(pick.key()).open(true).on_close(|s: &mut State| {
        s.members_page.menu = None;
        s.members_page.moderation.roles_open = false;
    });
    match pick {
        Pick::Sort => {
            for (oldest, label) in [
                (false, "Mais recentes primeiro"),
                (true, "Mais antigos primeiro"),
            ] {
                menu = menu.item(
                    MenuItem::new(label)
                        .key(if oldest {
                            "members-oldest"
                        } else {
                            "members-newest"
                        })
                        .radio(p.oldest == oldest)
                        .on_select_tx(move |s: &mut State, tx| {
                            s.members_page.oldest = oldest;
                            s.refresh_members(1, tx);
                        }),
                );
            }
        }
        Pick::Joined | Pick::Created => {
            let joined = *pick == Pick::Joined;
            let selected = if joined { p.joined } else { p.created };
            for (i, &(label, _)) in DATE_RANGES.iter().enumerate() {
                menu = menu.item(
                    MenuItem::new(label)
                        .key(format!("members-date-{i}"))
                        .radio(selected == i)
                        .on_select_tx(move |s: &mut State, tx| {
                            if joined {
                                s.members_page.joined = i;
                            } else {
                                s.members_page.created = i;
                            }
                            s.refresh_members(1, tx);
                        }),
                );
            }
        }
        Pick::Invite if c.can_view_invites => {
            for code in std::iter::once(None).chain(p.invite_codes.iter().cloned().map(Some)) {
                let label = code.as_deref().unwrap_or("Todos");
                menu = menu.item(
                    MenuItem::new(label)
                        .key(format!("members-invite-{label}"))
                        .radio(p.invite == code)
                        .on_select_tx(move |s: &mut State, tx| {
                            s.members_page.invite = code.clone();
                            s.refresh_members(1, tx);
                        }),
                );
            }
        }
        Pick::Invite => return,
        Pick::Roles => {
            menu = menu.item(
                MenuItem::new("Limpar tudo")
                    .key("members-clear-roles")
                    .on_select_tx(|s: &mut State, tx| {
                        s.members_page.roles.clear();
                        s.refresh_members(1, tx);
                    }),
            );
            for role in &c.roles {
                let id = role.id.clone();
                let selected = p.roles.contains(&id);
                menu = menu.item(
                    MenuItem::new(role.name.clone())
                        .lead(dot(role, k))
                        .key(format!("members-role-{id}"))
                        .checked(selected)
                        .aria_disabled(!selected && p.roles.len() >= MAX_ROLE_FILTERS)
                        .on_select_tx(move |s: &mut State, tx| {
                            if s.members_page.toggle_role(&id) {
                                s.refresh_members(1, tx);
                            }
                        }),
                );
            }
        }
        Pick::Size => {
            for size in SIZES {
                menu = menu.item(
                    MenuItem::new(size.to_string())
                        .key(format!("members-size-{size}"))
                        .radio(p.size == size)
                        .on_select_tx(move |s: &mut State, tx| {
                            s.members_page.size = size;
                            s.refresh_members(1, tx);
                        }),
                );
            }
        }
        Pick::RowRoles(id) | Pick::Actions(id) => {
            let Some(member) = p
                .result()
                .and_then(|a| a.members.iter().find(|m| m.user_id == *id))
            else {
                return;
            };
            if matches!(pick, Pick::RowRoles(_)) {
                for role in member_roles(c, member) {
                    menu = menu.item(MenuItem::new(role.name.clone()).lead(dot(role, k)));
                }
            } else {
                menu = moderation::action_menu(menu, k);
                let profile = seed(s, c, member);
                let id = id.clone();
                menu = menu.item(
                    moderation::action_item("Ver perfil", &glyphs::USER, false, false, k)
                        .key("members-action-profile")
                        .on_select(move |s: &mut State| s.open_profile(profile.clone())),
                );
                menu = moderation::menu(s, c, member, menu, k).separator().item(
                    moderation::action_item(
                        "Copiar ID de usuário",
                        &glyphs::SNOWFLAKE,
                        false,
                        false,
                        k,
                    )
                    .key("members-action-copy")
                    .on_select_tx(move |_: &mut State, tx| tx.copy(id.clone())),
                );
            }
        }
    }
    menu.build_overlay(k, layer);
}

pub fn sample(s: &mut State) {
    let Session::SignedIn {
        link: crate::session::Link::Live(directory),
        ..
    } = &mut s.session
    else {
        return;
    };
    let c = &mut directory.communities[0];
    c.name = "Estúdio Aurora".into();
    c.icon.clear();
    c.channels.retain(|channel| channel.kind != 2);
    c.owner = "1".into();
    c.can_view_members_page = true;
    c.can_view_invites = true;
    c.can_change_nickname = true;
    c.can_manage_nicknames = true;
    c.can_manage_roles = true;
    c.can_moderate_members = true;
    c.can_kick_members = true;
    c.can_ban_members = true;
    c.account_roles = vec!["90".into(), "91".into(), "92".into()];
    c.roles = [
        ("90", "Direção", 0xc084fc, 3),
        ("91", "Design", 0x56abe9, 2),
        ("92", "Equipe", 0x6cad80, 1),
    ]
    .into_iter()
    .map(|(id, name, color, position)| Role {
        id: id.into(),
        name: name.into(),
        color,
        position,
        permissions: if id == "90" { 8 } else { 0 },
        managed: false,
    })
    .collect();
    let examples: [(_, _, _, _, _, &[&str]); 8] = [
        ("1", "marina", "Marina Costa", 0, None, &["90", "91", "92"]),
        ("2", "bia", "Bia Nunes", 1, Some("aurora"), &["91", "92"]),
        (
            "1421182918656000000",
            "rafa",
            "Rafa Lima",
            2,
            Some("estudio"),
            &["91"],
        ),
        (
            "1445580079104000000",
            "caio",
            "Caio Alves",
            6,
            None,
            &["92"],
        ),
        (
            "1402909792665600000",
            "luma",
            "Luma Santos",
            1,
            Some("design"),
            &["91"],
        ),
        ("1428793063833600000", "atlas", "Atlas", 3, None, &["92"]),
        ("1465387622400000000", "davi", "Davi Rocha", 4, None, &[]),
        (
            "1399485839360000000",
            "iris",
            "Íris Moura",
            1,
            None,
            &["92"],
        ),
    ];
    let guild = c.id.clone();
    let members: Vec<_> = examples
        .into_iter()
        .enumerate()
        .map(
            |(i, (id, username, name, source, code, roles))| SearchableMember {
                id: format!("{guild}_{id}"),
                guild_id: guild.clone(),
                user_id: id.into(),
                username: username.into(),
                discriminator: "0000".into(),
                global_name: Some(name.into()),
                nickname: None,
                role_ids: roles.iter().map(|id| (*id).into()).collect(),
                joined_at: 1_791_904_000 - i as i64 * 123_456,
                supplemental: fluxer_red_net::MemberSupplemental {
                    join_source_type: Some(source),
                    source_invite_code: code.map(str::to_owned),
                    inviter_id: code.map(|_| "1".into()),
                },
                is_bot: source == 3,
            },
        )
        .collect();
    s.home.go_to(Some(guild.clone()));
    s.home.open_members();
    s.members_page = MembersPage {
        guild: guild.clone(),
        invite_permission: true,
        scene_now: Some(1_798_502_400),
        invite_codes: members
            .iter()
            .filter_map(|m| m.supplemental.source_invite_code.clone())
            .collect(),
        phase: Phase::Ready(MemberSearchResponse {
            guild_id: guild,
            page_result_count: members.len() as u64,
            total_result_count: members.len() as u64,
            members,
            indexing: false,
        }),
        ..MembersPage::default()
    };
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    pub(super) fn scene() -> Runtime<State> {
        scene_at((1280., 720.))
    }

    fn scene_at(size: (f32, f32)) -> Runtime<State> {
        let mut s = State::new();
        let scene = crate::app::spec()
            .scenes
            .iter()
            .find(|(name, _)| *name == "members")
            .unwrap()
            .1;
        scene(&mut s);
        let mut rt = Runtime::new(s, crate::app::view, size, Env::new(true, 1.));
        rt.frame(0.);
        rt
    }

    #[test]
    fn members_table_keeps_controls_inside_their_columns_at_capture_width() {
        let rt = scene_at((1080., 720.));
        let rect = |key: &str| {
            let ([x, _, width, _], _) = rt.presented(key).unwrap();
            (x, x + width)
        };
        let (left, right) = rect("members-table");
        let widths = Columns::new((right - left - 2.).max(MIN_TABLE_WIDTH));
        let roles_end = rect("members-table-header").0
            + widths.name
            + widths.joined
            + widths.created
            + widths.invite
            + widths.roles;
        let (_, badge_right) = rect("member-roles-1");
        assert!(badge_right <= roles_end - CELL_PADDING);
        let (_, actions_right) = rect("member-actions-1");
        assert!(right - actions_right >= 6.);
        for (key, width) in [
            ("members-joined", widths.joined),
            ("members-created", widths.created),
            ("members-invite", widths.invite),
        ] {
            let (filter_left, _) = rect(key);
            let (_, funnel_right) = rect(&format!("{key}-funnel"));
            assert!(funnel_right <= filter_left + width - CELL_PADDING * 2.);
        }
    }

    #[test]
    fn a_long_role_name_leaves_room_for_the_overflow_menu() {
        for size in [(1080., 720.), (1440., 900.)] {
            let mut rt = scene_at(size);
            rt.update(|s, _| {
                let Session::SignedIn {
                    link: crate::session::Link::Live(d),
                    ..
                } = &mut s.session
                else {
                    unreachable!();
                };
                d.communities[0].roles[0].name = "Direção de arte e desenvolvimento".into();
            });
            rt.frame(0.);
            let ([x, _, width, _], _) = rt.presented("member-roles-1").unwrap();
            assert!(x + width <= size.0 - 20.);
            click(&mut rt, "member-roles-1");
            assert_eq!(rt.state.members_page.menu, Some(Pick::RowRoles("1".into())));
        }
    }

    pub(super) fn click(rt: &mut Runtime<State>, name: &str) {
        let (x, y) = rt
            .find(name)
            .unwrap_or_else(|| panic!("{name} is not drawn"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..8 {
            rt.frame(1. / 60.);
        }
    }

    #[test]
    fn relative_dates_match_the_official_pt_br_labels() {
        let now = 1_798_502_400;
        let day = 86_400;
        for (ago, label) in [
            (0, "há 1 minuto"),
            (120, "há 2 minutos"),
            (3600, "há 1 hora"),
            (7200, "há 2 horas"),
            (day, "ontem"),
            (day * 3, "há 3 dias"),
            (day * 7, "semana passada"),
            (day * 30, "mês passado"),
            (day * 60, "há 2 meses"),
            (day * 365, "ano passado"),
        ] {
            assert_eq!(relative_date(now - ago, now), label);
        }
        assert_eq!(relative_date(i64::MIN, now), "—");
        assert_eq!(account_date("not-a-snowflake", now), "—");
        assert_eq!(account_date("1", now), "há 12 anos");
        assert_eq!(account_date("1465387622400000000", now), "há 11 meses");
    }

    #[test]
    fn scene_has_an_empty_role_cell_for_davi_and_a_working_inbox() {
        let mut rt = scene();
        assert!(rt.find("member-1465387622400000000").is_some());
        assert!(rt.find("member-top-role-1465387622400000000").is_none());
        assert!(rt.find("member-top-role-1").is_some());
        click(&mut rt, "favorites-button");
        assert!(rt.state.favorites.open);
        assert!(rt.state.home.members_open);
    }

    #[test]
    fn members_button_requires_permissions_and_routes_away_from_chat() {
        let mut rt = scene();
        assert!(rt.find("members-page").is_some());
        assert!(rt.find("people").is_none());
        assert!(rt.find("search-button").is_none());
        click(&mut rt, "channel-102");
        assert!(!rt.state.home.members_open);
        click(&mut rt, "community-11");
        assert!(rt.find("community-members").is_none());
        click(&mut rt, "community-10");
        assert!(rt.find("community-members").is_some());
        click(&mut rt, "community-members");
        assert!(rt.state.home.members_open);
        assert!(rt.find("members-progress").is_some());
        rt.update(|s, tx| {
            let Session::SignedIn {
                link: crate::session::Link::Live(d),
                ..
            } = &mut s.session
            else {
                unreachable!();
            };
            d.communities[0].can_view_members_page = false;
            s.follow_home(tx);
        });
        rt.frame(0.);
        assert!(!rt.state.home.members_open);
        assert!(rt.find("community-members").is_none());
    }

    #[test]
    fn search_params_cap_utf16_query_length_and_role_count() {
        let mut page = MembersPage::default();
        assert_eq!(page.params(0).query, None);
        assert!(page.params(0).role_ids.is_empty());

        page.roles = (10..=20).map(|id| id.to_string()).collect();
        let exact = "é".repeat(98) + "😀";
        page.input.text = format!("  {exact}z  ");
        let params = page.params(0);
        assert_eq!(params.query.as_deref(), Some(exact.as_str()));
        assert_eq!(
            params.role_ids,
            (10..20).map(|id| id.to_string()).collect::<Vec<_>>()
        );

        let prefix = "a".repeat(99);
        page.input.text = format!("{prefix}😀z");
        assert_eq!(page.params(0).query.as_deref(), Some(prefix.as_str()));
    }

    #[test]
    fn role_filter_rejects_an_eleventh_role_but_allows_removal() {
        let mut page = MembersPage::default();
        for id in 10..20 {
            assert!(page.toggle_role(&id.to_string()));
        }
        assert!(!page.toggle_role("20"));
        assert!(!page.roles.contains("20"));
        assert!(page.toggle_role("10"));
        assert!(page.toggle_role("20"));
        assert_eq!(page.roles.len(), 10);
    }

    #[test]
    fn query_and_filters_refresh_and_ignore_stale_answers() {
        let mut rt = scene();
        let old = rt.state.members_page.request;
        click(&mut rt, "members-search");
        rt.paste(" bia ");
        rt.frame(0.);
        assert_eq!(
            rt.state.members_page.params(100000).query.as_deref(),
            Some("bia")
        );
        assert!(rt.state.members_page.request > old);
        rt.update(|s, tx| s.receive_members(old, None, tx));
        assert!(matches!(rt.state.members_page.phase, Phase::Loading));

        click(&mut rt, "members-sort");
        click(&mut rt, "members-oldest");
        assert!(rt.state.members_page.menu.is_none());
        assert_eq!(
            rt.state.members_page.params(100000).sort_order.as_deref(),
            Some("asc")
        );
        click(&mut rt, "members-joined");
        assert_eq!(
            rt.state.members_page.menu,
            Some(Pick::Joined),
            "trigger: {:?}; viewport: {:?}",
            rt.presented("members-joined"),
            rt.presented("members-table-viewport")
        );
        click(&mut rt, "members-date-1");
        assert_eq!(
            rt.state.members_page.params(100000).joined_at_gte,
            Some(96400)
        );
        click(&mut rt, "members-created");
        click(&mut rt, "members-date-2");
        assert_eq!(
            rt.state.members_page.params(100000).user_created_at_gte,
            Some(13600)
        );
        click(&mut rt, "members-invite");
        click(&mut rt, "members-invite-aurora");
        assert_eq!(
            rt.state.members_page.params(100000).source_invite_code,
            ["aurora"]
        );
        click(&mut rt, "members-roles");
        click(&mut rt, "members-role-90");
        assert_eq!(rt.state.members_page.params(100000).role_ids, ["90"]);
    }

    #[test]
    fn results_page_size_and_profiles_work() {
        let mut rt = scene();
        click(&mut rt, "member-1");
        assert_eq!(rt.state.profile.as_ref().unwrap().user_id(), "1");
        let mut rt = scene();
        click(&mut rt, "member-actions-2");
        assert!(rt.find("members-action-copy").is_some());
        click(&mut rt, "members-action-profile");
        assert_eq!(rt.state.profile.as_ref().unwrap().user_id(), "2");

        let mut rt = scene();
        let mut result = rt.state.members_page.result().unwrap().clone();
        result.total_result_count = 60;
        rt.update(|s, tx| s.receive_members(s.members_page.request, Some(result.clone()), tx));
        rt.frame(0.);
        click(&mut rt, "members-next");
        assert_eq!(rt.state.members_page.params(0).offset, Some(25));
        rt.update(|s, tx| s.receive_members(s.members_page.request, Some(result.clone()), tx));
        rt.frame(0.);
        click(&mut rt, "members-page-size");
        click(&mut rt, "members-size-12");
        assert_eq!(rt.state.members_page.params(0).offset, Some(0));
        assert_eq!(rt.state.members_page.params(0).limit, Some(12));
    }

    #[test]
    fn member_moderation_scene_supports_timeout_and_removal() {
        let mut rt = scene();
        click(&mut rt, "member-actions-2");
        for action in ["nick", "roles", "timeout", "kick", "ban", "copy"] {
            assert!(
                rt.find(&format!("members-action-{action}")).is_some(),
                "{action}"
            );
        }
        click(&mut rt, "members-action-timeout");
        click(&mut rt, "members-moderation-submit");
        assert!(rt.find("member-timeout-2").is_some());
        click(&mut rt, "member-actions-2");
        assert!(rt.find("members-action-timeout").is_none());
        click(&mut rt, "members-action-remove-timeout");
        click(&mut rt, "members-moderation-submit");
        assert!(rt.find("member-timeout-2").is_none());
    }

    #[test]
    fn invite_revocation_and_indexing_empty_and_error_responses() {
        let mut rt = scene();
        let empty = MemberSearchResponse {
            guild_id: rt.state.members_page.guild.clone(),
            members: vec![],
            page_result_count: 0,
            total_result_count: 0,
            indexing: false,
        };
        rt.update(|s, tx| {
            let Session::SignedIn {
                link: crate::session::Link::Live(d),
                ..
            } = &mut s.session
            else {
                unreachable!();
            };
            d.communities[0].can_view_invites = false;
            s.follow_home(tx);
            s.receive_members(
                s.members_page.request,
                Some(MemberSearchResponse {
                    indexing: true,
                    ..empty.clone()
                }),
                tx,
            );
        });
        rt.frame(0.);
        assert!(rt.find("members-invite").is_none());
        assert!(rt.find("members-progress").is_some());
        assert!(rt.state.members_page.wake.is_some());
        rt.update(|s, tx| s.receive_members(s.members_page.request, Some(empty.clone()), tx));
        assert!(rt.state.members_page.result().unwrap().members.is_empty());
        rt.update(|s, tx| s.receive_members(s.members_page.request, None, tx));
        assert!(matches!(rt.state.members_page.phase, Phase::Error));
    }
}
