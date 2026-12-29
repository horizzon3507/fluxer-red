use std::cmp::Ordering;
use std::sync::Arc;

use fluxer_red_net::NetError;
use rune::{Color, Icon, Span, el, icon, rich};
use rune_kit::{
    Button, ButtonMetrics, ButtonSkin, ButtonVariant, ControlSize, Dialog, DialogMetrics,
    MenuCheckPlacement, MenuEntry, Placement, RadioGroup, RadioItem, RadioLook, Select,
    SelectAppearance, SelectOption, SelectState, TextArea,
};

use super::{
    Community, El, Kit, Menu, MenuItem, Phase, Role, SearchableMember, Session, TextEdit,
    Timestamp, Tx, col, dot, row, text,
};
use crate::{app::State as App, glyphs, service::MemberModeration};

const ADMINISTRATOR: u64 = 8;
const MODERATION_ACCENT: u32 = 0x4641d9;
const ACTION_MENU_WIDTH: f32 = 236.;
const ROLES_MENU_WIDTH: f32 = 204.;
const DAY: u64 = 86400;
const TIMEOUTS: &[(&str, u64)] = &[
    ("60 segundos", 60),
    ("5 minutos", 300),
    ("10 minutos", 600),
    ("1 hora", 3600),
    ("1 dia", DAY),
    ("1 semana", 7 * DAY),
];
const BANS: &[(&str, u64)] = &[
    ("Permanente", 0),
    ("1 hora", 3600),
    ("12 horas", 43200),
    ("1 dia", DAY),
    ("3 dias", 3 * DAY),
    ("5 dias", 5 * DAY),
    ("1 semana", 7 * DAY),
    ("2 semanas", 14 * DAY),
    ("1 mês", 30 * DAY),
    ("Personalizado...", u64::MAX),
];
const HISTORY: &[(&str, u64)] = &[
    ("Não excluir nenhuma", 0),
    ("Última hora", 3600),
    ("Últimas 6 horas", 21600),
    ("Últimas 12 horas", 43200),
    ("Últimas 24 horas", DAY),
    ("Últimos 3 dias", 3 * DAY),
    ("Últimos 7 dias", 7 * DAY),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Nickname,
    Timeout,
    RemoveTimeout,
    Kick,
    Ban,
    Roles,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) roles_open: bool,
    form: Option<Form>,
    lookup: Option<(Arc<()>, String)>,
}

struct Form {
    action: Action,
    user: String,
    tag: String,
    placeholder: String,
    nickname: TextEdit,
    reason: TextEdit,
    custom: TextEdit,
    duration: u64,
    delete_seconds: u64,
    select: SelectState,
    pending: Option<(Arc<()>, MemberModeration)>,
    error: Option<&'static str>,
}

impl Form {
    fn new(action: Action, member: &SearchableMember) -> Self {
        Self {
            action,
            user: member.user_id.clone(),
            tag: super::member_tag(member),
            placeholder: member
                .global_name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| member.username.clone()),
            nickname: TextEdit::new(member.nickname.as_deref().unwrap_or_default()),
            reason: TextEdit::default(),
            custom: TextEdit::new("60"),
            duration: if action == Action::Timeout { 3600 } else { 0 },
            delete_seconds: DAY,
            select: SelectState::default(),
            pending: None,
            error: None,
        }
    }

    fn command(&self, own: bool) -> Option<MemberModeration> {
        let reason = nonblank(&self.reason.text);
        Some(match self.action {
            Action::Nickname => MemberModeration::UpdateMemberNickname {
                own,
                nick: nonblank(&self.nickname.text),
            },
            Action::Timeout => {
                let until =
                    Timestamp::from_second(Timestamp::now().as_second() + self.duration as i64)
                        .ok()?;
                MemberModeration::TimeoutMember {
                    until: Some(until.to_string()),
                    reason,
                }
            }
            Action::RemoveTimeout => MemberModeration::TimeoutMember {
                until: None,
                reason: None,
            },
            Action::Kick => MemberModeration::KickMember,
            Action::Ban => MemberModeration::BanMember {
                delete_seconds: self.delete_seconds,
                reason,
                duration: if self.duration == u64::MAX {
                    custom_duration(&self.custom.text)?
                } else {
                    self.duration
                },
            },
            Action::Roles => return None,
        })
    }
}

fn nonblank(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn custom_duration(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() || !value.bytes().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some(
        value
            .parse::<u64>()
            .unwrap_or(u64::MAX)
            .clamp(60, 2 * 365 * DAY),
    )
}

#[derive(Debug)]
struct Capabilities {
    nickname: bool,
    timeout: bool,
    kick: bool,
    ban: bool,
    roles: bool,
}

fn compare_roles(a: &Role, b: &Role) -> Ordering {
    a.position
        .cmp(&b.position)
        .then_with(|| match (a.id.parse::<u64>(), b.id.parse::<u64>()) {
            (Ok(a), Ok(b)) => b.cmp(&a),
            _ => b.id.cmp(&a.id),
        })
}

fn highest<'a>(c: &'a Community, roles: &[String]) -> Option<&'a Role> {
    c.roles
        .iter()
        .filter(|r| roles.contains(&r.id))
        .max_by(|a, b| compare_roles(a, b))
}

pub(super) fn timed_out(c: &Community, user: &str) -> bool {
    c.member_timeouts
        .get(user)
        .and_then(|until| until.parse::<Timestamp>().ok())
        .is_some_and(|until| until > Timestamp::now())
}

fn capabilities(c: &Community, me: &str, member: &SearchableMember) -> Capabilities {
    let own = member.user_id == me;
    let can_manage_target = me == c.owner
        || (member.user_id != c.owner
            && highest(c, &c.account_roles).is_some_and(|ours| {
                highest(c, &member.role_ids)
                    .is_none_or(|theirs| compare_roles(ours, theirs).is_gt())
            }));
    let administrator = c.everyone_permissions & ADMINISTRATOR != 0
        || super::member_roles(c, member).any(|role| role.permissions & ADMINISTRATOR != 0);
    Capabilities {
        nickname: (own && c.can_change_nickname && !timed_out(c, me))
            || (c.can_manage_nicknames && can_manage_target),
        timeout: !own && can_manage_target && c.can_moderate_members && !administrator,
        kick: !own && can_manage_target && c.can_kick_members,
        ban: !own && can_manage_target && c.can_ban_members,
        roles: !c.roles.is_empty() && (c.can_manage_roles || !member.role_ids.is_empty()),
    }
}

fn can_manage_role(c: &Community, me: &str, role: &Role) -> bool {
    c.can_manage_roles
        && !role.managed
        && (me == c.owner
            || highest(c, &c.account_roles).is_some_and(|ours| compare_roles(ours, role).is_gt()))
}

fn member_context<'a>(
    s: &'a App,
    id: &str,
) -> Option<(&'a Community, &'a str, &'a SearchableMember)> {
    let c = s.home.community(s.directory()?)?;
    let Session::SignedIn { account, .. } = &s.session else {
        return None;
    };
    let member = s
        .members_page
        .result()?
        .members
        .iter()
        .find(|member| member.user_id == id)?;
    Some((c, &account.user.id, member))
}

pub(super) fn action_menu(menu: Menu, k: &Kit) -> Menu {
    menu.standard()
        .min_width(ACTION_MENU_WIDTH)
        .padding(6.)
        .surface_fill(Color::srgb(if k.dark { 0x2a2730 } else { 0xfbfbfc }))
        .border_color(k.c.border_base)
        .check_placement(MenuCheckPlacement::Trailing)
        .check_color(Color::TRANSPARENT)
}

pub(super) fn action_item(
    label: &str,
    glyph: &'static Icon,
    danger: bool,
    disabled: bool,
    k: &Kit,
) -> MenuItem {
    let ink = if disabled {
        k.c.text_weak
    } else if danger {
        k.c.danger.fg
    } else {
        k.c.text_strong
    };
    MenuItem::new("")
        .a11y_label(label)
        .aria_disabled(disabled)
        .lead(
            row()
                .w(ACTION_MENU_WIDTH - 30.)
                .gap(8.)
                .items_center()
                .justify_between()
                .child(
                    text(label)
                        .font(k.ty.text_small_medium)
                        .color(ink)
                        .wrap()
                        .shrink()
                        .min_w(0.),
                )
                .child(icon(glyph, k.text_size(16.)).color(ink).shrink_by(0.)),
        )
}

pub(super) fn menu(
    s: &App,
    c: &Community,
    member: &SearchableMember,
    mut menu: Menu,
    k: &Kit,
) -> Menu {
    let Session::SignedIn { account, .. } = &s.session else {
        return menu;
    };
    let caps = capabilities(c, &account.user.id, member);
    let pending = s
        .members_page
        .moderation
        .form
        .as_ref()
        .is_some_and(|f| f.pending.is_some());
    let item = |label, key, action, danger, glyph: &'static Icon| {
        let id = member.user_id.clone();
        action_item(label, glyph, danger, pending, k)
            .key(key)
            .on_select_tx(move |s: &mut App, tx| {
                if let Some((_, _, member)) = member_context(s, &id) {
                    s.members_page.moderation.form = Some(Form::new(action, member));
                    s.members_page.menu = None;
                    s.members_page.moderation.roles_open = false;
                    tx.instant();
                }
            })
    };
    if caps.nickname {
        menu = menu.separator().item(item(
            "Alterar apelido",
            "members-action-nick",
            Action::Nickname,
            false,
            &glyphs::PENCIL_SIMPLE,
        ));
    }
    let checking = s
        .members_page
        .moderation
        .lookup
        .as_ref()
        .is_some_and(|(_, user)| user == &member.user_id);
    if caps.timeout || caps.kick || caps.ban {
        menu = menu.separator();
        if caps.timeout {
            menu = menu.item(if checking {
                action_item(
                    "Verificando suspensão temporária…",
                    &glyphs::CLOCK,
                    false,
                    true,
                    k,
                )
            } else if timed_out(c, &member.user_id) {
                item(
                    "Remover suspensão temporária",
                    "members-action-remove-timeout",
                    Action::RemoveTimeout,
                    false,
                    &glyphs::CLOCK_HISTORY,
                )
            } else {
                item(
                    "Suspensão temporária",
                    "members-action-timeout",
                    Action::Timeout,
                    true,
                    &glyphs::CLOCK,
                )
            });
        }
        if caps.kick {
            menu = menu.item(item(
                "Expulsar membro",
                "members-action-kick",
                Action::Kick,
                true,
                &glyphs::BOOT,
            ));
        }
        if caps.ban {
            menu = menu.item(item(
                "Banir membro",
                "members-action-ban",
                Action::Ban,
                true,
                &glyphs::GAVEL,
            ));
        }
    }
    if caps.roles {
        menu = menu.separator().item(
            MenuItem::new("Cargos")
                .key("members-action-roles")
                .submenu(
                    roles(s, c, &account.user.id, member, k, pending),
                    s.members_page.moderation.roles_open,
                )
                .submenu_placement(Placement::LeftStart)
                .submenu_min_width(ROLES_MENU_WIDTH)
                .on_submenu(|s: &mut App, open| s.members_page.moderation.roles_open = open),
        );
    }
    menu
}

impl App {
    pub(super) fn check_member_timeout(&mut self, id: &str, tx: &mut Tx) {
        self.members_page.moderation.lookup = None;
        let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session)
        else {
            return;
        };
        let Some((c, me, member)) = member_context(self, id) else {
            return;
        };
        if c.member_timeouts.contains_key(id) || !capabilities(c, me, member).timeout {
            return;
        }
        let request = Arc::new(());
        service.member_timeout(
            request.clone(),
            account.token.clone(),
            c.id.clone(),
            id.to_owned(),
        );
        self.members_page.moderation.lookup = Some((request, id.to_owned()));
        tx.instant();
    }

    pub(crate) fn receive_member_timeout(
        &mut self,
        request: &Arc<()>,
        result: Option<Option<String>>,
        tx: &mut Tx,
    ) {
        let state = &mut self.members_page.moderation;
        if !state
            .lookup
            .as_ref()
            .is_some_and(|(pending, _)| Arc::ptr_eq(pending, request))
        {
            return;
        }
        let (_, user) = state.lookup.take().unwrap();
        if let Some(Some(until)) = result {
            let guild = self.members_page.guild.clone();
            if let Some(c) = self
                .directory_mut()
                .and_then(|d| d.communities.iter_mut().find(|c| c.id == guild))
            {
                c.member_timeouts.entry(user).or_insert(until);
            }
        }
        tx.instant();
    }

    fn moderation_form(&mut self) -> &mut Form {
        self.members_page
            .moderation
            .form
            .as_mut()
            .expect("moderation form is open")
    }

    fn close_moderation(&mut self) {
        if self
            .members_page
            .moderation
            .form
            .as_ref()
            .is_some_and(|f| f.pending.is_none())
        {
            self.members_page.moderation.form = None;
        }
    }

    fn submit_moderation(&mut self, tx: &mut Tx) {
        let f = self.moderation_form();
        let id = f.user.clone();
        let own =
            matches!(&self.session, Session::SignedIn { account, .. } if account.user.id == id);
        if let Some(command) = self.moderation_form().command(own) {
            self.send_moderation(command, tx);
        } else {
            self.moderation_form().error = Some("Insira uma duração válida em segundos.");
            tx.instant();
        }
    }

    fn send_moderation(&mut self, command: MemberModeration, tx: &mut Tx) {
        let f = self.moderation_form();
        if f.pending.is_some() {
            return;
        }
        let id = f.user.clone();
        let allowed = member_context(self, &id).is_some_and(|(c, me, member)| {
            let caps = capabilities(c, me, member);
            match &command {
                MemberModeration::UpdateMemberNickname { .. } => caps.nickname,
                MemberModeration::SetMemberRole { role, .. } => c
                    .roles
                    .iter()
                    .any(|r| r.id == *role && can_manage_role(c, me, r)),
                MemberModeration::TimeoutMember { .. } => caps.timeout,
                MemberModeration::KickMember => caps.kick,
                MemberModeration::BanMember { .. } => caps.ban,
            }
        });
        if !allowed {
            self.moderation_form().error = Some("Você não pode realizar esta ação.");
        } else if self.members_page.scene_now.is_some() && self.service.is_none() {
            self.apply_moderation(&id, &command, tx);
        } else if let (Some(service), Session::SignedIn { account, .. }) =
            (&mut self.service, &self.session)
        {
            let request = Arc::new(());
            service.moderate_member(
                request.clone(),
                account.token.clone(),
                self.members_page.guild.clone(),
                id,
                command.clone(),
            );
            let f = self.moderation_form();
            f.error = None;
            f.pending = Some((request, command));
        } else {
            self.moderation_form().error = Some("Não foi possível conectar ao servidor.");
        }
        tx.instant();
    }

    pub(crate) fn receive_member_moderation(
        &mut self,
        request: &Arc<()>,
        result: Result<(), NetError>,
        tx: &mut Tx,
    ) {
        let Some(f) = self.members_page.moderation.form.as_mut() else {
            return;
        };
        if !f
            .pending
            .as_ref()
            .is_some_and(|(pending, _)| Arc::ptr_eq(pending, request))
        {
            return;
        }
        let (_, command) = f.pending.take().unwrap();
        if let Err(err) = result {
            f.error = Some(match err {
                NetError::Api { status: 403, .. } => "Você não pode realizar esta ação.",
                NetError::Api { status: 404, .. } => "O membro não está mais disponível.",
                _ => "Não foi possível realizar esta ação. Tente novamente.",
            });
        } else {
            let id = f.user.clone();
            self.apply_moderation(&id, &command, tx);
        }
        tx.instant();
    }

    fn apply_moderation(&mut self, id: &str, command: &MemberModeration, tx: &mut Tx) {
        let guild = self.members_page.guild.clone();
        if let Some(c) = self
            .directory_mut()
            .and_then(|d| d.communities.iter_mut().find(|c| c.id == guild))
        {
            match command {
                MemberModeration::TimeoutMember {
                    until: Some(until), ..
                } => {
                    c.member_timeouts.insert(id.to_owned(), until.clone());
                }
                MemberModeration::TimeoutMember { until: None, .. }
                | MemberModeration::KickMember
                | MemberModeration::BanMember { .. } => {
                    c.member_timeouts.remove(id);
                }
                _ => {}
            }
        }
        let p = &mut self.members_page;
        if p.moderation
            .lookup
            .as_ref()
            .is_some_and(|(_, user)| user == id)
        {
            p.moderation.lookup = None;
        }
        if let Phase::Ready(answer) = &mut p.phase
            && let Some(index) = answer
                .members
                .iter()
                .position(|member| member.user_id == id)
        {
            let member = &mut answer.members[index];
            match command {
                MemberModeration::UpdateMemberNickname { nick, .. } => {
                    member.nickname.clone_from(nick)
                }
                MemberModeration::SetMemberRole {
                    role,
                    assigned: true,
                } => {
                    if !member.role_ids.contains(role) {
                        member.role_ids.push(role.clone());
                    }
                }
                MemberModeration::SetMemberRole {
                    role,
                    assigned: false,
                } => member.role_ids.retain(|id| id != role),
                MemberModeration::KickMember | MemberModeration::BanMember { .. } => {
                    answer.members.remove(index);
                    answer.total_result_count = answer.total_result_count.saturating_sub(1);
                }
                MemberModeration::TimeoutMember { .. } => {}
            }
        }
        p.moderation.form = None;
        if self.service.is_some() && self.home.members_open {
            self.send_members(true, tx);
        }
    }
}

fn selector(
    f: &Form,
    k: &Kit,
    layer: &mut Vec<El>,
    label: &str,
    help: &str,
    options: &[(&str, u64)],
) -> El {
    let selector = Select::options(
        "members-moderation-duration",
        options
            .iter()
            .map(|&(label, value)| SelectOption::new(value.to_string(), label)),
    )
    .label(label)
    .help(help)
    .current(Some(&f.duration.to_string()))
    .appearance(SelectAppearance::Field)
    .fill()
    .max_height(240.)
    .open_state(&f.select, |s: &mut App| &mut s.moderation_form().select)
    .on_choose(|s: &mut App, id, _| {
        if let Ok(value) = id.parse() {
            let f = s.moderation_form();
            if value == u64::MAX && f.duration != u64::MAX {
                f.custom = TextEdit::new(f.duration.max(60).to_string());
            }
            f.duration = value;
        }
    })
    .build(k, layer);
    col()
        .gap(5.)
        .child(field_label(k, label))
        .child(selector.h(44.))
        .child(copy(k, help).color(k.c.text_muted))
}

fn copy(k: &Kit, label: impl Into<String>) -> El {
    text(label.into()).font(k.ty.ui).color(k.c.text_base).wrap()
}

fn field_label(k: &Kit, label: &str) -> El {
    text(label).font(k.ty.ui_medium).color(k.c.text_base).wrap()
}

fn confirmation(k: &Kit, before: &str, tag: &str, after: &str) -> El {
    rich(
        format!("{before}{tag}{after}"),
        vec![Span::new(before.len(), before.len() + tag.len()).weight(700.)],
    )
    .font(k.ty.ui)
    .color(k.c.text_base)
    .wrap()
}

fn roles(
    s: &App,
    c: &Community,
    me: &str,
    member: &SearchableMember,
    k: &Kit,
    pending: bool,
) -> Vec<MenuEntry> {
    let mut roles: Vec<_> = c
        .roles
        .iter()
        .filter(|role| c.can_manage_roles || member.role_ids.contains(&role.id))
        .collect();
    roles.sort_by(|a, b| compare_roles(b, a));
    let mut entries = Vec::with_capacity(roles.len());
    for role in roles {
        let label = row().gap(8.).items_center().child(dot(role, k)).child(
            text(&role.name)
                .font(k.ty.text_small_medium)
                .color(k.c.text_strong)
                .truncate()
                .shrink()
                .min_w(0.),
        );
        let item = MenuItem::new("")
            .a11y_label(&role.name)
            .key(format!("members-moderation-role-{}", role.id));
        entries.push(MenuEntry::item(if c.can_manage_roles {
            let checked = member.role_ids.contains(&role.id);
            let disabled = pending || !can_manage_role(c, me, role);
            let id = role.id.clone();
            let target = member.user_id.clone();
            item.lead(
                row()
                    .w(ROLES_MENU_WIDTH - 56.)
                    .items_center()
                    .justify_between()
                    .gap(8.)
                    .opacity(if disabled { 0.45 } else { 1. })
                    .child(label.shrink().min_w(0.))
                    .child(role_checkbox(checked, k)),
            )
            .checked(checked)
            .aria_disabled(disabled)
            .on_select_tx(move |s: &mut App, tx| {
                if let Some((_, _, member)) = member_context(s, &target) {
                    let assigned = !member.role_ids.contains(&id);
                    s.members_page.moderation.form = Some(Form::new(Action::Roles, member));
                    s.send_moderation(
                        MemberModeration::SetMemberRole {
                            role: id.clone(),
                            assigned,
                        },
                        tx,
                    );
                }
            })
        } else {
            item.lead(label).aria_disabled(true)
        }));
    }
    let error = s
        .members_page
        .moderation
        .form
        .as_ref()
        .filter(|f| f.action == Action::Roles && f.user == member.user_id)
        .and_then(|f| f.error);
    if let Some(error) = error {
        entries.push(MenuEntry::item(
            MenuItem::new(error)
                .wrap(true)
                .danger(true)
                .aria_disabled(true),
        ));
    }
    entries
}

fn role_checkbox(checked: bool, k: &Kit) -> El {
    let size = k.text_size(16.);
    let box_el = el().size(size, size).shrink_by(0.).radius(4.).center();
    if checked {
        box_el
            .fill(Color::srgb(MODERATION_ACCENT))
            .child(icon(k.glyph.check_small, k.text_size(14.)).color(Color::WHITE))
    } else {
        box_el.border(1., Color::srgb(if k.dark { 0x8d8898 } else { 0x75717f }))
    }
}

fn dialog_kit(k: &Kit) -> Kit {
    let mut k = k.clone();
    let field = Color::srgb(if k.dark { 0x2a2730 } else { 0xfbfbfc });
    k.c.bg_base = field;
    k.c.bg_button_neutral = field;
    k.c.scrim = Color::BLACK.alpha(0.86);
    k.metrics.divider_thickness = Some(0.);
    let mut buttons = ButtonMetrics::kit(&k);
    buttons.large.height = 36.;
    buttons.large.padding_x = 12.;
    buttons.large.radius = 8.;
    k.metrics.button = Some(buttons);
    k.metrics.dialog = Some(DialogMetrics {
        fill: Some(Color::srgb(if k.dark { 0x1a181e } else { 0xebeced })),
        border_width: 1.,
        radius: 8.,
        title: Some(rune::TextStyle {
            size: 18.,
            weight: 700.,
            ..k.ty.ui
        }),
        ..DialogMetrics::kit(&k)
    });
    k.metrics.radio_look = Some(RadioLook {
        size: 18.,
        dot_size: 6.,
        border_width: 1.,
        unchecked_fill: Some(Color::srgb(if k.dark { 0x2c2932 } else { 0xd0cfd4 })),
        unchecked_border: Some(Color::srgb(if k.dark { 0x8d8898 } else { 0x75717f })),
        checked_fill: Some(Color::srgb(MODERATION_ACCENT)),
        checked_border: Some(Color::srgb(MODERATION_ACCENT)),
        dot_fill: Some(Color::WHITE),
        ..RadioLook::flat(&k)
    });
    k
}

fn dialog_button(label: &str, k: &Kit, fill: Option<Color>) -> Button {
    let skin = ButtonSkin::for_variant(k, ButtonVariant::Neutral);
    let skin = if let Some(fill) = fill {
        skin.fill(fill).ink(Color::WHITE)
    } else {
        skin.ring(Some((1., k.c.border_base)))
    };
    Button::new(label)
        .control_size(ControlSize::Large)
        .skin(skin)
}

pub(super) fn overlay(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(f) = &s.members_page.moderation.form else {
        return;
    };
    if f.action == Action::Roles {
        return;
    }
    let k = &dialog_kit(k);
    let busy = f.pending.is_some();
    let mut popup = Vec::new();
    let mut body = col().gap(16.).pb(12.);
    let tag = &f.tag;
    let (title, submit) = match f.action {
        Action::Nickname => {
            let input = super::TextInput::new(&f.nickname)
                .label("Apelido")
                .placeholder(&f.placeholder)
                .width(None)
                .max_len(32)
                .read_only(busy)
                .on_edit(|s: &mut App| &mut s.moderation_form().nickname)
                .on_submit(|s: &mut App, tx| s.submit_moderation(tx))
                .build(k)
                .key("members-moderation-nickname");
            let mut field = row().items_center().gap(8.).child(input.h(44.).grow(1.));
            if !f.nickname.text.is_empty() {
                field = field.child(
                    Button::new("×")
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy)
                        .help("Limpar apelido")
                        .on_press(|s: &mut App, tx: &mut Tx| {
                            s.moderation_form().nickname = TextEdit::default();
                            tx.instant();
                        })
                        .build(k)
                        .key("members-moderation-clear"),
                );
            }
            body = body.child(col().gap(5.).child(field_label(k, "Apelido")).child(field));
            ("Alterar apelido".into(), "Salvar")
        }
        Action::Timeout => {
            body = body.child(confirmation(k, "Impedir que ", tag, " envie mensagens, reaja e entre em canais de voz pela duração especificada."))
                .child(selector(f, k, &mut popup, "Duração da suspensão temporária", "Por quanto tempo a pessoa ficará suspensa.", TIMEOUTS))
                .child(col().gap(5.).child(field_label(k, "Motivo (opcional)"))
                .child(TextArea::new(&f.reason).label("Motivo (opcional)").width(None)
                    .max_len(512).read_only(busy).auto_grow(3, 5)
                    .on_edit(|s: &mut App| &mut s.moderation_form().reason).build(k).key("members-moderation-reason")))
                .child(copy(k, "Este motivo será exibido no registro de atividades em Configurações da comunidade > Registro de atividades.").color(k.c.text_muted));
            (
                format!("Suspender temporariamente {tag}"),
                "Suspensão temporária",
            )
        }
        Action::RemoveTimeout => {
            body = body.child(confirmation(
                k,
                "Remover a suspensão temporária permitirá que ",
                tag,
                " envie mensagens, reaja e participe de canais de voz novamente.",
            ));
            (
                "Remover suspensão temporária".into(),
                "Remover suspensão temporária",
            )
        }
        Action::Kick => {
            body = body.child(confirmation(
                k,
                "Tem certeza de que deseja expulsar ",
                tag,
                " da comunidade? Essa pessoa poderá entrar novamente com um novo convite.",
            ));
            ("Expulsar membro".into(), "Expulsar")
        }
        Action::Ban => {
            body = body.child(selector(
                f,
                k,
                &mut popup,
                "Duração do banimento",
                "Por quanto tempo a pessoa ficará banida.",
                BANS,
            ));
            if f.duration == u64::MAX {
                let label = "Duração personalizada do banimento (segundos)";
                body = body.child(
                    col()
                        .gap(5.)
                        .child(field_label(k, label))
                        .child(
                            super::TextInput::new(&f.custom)
                                .label(label)
                                .width(None)
                                .read_only(busy)
                                .on_edit(|s: &mut App| &mut s.moderation_form().custom)
                                .build(k)
                                .key("members-moderation-custom"),
                        )
                        .child(
                            copy(k, "Qualquer valor de 60 a 63072000 segundos.")
                                .color(k.c.text_muted),
                        ),
                );
            }
            let mut radios = RadioGroup::new()
                .label("Excluir histórico de mensagens")
                .hide_label()
                .disabled(busy)
                .gap(14.);
            for &(label, seconds) in HISTORY {
                radios = radios.item(
                    RadioItem::new(label, f.delete_seconds == seconds)
                        .key(format!("members-moderation-history-{seconds}"))
                        .on_select(move |s: &mut App| s.moderation_form().delete_seconds = seconds),
                );
            }
            body = body
                .child(
                    col()
                        .gap(12.)
                        .child(field_label(k, "Excluir histórico de mensagens"))
                        .child(radios.build(k)),
                )
                .child(
                    col()
                        .gap(5.)
                        .child(field_label(k, "Motivo (opcional)"))
                        .child(
                            super::TextInput::new(&f.reason)
                                .label("Motivo (opcional)")
                                .width(None)
                                .placeholder("Insira um motivo para o banimento")
                                .max_len(512)
                                .read_only(busy)
                                .on_edit(|s: &mut App| &mut s.moderation_form().reason)
                                .build(k)
                                .key("members-moderation-reason")
                                .h(44.),
                        ),
                );
            (format!("Banir {tag}"), "Banir membro")
        }
        Action::Roles => return,
    };
    if let Some(error) = f.error {
        body = body.child(
            copy(k, error)
                .color(k.c.danger.fg)
                .key("members-moderation-error"),
        );
    }
    let mut footer = row().justify_end().gap(8.);
    if f.action != Action::Nickname {
        footer = footer.child(
            dialog_button("Cancelar", k, None)
                .disabled(busy)
                .on_press(App::close_moderation)
                .build(k),
        );
    }
    if !submit.is_empty() {
        footer = footer.child(
            dialog_button(
                submit,
                k,
                Some(Color::srgb(if f.action == Action::Nickname {
                    0x4641d9
                } else if k.dark {
                    0xcb3437
                } else {
                    0xde474a
                })),
            )
            .disabled(busy)
            .on_press(App::submit_moderation)
            .build(k)
            .key("members-moderation-submit"),
        );
    }
    Dialog::new("members-moderation", title)
        .open(true)
        .width(440.)
        .fit()
        .body_padded(true)
        .body_scrollable(true)
        .focus_return(format!("member-actions-{}", f.user))
        .close_label("Fechar")
        .close_disabled(busy)
        .on_close(App::close_moderation)
        .child(body)
        .footer(footer)
        .build(k, layer);
    layer.extend(popup);
}

#[cfg(test)]
#[path = "members_moderation_tests.rs"]
mod tests;
