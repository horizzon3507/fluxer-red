//! Friends management, starting direct messages, and server invites.

mod icons;

use std::{cell::RefCell, rc::Rc};

use fluxer_red_net::{
    Directory, InviteAccepted, InviteInfo, NetError, Relationship, parse_invite_code,
};
use rune::{
    Color, El, GrowthSpec, Icon, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, icon, row, text,
};
use rune_kit::{Button, CopyButton, Dialog, Kit, Menu, MenuItem, TextArea};

use crate::{app::State, avatars, profile::ProfileSeed, session::Session};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FriendsTab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
    Add,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvitePhase {
    Idle,
    Loading(String),
    Ready(Box<InviteInfo>),
    Joining(String),
    Failed(String),
}

pub struct InviteModal {
    pub input: TextEdit,
    pub phase: InvitePhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharePhase {
    Loading,
    Ready(String, Option<u64>),
    Failed(String),
}

#[derive(PartialEq, Eq)]
enum Delivery {
    Sending,
    Sent,
    Failed,
}

pub struct ShareInviteModal {
    pub request: i128,
    deliveries: std::collections::HashMap<String, (String, Delivery)>,
    channel_id: String,
    search: TextEdit,
    pub community_name: String,
    pub phase: SharePhase,
}

#[derive(Default)]
pub struct Social {
    pub friends_open: bool,
    pub tab: FriendsTab,
    search: TextEdit,
    pub quick: Option<TextEdit>,
    quick_index: RefCell<Option<(u64, Vec<Rc<QuickEntry>>)>>,
    menu: Option<String>,
    pub add_input: TextEdit,
    pub notice: Option<(String, bool)>,
    pub invite: Option<InviteModal>,
    pub share: Option<ShareInviteModal>,
    pub pending_dm: Option<String>,
    pub pending_community: Option<(String, Option<String>)>,
}

impl Social {
    pub fn forget(&mut self) {
        self.friends_open = false;
        self.tab = FriendsTab::Online;
        self.search.clear();
        self.quick = None;
        self.quick_index.get_mut().take();
        self.menu = None;
        self.add_input.clear();
        self.notice = None;
        self.invite = None;
        self.share = None;
        self.pending_dm = None;
        self.pending_community = None;
    }
}

struct QuickEntry {
    id: String,
    key: String,
    label: String,
    normalized: String,
}

fn quick_matches(s: &State, query: &str) -> Vec<Rc<QuickEntry>> {
    let Some(directory) = s.directory() else {
        return Vec::new();
    };
    let mut index = s.social.quick_index.borrow_mut();
    if index
        .as_ref()
        .is_none_or(|(rev, _)| *rev != s.directory_revision)
    {
        let entries = directory
            .direct
            .iter()
            .map(|c| (c, None))
            .chain(
                directory
                    .communities
                    .iter()
                    .flat_map(|g| g.channels.iter().map(move |c| (c, Some(&g.name)))),
            )
            .filter(|(c, _)| crate::home::can_open(c))
            .map(|(c, guild)| {
                let mut label = crate::home::channel_name(c, guild.is_some());
                if let Some(guild) = guild {
                    label.push_str(" · ");
                    label.push_str(guild);
                }
                Rc::new(QuickEntry {
                    id: c.id.clone(),
                    key: format!("jump-{}", c.id),
                    normalized: label.to_lowercase(),
                    label,
                })
            })
            .collect();
        *index = Some((s.directory_revision, entries));
    }
    let query = query.trim().to_lowercase();
    index
        .as_ref()
        .unwrap()
        .1
        .iter()
        .filter(|entry| entry.normalized.contains(&query))
        .cloned()
        .collect()
}

fn quick_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(event.key, Key::Up | Key::Down | Key::Enter) {
        return false;
    }
    if matches!(event.key, Key::Up | Key::Down) && event.mods != rune::Mods::NONE {
        return false;
    }
    let Some(search) = &s.social.quick else {
        return false;
    };
    let focused = tx.focused();
    let list = quick_matches(s, &search.text);
    if list.is_empty() {
        return true;
    }
    let current = list
        .iter()
        .position(|entry| Some(entry.key.as_str()) == focused);
    let next = match event.key {
        Key::Up => current.map_or(list.len() - 1, |i| i.saturating_sub(1)),
        Key::Down => current.map_or(0, |i| (i + 1).min(list.len() - 1)),
        Key::Enter => {
            let id = &list[current.unwrap_or(0)].id;
            s.social.quick = None;
            s.go_to_channel(id, tx);
            return true;
        }
        _ => unreachable!(),
    };
    let key = &list[next].key;
    tx.scroll_into_view(key);
    tx.focus_when_shown(key, true);
    true
}

pub fn pending_incoming(directory: &Directory) -> u64 {
    directory
        .relationships
        .iter()
        .filter(|r| r.kind == Relationship::INCOMING)
        .count() as u64
}

pub fn relationship_of<'a>(directory: &'a Directory, user_id: &str) -> Option<&'a Relationship> {
    directory.relationships.iter().find(|r| r.id == user_id)
}

impl State {
    fn signed_in_id(&self) -> Option<&str> {
        match &self.session {
            Session::SignedIn { account, .. } => Some(account.user.id.as_str()),
            _ => None,
        }
    }

    pub fn close_quick_navigation(&mut self) {
        self.social.quick = None;
        self.mark_read();
    }

    pub fn open_friends(&mut self, tx: &mut Tx) {
        self.note_covered();
        self.home.go_to(None);
        self.social.friends_open = true;
        self.social.notice = None;
        self.follow_home(tx);
        self.show_avatars();
    }

    pub fn select_all_friends(&mut self, tx: &mut Tx) {
        self.social.tab = FriendsTab::All;
        self.social.search.clear();
        tx.focus_when_shown("friends-search", true);
    }

    pub fn open_invite_modal(&mut self, tx: &mut Tx) {
        self.social.invite = Some(InviteModal {
            input: TextEdit::default(),
            phase: InvitePhase::Idle,
        });
        tx.focus_when_shown("invite-input", true);
    }

    pub fn close_invite_modal(&mut self) {
        self.social.invite = None;
    }

    pub fn open_share_invite(&mut self, community_name: String, channel_id: String) {
        self.copied.reset();
        let request = jiff::Timestamp::now().as_nanosecond();
        self.social.share = Some(ShareInviteModal {
            request,
            deliveries: Default::default(),
            channel_id: channel_id.clone(),
            search: TextEdit::default(),
            community_name,
            phase: SharePhase::Loading,
        });
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.create_invite(
                account.user.id.clone(),
                account.token.clone(),
                channel_id,
                request,
            );
        }
    }

    pub fn close_share_invite(&mut self) {
        self.social.share = None;
    }

    pub fn send_friend_request(&mut self) {
        let target = self.social.add_input.text.trim().to_owned();
        if target.is_empty() {
            self.social.notice = Some(("Digite um nome de usuário.".into(), false));
            return;
        }
        self.social.add_input.clear();
        self.social.notice = Some((format!("Enviando pedido para {target}…"), true));
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.add_friend(account.user.id.clone(), account.token.clone(), target);
        }
    }

    pub fn send_friend_request_by_id(&mut self, user_id: String) {
        self.social.notice = Some(("Enviando pedido de amizade…".into(), true));
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.put_relationship(
                account.user.id.clone(),
                account.token.clone(),
                user_id,
                Relationship::FRIEND,
            );
        }
    }

    pub fn accept_friend(&mut self, user_id: String) {
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.put_relationship(
                account.user.id.clone(),
                account.token.clone(),
                user_id,
                Relationship::FRIEND,
            );
        }
    }

    pub fn remove_friend(&mut self, user_id: String) {
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.remove_relationship(account.user.id.clone(), account.token.clone(), user_id);
        }
    }

    pub fn start_dm(&mut self, user_id: String, tx: &mut Tx) {
        if let Some(existing) = self.directory().and_then(|dir| {
            dir.direct
                .iter()
                .find(|ch| ch.kind == 1 && ch.people.len() == 1 && ch.people[0].id == user_id)
                .map(|ch| ch.id.clone())
        }) {
            self.social.friends_open = false;
            self.home.open(None, existing);
            self.follow_home(tx);
            return;
        }
        self.social.notice = Some(("Abrindo conversa…".into(), true));
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.open_dm(account.user.id.clone(), account.token.clone(), user_id);
        }
    }

    pub fn lookup_invite(&mut self) {
        let raw = match &self.social.invite {
            Some(modal) => modal.input.text.clone(),
            None => return,
        };
        let Some(code) = parse_invite_code(&raw) else {
            if let Some(modal) = &mut self.social.invite {
                modal.phase =
                    InvitePhase::Failed("Cole um código ou link de convite válido.".into());
            }
            return;
        };
        if let Some(modal) = &mut self.social.invite {
            modal.phase = InvitePhase::Loading(code.clone());
        }
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.preview_invite(account.user.id.clone(), account.token.clone(), code);
        }
    }

    pub fn join_invite(&mut self) {
        let code = match &self.social.invite {
            Some(modal) => parse_invite_code(&modal.input.text),
            None => return,
        };
        let Some(code) = code else {
            if let Some(modal) = &mut self.social.invite {
                modal.phase =
                    InvitePhase::Failed("Cole um código ou link de convite válido.".into());
            }
            return;
        };
        if let Some(modal) = &mut self.social.invite {
            modal.phase = InvitePhase::Joining(code.clone());
        }
        if let (Some(service), Session::SignedIn { account, .. }) = (&self.service, &self.session) {
            service.accept_invite(account.user.id.clone(), account.token.clone(), code);
        }
    }

    pub fn on_social_action(&mut self, requester: &str, message: String, ok: bool) {
        if self.signed_in_id() != Some(requester) {
            return;
        }
        self.social.notice = Some((message, ok));
    }

    pub fn on_direct_opened(
        &mut self,
        requester: &str,
        result: Result<String, NetError>,
        tx: &mut Tx,
    ) {
        if self.signed_in_id() != Some(requester) {
            return;
        }
        match result {
            Ok(channel_id) => {
                self.social.notice = None;
                let exists = self
                    .directory()
                    .is_some_and(|dir| dir.direct.iter().any(|c| c.id == channel_id));
                if exists {
                    self.social.friends_open = false;
                    self.home.open(None, channel_id);
                    self.follow_home(tx);
                } else {
                    self.social.pending_dm = Some(channel_id);
                }
            }
            Err(_) => {
                self.social.notice = Some(("Não foi possível abrir a conversa.".into(), false));
            }
        }
    }

    pub fn on_invite_preview(
        &mut self,
        requester: &str,
        code: &str,
        result: Result<InviteInfo, NetError>,
    ) {
        if self.signed_in_id() != Some(requester) {
            return;
        }
        let Some(modal) = &mut self.social.invite else {
            return;
        };
        if !matches!(&modal.phase, InvitePhase::Loading(pending) if pending == code) {
            return;
        }
        if parse_invite_code(&modal.input.text).as_deref() != Some(code) {
            modal.phase = InvitePhase::Idle;
            return;
        }
        modal.phase = match result {
            Ok(info) => InvitePhase::Ready(Box::new(info)),
            Err(NetError::Api { status: 404, .. }) => {
                InvitePhase::Failed("Convite não encontrado ou expirado.".into())
            }
            Err(_) => InvitePhase::Failed("Não foi possível consultar o convite.".into()),
        };
    }

    pub fn on_invite_joined(
        &mut self,
        requester: &str,
        result: Result<InviteAccepted, NetError>,
        tx: &mut Tx,
    ) {
        if self.signed_in_id() != Some(requester) {
            return;
        }
        match result {
            Ok(accepted) => {
                self.social.invite = None;
                if let Some(guild_id) = accepted.guild_id {
                    self.try_open_joined(guild_id, accepted.channel_id, tx);
                } else if let Some(channel_id) = accepted.channel_id {
                    self.on_direct_opened(requester, Ok(channel_id), tx);
                }
            }
            Err(NetError::Api { status: 404, .. }) => {
                if let Some(modal) = &mut self.social.invite {
                    modal.phase = InvitePhase::Failed("Convite não encontrado ou expirado.".into());
                }
            }
            Err(_) => {
                if let Some(modal) = &mut self.social.invite {
                    modal.phase =
                        InvitePhase::Failed("Não foi possível entrar na comunidade.".into());
                }
            }
        }
    }

    fn send_invite(&mut self, recipient: &str) {
        let Some(modal) = self.social.share.as_mut() else {
            return;
        };
        let SharePhase::Ready(url, _) = &modal.phase else {
            return;
        };
        let (nonce, state) = modal
            .deliveries
            .entry(recipient.to_owned())
            .or_insert_with(|| {
                (
                    jiff::Timestamp::now().as_nanosecond().to_string(),
                    Delivery::Failed,
                )
            });
        if *state != Delivery::Failed {
            return;
        }
        if let (Some(service), Session::SignedIn { account, .. }) =
            (&mut self.service, &self.session)
        {
            *state = Delivery::Sending;
            let draft = fluxer_red_net::Draft {
                sticker: None,
                nonce: nonce.clone(),
                text: url.clone(),
                reply: None,
                reply_mention: true,
                files: vec![],
            };
            service.send_invite(
                account.user.id.clone(),
                account.token.clone(),
                modal.request,
                recipient.to_owned(),
                draft,
            );
        }
    }

    pub fn on_invite_sent(&mut self, requester: &str, request: i128, recipient: &str, ok: bool) {
        if self.signed_in_id() == Some(requester)
            && let Some(modal) = self.social.share.as_mut()
            && modal.request == request
            && let Some((_, state)) = modal.deliveries.get_mut(recipient)
            && *state == Delivery::Sending
        {
            *state = if ok { Delivery::Sent } else { Delivery::Failed };
        }
    }

    pub fn on_invite_created(
        &mut self,
        requester: &str,
        request: i128,
        result: Result<(String, Option<u64>), NetError>,
    ) {
        if self.signed_in_id() != Some(requester) {
            return;
        }
        let Some(modal) = &mut self.social.share else {
            return;
        };
        if modal.request != request {
            return;
        }
        modal.phase = match result {
            Ok((url, age)) => SharePhase::Ready(url, age),
            Err(_) => SharePhase::Failed("Não foi possível gerar o convite.".into()),
        };
    }

    /// Jumps into a newly created DM or joined community once it arrives in the directory.
    pub fn apply_pending_social(&mut self, tx: &mut Tx) {
        if let Some(channel_id) = self.social.pending_dm.clone()
            && self
                .directory()
                .is_some_and(|dir| dir.direct.iter().any(|c| c.id == channel_id))
        {
            self.social.pending_dm = None;
            self.social.friends_open = false;
            self.home.open(None, channel_id);
            self.follow_home(tx);
        }
        if let Some((guild_id, channel_id)) = self.social.pending_community.clone() {
            self.try_open_joined(guild_id, channel_id, tx);
        }
    }

    fn try_open_joined(&mut self, guild_id: String, channel_id: Option<String>, tx: &mut Tx) {
        let target = self.directory().and_then(|dir| {
            let community = dir.communities.iter().find(|c| c.id == guild_id)?;
            let ch = channel_id
                .as_deref()
                .and_then(|id| community.channels.iter().find(|c| c.id == id))
                .or_else(|| community.channels.iter().find(|c| crate::home::can_open(c)))
                .map(|c| c.id.clone());
            Some((community.id.clone(), ch))
        });
        if let Some((gid, cid)) = target {
            self.social.pending_community = None;
            self.social.friends_open = false;
            if let Some(cid) = cid {
                self.home.open(Some(gid), cid);
            } else {
                self.home.go_to(Some(gid));
            }
            self.follow_home(tx);
        } else {
            self.social.pending_community = Some((guild_id, channel_id));
        }
    }
}

fn control(label: &str, k: &Kit) -> El {
    row()
        .items_center()
        .justify_center()
        .shrink_by(0.)
        .radius(6.)
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .label(label)
        .hover(k.c.layer_03)
}

fn brand() -> Color {
    Color::srgb(0x413cdc)
}

fn primary(label: &str, k: &Kit) -> El {
    control(label, k)
        .px(14.)
        .h(34.)
        .fill(brand())
        .hover(brand())
        .child(
            text(label)
                .font(k.ty.ui_medium)
                .color(Color::srgb(0xffffff)),
        )
}

fn header(s: &State, directory: &Directory, k: &Kit, width: f32) -> El {
    let show_blocked = s.social.tab == FriendsTab::Blocked
        || directory
            .relationships
            .iter()
            .any(|r| r.kind == Relationship::BLOCKED);
    let compact = width <= if show_blocked { 780. } else { 576. };
    let mut bar = row()
        .w_full()
        .h(55.)
        .shrink_by(0.)
        .px(if width < 440. { 4. } else { 16. })
        .items_center()
        .gap(16.);
    if !compact {
        bar = bar
            .child(
                row()
                    .items_center()
                    .gap(8.)
                    .child(icon(&crate::glyphs::USERS_THREE, 24.).color(k.c.text_base))
                    .child(
                        text("Meus amigos")
                            .font(k.ty.body_medium)
                            .color(k.c.text_base),
                    ),
            )
            .child(row().w(1.).h(24.).fill(k.c.border_base));
    }
    let mut tabs = row()
        .key("friends-tabs")
        .grow(1.)
        .min_w(0.)
        .items_center()
        .padding(4.)
        .gap(if compact { 4. } else { 8. })
        .scroll_x()
        .scroll_x_wheel(true);
    let count = pending_incoming(directory);
    for (label, tab, key) in [
        ("Online", FriendsTab::Online, "tab-online"),
        ("Todos", FriendsTab::All, "tab-all"),
        ("Pendente", FriendsTab::Pending, "tab-pending"),
        ("Adicionar amigo", FriendsTab::Add, "tab-add"),
        ("Bloqueados", FriendsTab::Blocked, "tab-blocked"),
    ] {
        let active = s.social.tab == tab;
        if tab == FriendsTab::Blocked && !show_blocked {
            continue;
        }
        let mut button = control(label, k)
            .key(key)
            .h(32.)
            .px(if compact { 8. } else { 12. })
            .gap(8.)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.social.tab = tab;
                s.social.search.clear();
                s.social.notice = None;
                if tab == FriendsTab::Add {
                    tx.focus_when_shown("add-friend-input", true);
                }
            });
        let color = if tab == FriendsTab::Add {
            button = button.fill(brand()).hover(brand());
            Color::srgb(0xffffff)
        } else if active {
            button = button.fill(k.c.layer_04);
            k.c.text_base
        } else {
            k.c.text_muted
        };
        button = button.child(text(label).font(k.ty.body_medium).color(color));

        if tab == FriendsTab::Pending && count > 0 {
            button = button.child(pending_badge(count, k));
        }
        tabs = tabs.child(button);
    }
    bar.child(tabs).child(crate::favorites::button(s, k))
}

pub fn pending_badge(n: u64, k: &Kit) -> El {
    row()
        .min_w(20.)
        .h(22.)
        .px(4.)
        .items_center()
        .radius(5.)
        .justify_center()
        .fill(Color::srgb(0xe53337))
        .child(
            text(crate::alerts::count(n))
                .font(k.ty.small_medium)
                .color(Color::srgb(0xffffff)),
        )
}

fn field_color(k: &Kit) -> Color {
    if k.dark {
        k.c.layer_02
    } else {
        Color::srgb(0xffffff)
    }
}

fn input_shell(k: &Kit) -> El {
    row()
        .w_full()
        .min_h(44.)
        .px(12.)
        .gap(4.)
        .items_center()
        .radius(8.)
        .fill(field_color(k))
        .border(1., k.c.border_base)
}

fn input_kit(k: &Kit) -> Kit {
    let mut field = k.clone();
    field.metrics.text_area = Some(rune_kit::TextAreaMetrics {
        style: k.ty.ui,
        padding: 0.,
    });
    field
}

fn add_friend(s: &State, k: &Kit) -> El {
    let mut title = k.ty.body_medium;
    title.size *= 1.5;
    title.weight = 700.;
    title.line_height *= 1.45;
    let field = TextArea::new(&s.social.add_input)
        .plain()
        .label("Nome de usuário")
        .placeholder("Fluxer#0000")
        .width(None)
        .auto_grow(1, 1)
        .on_edit(|s: &mut State| &mut s.social.add_input)
        .on_submit(|s: &mut State, _| s.send_friend_request())
        .build(&input_kit(k))
        .key("add-friend-input")
        .grow(1.)
        .min_w(0.);
    col()
        .items_center()
        .justify_center()
        .grow(1.)
        .w_full()
        .px(16.)
        .gap(8.)
        .child(icon(&icons::ADD, 64.).color(k.c.border_focus))
        .child(text("Adicionar amigo").font(title).color(k.c.text_base))
        .child(
            text("Você pode adicionar amigos usando o nome de usuário deles.")
                .font(k.ty.ui)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(row().h(8.))
        .child(
            input_shell(k)
                .key("add-friend-form")
                .max_w(416.)
                .py(4.)
                .child(field)
                .child(
                    primary("Enviar solicitação", k)
                        .disabled(s.social.add_input.text.trim().is_empty())
                        .opacity(if s.social.add_input.text.trim().is_empty() {
                            0.5
                        } else {
                            1.
                        })
                        .key("send-friend-request")
                        .on_press(|s: &mut State| s.send_friend_request()),
                ),
        )
        .child(row().h(32.))
}

pub fn friends_view(s: &State, directory: &Directory, k: &Kit, width: f32, window: f32) -> El {
    const ACTIVE_WIDTH: f32 = 352.;
    let show_activity = window > 1100. && width >= ACTIVE_WIDTH + 440.;
    let list_width = if show_activity {
        width - ACTIVE_WIDTH
    } else {
        width
    };
    let mut view = row()
        .w_full()
        .h_full()
        .child(friends_list(s, directory, k, list_width).grow(1.).min_w(0.));
    if show_activity {
        view = view
            .child(row().w(1.).h_full().shrink_by(0.).fill(k.c.border_base))
            .child(activity_empty(k).w(ACTIVE_WIDTH - 1.).shrink_by(0.));
    }
    view
}

fn activity_empty(k: &Kit) -> El {
    let mut title = k.ty.body_medium;
    title.size *= 1.25;
    title.weight = 700.;
    title.line_height *= 1.25;
    col()
        .key("active-now")
        .h_full()
        .fill(k.c.bg_base)
        .px(16.)
        .py(16.)
        .child(text("Ativo agora").font(title).color(k.c.text_base))
        .child(
            col()
                .grow(1.)
                .w_full()
                .items_center()
                .justify_center()
                .gap(12.)
                .child(icon(&icons::SLEEP, 48.).color(k.c.text_faint.alpha(0.6)))
                .child(
                    text("Está tudo tranquilo por enquanto...")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_muted)
                        .wrap(),
                )
                .child(
                    col()
                        .items_center()
                        .child(
                            text("Quando seus amigos estiverem ativos em canais de voz,")
                                .font(k.ty.small)
                                .color(k.c.text_faint)
                                .wrap(),
                        )
                        .child(
                            text("a atividade deles aparecerá aqui.")
                                .font(k.ty.small)
                                .color(k.c.text_faint)
                                .wrap(),
                        ),
                ),
        )
}

fn friends_list(s: &State, directory: &Directory, k: &Kit, width: f32) -> El {
    let mut page = col()
        .key("page")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(header(s, directory, k, width))
        .child(row().w_full().h(1.).fill(k.c.border_base));
    let mut content = col()
        .key("friends-content")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .py(16.);
    if let Some((msg, ok)) = &s.social.notice {
        content = content.child(
            row().px(16.).child(
                text(msg.clone())
                    .key("social-notice")
                    .font(k.ty.ui)
                    .color(if *ok { k.c.success.icon } else { k.c.danger.fg })
                    .wrap(),
            ),
        );
    }
    let (placeholder, empty, sections): (_, _, &[(u64, &str)]) = match s.social.tab {
        FriendsTab::Online => (
            "Pesquisar amigos online",
            "Nenhum amigo online",
            &[(Relationship::FRIEND, "Online")],
        ),
        FriendsTab::All => (
            "Pesquisar amigos",
            "Nenhum amigo ainda",
            &[(Relationship::FRIEND, "Todos os amigos")],
        ),
        FriendsTab::Pending => (
            "Pesquisar solicitações pendentes",
            "Nenhuma solicitação pendente",
            &[
                (Relationship::INCOMING, "Pedidos de amizade recebidos"),
                (Relationship::OUTGOING, "Pedidos de amizade enviados"),
            ],
        ),
        FriendsTab::Blocked => (
            "Pesquisar pessoas bloqueadas",
            "Nenhuma pessoa bloqueada",
            &[(Relationship::BLOCKED, "Bloqueados")],
        ),
        FriendsTab::Add => {
            return page.child(
                content
                    .radial_gradient(
                        [0.5, 0.],
                        [width * 0.5, 640.],
                        [(0., brand().alpha(0.15)), (1., brand().alpha(0.))],
                    )
                    .child(add_friend(s, k)),
            );
        }
    };
    page = page.child(
        row().w_full().px(16.).py(12.).child(
            input_shell(k)
                .fill(field_color(k))
                .child(icon(&crate::glyphs::MAGNIFYING_GLASS, 20.).color(k.c.text_faint))
                .child(
                    TextArea::new(&s.social.search)
                        .plain()
                        .width(None)
                        .auto_grow(1, 1)
                        .label(placeholder)
                        .placeholder(placeholder)
                        .on_edit(|s: &mut State| &mut s.social.search)
                        .build(&input_kit(k))
                        .key("friends-search")
                        .grow(1.)
                        .min_w(0.),
                ),
        ),
    );
    let query = s.social.search.text.trim().to_lowercase();
    let mut found = false;
    for &(kind, title) in sections {
        let mut rows: Vec<_> = directory
            .relationships
            .iter()
            .filter(|r| {
                r.kind == kind
                    && (s.social.tab != FriendsTab::Online || is_online(&r.status))
                    && (query.is_empty()
                        || r.user.name.to_lowercase().contains(&query)
                        || r.id.contains(&query))
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        rows.sort_by_cached_key(|r| r.user.name.to_lowercase());
        if found {
            content = content.child(row().key(format!("gap-{kind}")).h(32.));
        }
        found = true;
        content = content
            .child(
                row().key(format!("section-{kind}")).px(16.).child(
                    text(format!("{title} — {}", rows.len()))
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
            )
            .child(row().key(format!("section-space-{kind}")).h(16.));
        for rel in rows {
            let line = match kind {
                Relationship::FRIEND => friend_row(s, rel, k),
                Relationship::BLOCKED => blocked_row(s, rel, k),
                _ => pending_row(s, rel, k),
            };
            content = content.child(
                col()
                    .key(format!("relationship-{}", rel.id))
                    .w_full()
                    .px(8.)
                    .child(row().w_full().h(1.).fill(k.c.border_base))
                    .child(line),
            );
        }
    }
    if !found {
        content = content.child(
            col()
                .key("friends-empty")
                .w_full()
                .grow(1.)
                .items_center()
                .justify_center()
                .gap(12.)
                .px(20.)
                .child(icon(&crate::glyphs::USERS, 64.).color(k.c.text_faint))
                .child(
                    text(if query.is_empty() {
                        empty
                    } else {
                        "Nenhum resultado encontrado"
                    })
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .wrap(),
                ),
        );
    }
    page.child(content)
}

fn is_online(status: &str) -> bool {
    matches!(status, "online" | "idle" | "dnd")
}

pub fn with_status(face: El, rel: Option<&Relationship>, size: f32, bg: Color, k: &Kit) -> El {
    let mut avatar = row().size(size, size).shrink_by(0.).child(face);
    if let Some(friend) = rel.filter(|r| r.kind == Relationship::FRIEND) {
        let status = if is_online(&friend.status) {
            &friend.status
        } else {
            "offline"
        };
        let color = match status {
            "online" => k.c.success.icon,
            "idle" => Color::srgb(0xffb000),
            "dnd" => k.c.danger.icon,
            _ => k.c.text_muted,
        };
        avatar = avatar.child(crate::people::presence_badge(status, color, bg));
    }
    avatar
}

fn person_identity(s: &State, rel: &Relationship, subtitle: &str, k: &Kit) -> El {
    let display = if rel.user.name.is_empty() {
        rel.id.as_str()
    } else {
        rel.user.name.as_str()
    };
    let asset = avatars::person_asset(&rel.user);
    let seed = ProfileSeed {
        user_id: rel.id.clone(),
        name: display.to_owned(),
        username: None,
        community: None,
        avatar: asset.clone(),
        status: (rel.kind == Relationship::FRIEND).then(|| rel.status.clone()),
        color: 0,
        focus_return: Some(format!("friend-profile-{}", rel.id)),
    };
    let avatar = with_status(
        avatars::face(s, asset, display, 36., k),
        Some(rel),
        36.,
        k.c.bg_base,
        k,
    );
    let mut name_font = k.ty.body_medium;
    name_font.line_height = k.ty.ui.line_height;
    let mut subtitle_font = k.ty.small;
    subtitle_font.size *= 11. / 12.;
    subtitle_font.weight = 500.;
    row()
        .key(format!("friend-profile-{}", rel.id))
        .grow(1.0)
        .min_w(0.0)
        .gap(12.0)
        .items_center()
        .radius(k.radius.sm)
        .focusable(true)
        .focus_ring(2.0, 0.0, k.c.border_focus)
        .label(format!("Abrir perfil de {display}"))
        .on_press(move |s: &mut State| s.open_profile(seed.clone()))
        .child(avatar)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(0.0)
                .child(
                    text(display.to_owned())
                        .font(name_font)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(subtitle_font)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
}

fn card_row(key: String, k: &Kit) -> El {
    row()
        .key(key)
        .w_full()
        .px(8.)
        .min_h(59.)
        .gap(8.)
        .items_center()
        .radius(6.)
        .hover(k.c.layer_02)
}

fn action(label: &str, glyph: &'static Icon, k: &Kit) -> El {
    control(label, k)
        .size(36., 36.)
        .radius(18.)
        .fill(k.c.layer_03)
        .hover(k.c.layer_04)
        .child(icon(glyph, 20.).color(k.c.text_muted))
}

fn friend_row(s: &State, rel: &Relationship, k: &Kit) -> El {
    let dm_id = rel.id.clone();
    let id = rel.id.clone();
    let open = s.social.menu.as_ref() == Some(&id);
    let button = action("Mais opções", &icons::MORE, k)
        .key(format!("friend-more-{id}"))
        .on_press(move |s: &mut State| s.social.menu = (!open).then(|| id.clone()));
    card_row(format!("friend-{}", rel.id), k)
        .child(person_identity(
            s,
            rel,
            match rel.status.as_str() {
                "online" => "Online",
                "idle" => "Inativo",
                "dnd" => "Não perturbe",
                _ => "Offline",
            },
            k,
        ))
        .child(
            action("Mensagem", &icons::DM, k)
                .key(format!("dm-{}", rel.id))
                .on_press(move |s: &mut State, tx: &mut Tx| s.start_dm(dm_id.clone(), tx)),
        )
        .child(
            Menu::new(format!("friend-actions-{}", rel.id))
                .open(open)
                .trigger(button)
                .build_trigger(k),
        )
}

fn pending_row(s: &State, rel: &Relationship, k: &Kit) -> El {
    let incoming = rel.kind == Relationship::INCOMING;
    let subtitle = if incoming {
        "Pedido de amizade recebido"
    } else {
        "Pedido de amizade enviado"
    };
    let mut r =
        card_row(format!("pending-{}", rel.id), k).child(person_identity(s, rel, subtitle, k));
    if incoming {
        let accept_id = rel.id.clone();
        r = r.child(
            action("Aceitar", &icons::CHECK, k)
                .fill(k.c.layer_02.mix(brand(), 0.14))
                .on_press(move |s: &mut State| s.accept_friend(accept_id.clone()))
                .key(format!("accept-{}", rel.id)),
        );
    }
    let cancel_id = rel.id.clone();
    r.child(
        action(if incoming { "Recusar" } else { "Cancelar" }, &icons::X, k)
            .fill(if incoming {
                k.c.layer_03
            } else {
                if k.dark {
                    k.c.layer_02.mix(k.c.danger.icon, 0.14)
                } else {
                    Color::srgb(0xffdbdc)
                }
            })
            .on_press(move |s: &mut State| s.remove_friend(cancel_id.clone()))
            .key(format!("decline-{}", rel.id)),
    )
}

fn blocked_row(s: &State, rel: &Relationship, k: &Kit) -> El {
    let unblock_id = rel.id.clone();
    card_row(format!("blocked-{}", rel.id), k)
        .child(person_identity(s, rel, "Bloqueado", k))
        .child(
            Button::new("Desbloquear")
                .on_press(move |s: &mut State| s.remove_friend(unblock_id.clone()))
                .build(k)
                .key(format!("unblock-{}", rel.id)),
        )
}

fn invite_dialog(key: &str, title: &str, body: El, close: fn(&mut State), k: &Kit) -> Dialog {
    let mut heading = k.ty.body_medium;
    heading.size *= 1.25;
    heading.line_height *= 1.25;
    Dialog::new(key, title)
        .width(440.)
        .fit()
        .header(false)
        .body_padded(false)
        .open(true)
        .on_close(close)
        .child(
            col()
                .w_full()
                .padding(16.)
                .gap(16.)
                .radius(8.)
                .fill(k.c.page)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(8.)
                        .child(
                            text(title)
                                .font(heading)
                                .color(k.c.text_base)
                                .grow(1.)
                                .min_w(0.)
                                .wrap(),
                        )
                        .child(
                            control("Fechar", k)
                                .size(24., 24.)
                                .child(icon(&icons::X, 18.).color(k.c.text_muted))
                                .on_press(close),
                        ),
                )
                .child(body),
        )
}

fn invite_initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(3)
        .collect()
}

fn preview_dialog(info: &InviteInfo, k: &Kit, height: f32) -> Dialog {
    let name = if info.guild_name.is_empty() {
        &info.code
    } else {
        &info.guild_name
    };
    let mut title = k.ty.body_medium;
    title.size *= 1.5;
    title.line_height *= 1.5;
    let mut counts = row().gap(16.).items_center();
    for (count, label, color) in [
        (info.online_count, "online", k.c.success.icon),
        (info.member_count, "membros", k.c.text_faint),
    ] {
        if let Some(n) = count {
            counts = counts.child(
                row()
                    .gap(4.)
                    .items_center()
                    .child(row().size(10., 10.).radius(5.).fill(color))
                    .child(
                        text(format!("{n} {label}"))
                            .font(k.ty.ui)
                            .color(k.c.text_muted),
                    ),
            );
        }
    }
    let mut card = col()
        .key("invite-preview")
        .w_full()
        .max_w(560.)
        .radius(16.)
        .items_center()
        .padding(32.)
        .gap(10.)
        .fill(k.c.bg_base.alpha(0.86))
        .child(
            row()
                .size(80., 80.)
                .radius(40.)
                .center()
                .fill(if k.dark {
                    k.c.bg_deep
                } else {
                    Color::srgb(0xffffff)
                })
                .child(
                    text(invite_initials(name))
                        .font(title)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .child(
            text("Você foi convidado(a) para entrar")
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .child(text(name.clone()).font(title).color(k.c.text_base).wrap())
        .child(counts);
    if let Some(channel) = info.channel_name.as_deref().filter(|v| !v.is_empty()) {
        card = card.child(
            text(format!("#{channel}"))
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        );
    }
    card = card
        .child(
            primary("Entrar na comunidade", k)
                .key("invite-join")
                .on_press(State::join_invite),
        )
        .child(
            control("Editar link", k)
                .key("invite-edit")
                .h(30.)
                .px(8.)
                .child(text("Editar link").font(k.ty.ui).color(k.c.text_base))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(m) = &mut s.social.invite {
                        m.phase = InvitePhase::Idle;
                    }
                    tx.focus_when_shown("invite-input", true);
                }),
        );
    Dialog::new("invite-dialog", "Entrar na comunidade")
        .width(800.)
        .fit()
        .header(false)
        .body_padded(false)
        .open(true)
        .on_close(State::close_invite_modal)
        .child(
            col()
                .key("invite-body")
                .w_full()
                .min_h((height - 120.).clamp(360., 780.))
                .padding(12.)
                .radius(16.)
                .fill(brand())
                .clip_rounded(16.)
                .children((0..12).map(|i| {
                    icon(&icons::FOOD, 260.)
                        .absolute((i % 4) as f32 * 260., (i / 4) as f32 * 260.)
                        .color(Color::srgb(0xffffff).alpha(0.06))
                        .a11y_hidden()
                }))
                .child(
                    row().w_full().justify_end().child(
                        control("Fechar", k)
                            .key("invite-cancel")
                            .size(40., 40.)
                            .radius(20.)
                            .fill(k.c.bg_base)
                            .child(icon(&icons::X, 24.).color(k.c.text_base))
                            .on_press(State::close_invite_modal),
                    ),
                )
                .child(
                    col()
                        .w_full()
                        .grow(1.)
                        .justify_center()
                        .items_center()
                        .pb(40.)
                        .child(card),
                ),
        )
}

fn invite_recipients(s: &State, modal: &ShareInviteModal, k: &Kit, height: f32) -> El {
    let mut content = col().w_full().gap(16.);
    if let Some((_, channel)) = s
        .directory()
        .and_then(|d| crate::chat::find_channel(d, &modal.channel_id))
    {
        content = content.child(
            text(format!(
                "Os destinatários serão direcionados para #{}",
                channel.name
            ))
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .truncate(),
        );
    }
    let query = modal.search.text.trim().to_lowercase();
    let mut list = col()
        .w_full()
        .h((height - 420.).clamp(96., 410.))
        .scroll(ScrollSpec::default());
    let members = s.people.members_for(&modal.channel_id);
    let known: std::collections::HashSet<_> = members
        .into_iter()
        .flat_map(|m| &m.rows)
        .filter(|r| !r.status.is_empty())
        .map(|r| r.id.as_str())
        .collect();
    let complete =
        members.is_some_and(|m| m.size == m.rows.len() as u64 && m.total == known.len() as u64);
    let mut excluded = false;
    let mut found = false;
    for rel in s
        .directory()
        .into_iter()
        .flat_map(|d| &d.relationships)
        .filter(|r| r.kind == Relationship::FRIEND && r.user.name.to_lowercase().contains(&query))
    {
        if known.contains(rel.id.as_str()) {
            excluded = true;
            continue;
        }
        let user = rel.id.clone();
        let (label, disabled) = match modal.deliveries.get(&user).map(|(_, state)| state) {
            Some(Delivery::Sending) => ("Enviando…", true),
            Some(Delivery::Sent) => ("Enviado", true),
            Some(Delivery::Failed) => ("Tentar de novo", false),
            None => ("Convidar", false),
        };
        found = true;
        list = list.child(
            row()
                .key(format!("recipient-{user}"))
                .w_full()
                .h(52.)
                .items_center()
                .gap(8.)
                .child(avatars::face(
                    s,
                    avatars::person_asset(&rel.user),
                    &rel.user.name,
                    32.,
                    k,
                ))
                .child(
                    text(rel.user.name.clone())
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    control(label, k)
                        .key(format!("invite-dm-{user}"))
                        .h(32.)
                        .px(12.)
                        .disabled(disabled)
                        .border(1., k.c.border_focus)
                        .child(text(label).font(k.ty.ui_medium).color(k.c.border_focus))
                        .on_press(move |s: &mut State| s.send_invite(&user)),
                ),
        );
    }
    if !found {
        let all_members = excluded && complete && query.is_empty();
        list = list.child(
            col()
                .key("no-recipient")
                .w_full()
                .items_center()
                .py(32.)
                .child(
                    text(if all_members {
                        "Seus amigos já estão nesta comunidade."
                    } else {
                        "Nenhum amigo encontrado"
                    })
                    .key(if all_members {
                        "already-members"
                    } else {
                        "no-match"
                    })
                    .font(k.ty.body_medium)
                    .color(k.c.text_base),
                ),
        );
    }
    content
        .child(
            input_shell(k)
                .fill(field_color(k))
                .child(icon(&crate::glyphs::MAGNIFYING_GLASS, 20.).color(k.c.text_muted))
                .child(
                    TextArea::new(&modal.search)
                        .plain()
                        .label("Pesquisar amigos")
                        .placeholder("Pesquisar amigos")
                        .width(None)
                        .auto_grow(1, 1)
                        .on_edit_opt(|s: &mut State| s.social.share.as_mut().map(|m| &mut m.search))
                        .build(&input_kit(k))
                        .grow(1.)
                        .min_w(0.)
                        .key("invite-search"),
                ),
        )
        .child(list)
        .child(row().w_full().h(1.).fill(k.c.border_base))
        .child(
            text("Ou envie um link de convite para um amigo:")
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .wrap(),
        )
}

pub fn overlays(s: &State, k: &Kit, height: f32, layer: &mut Vec<El>) {
    if let Some(search) = &s.social.quick {
        let entries = Rc::new(quick_matches(s, &search.text));
        let keys = entries.clone();
        let kit = k.clone();
        let matches = col()
            .w_full()
            .h((entries.len() as f32 * 36.).min(320.))
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .shrink_by(0.)
                    .growth(GrowthSpec {
                        edge: rune::edge::NO_MASK,
                        ..GrowthSpec::default()
                    })
                    .virtual_rows_key_with(
                        entries.len(),
                        36.,
                        move |_: &State, i, emit| emit(&keys[i].key),
                        move |_: &State, i| {
                            let entry = entries[i].clone();
                            control(&entry.label, &kit)
                                .key(entry.key.clone())
                                .w_full()
                                .h(36.)
                                .child(
                                    text(entry.label.clone())
                                        .font(kit.ty.ui)
                                        .color(kit.c.text_base)
                                        .truncate(),
                                )
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    s.social.quick = None;
                                    s.go_to_channel(&entry.id, tx);
                                })
                        },
                    ),
            );
        invite_dialog(
            "quick-dialog",
            "Navegação rápida",
            col()
                .gap(8.)
                .w_full()
                .on_key_preview(quick_key)
                .child(
                    TextArea::new(search)
                        .label("Pesquisar conversas e canais")
                        .placeholder("Pesquisar conversas e canais")
                        .width(None)
                        .auto_grow(1, 1)
                        .on_edit_opt(|s: &mut State| s.social.quick.as_mut())
                        .build(k)
                        .key("quick-search"),
                )
                .child(matches),
            State::close_quick_navigation,
            k,
        )
        .build(k, layer);
    }

    if s.social.friends_open
        && let Some(id) = s.social.menu.clone()
    {
        Menu::new(format!("friend-actions-{id}"))
            .open(true)
            .on_close(|s: &mut State| s.social.menu = None)
            .item(
                MenuItem::new("Remover amigo")
                    .danger(true)
                    .key("remove-friend")
                    .on_select(move |s: &mut State| {
                        s.social.menu = None;
                        s.remove_friend(id.clone());
                    }),
            )
            .build_overlay(k, layer);
    }
    if s.social.invite.is_none() && s.social.share.is_none() {
        return;
    }
    let mut modal_kit = k.clone();
    modal_kit.c.scrim = Color::srgb(0).alpha(0.82);
    let k = &modal_kit;
    if let Some(modal) = &s.social.invite {
        let field = TextArea::new(&modal.input)
            .label("Código ou link de convite")
            .plain()
            .placeholder("https://fluxer.gg/fluxer-br")
            .width(None)
            .auto_grow(1, 1)
            .on_edit_opt(|s: &mut State| s.social.invite.as_mut().map(|m| &mut m.input))
            .on_submit(|s: &mut State, _| s.lookup_invite())
            .build(&input_kit(k))
            .key("invite-input")
            .grow(1.0)
            .min_w(0.0);

        let mut body = col()
            .key("invite-body")
            .w_full()
            .gap(16.)
            .child(
                text("Insira o link de convite para entrar em uma comunidade.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .child(
                col()
                    .gap(4.)
                    .w_full()
                    .child(
                        text("Link de convite")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(
                        input_shell(k).fill(k.c.bg_base).child(field).child(
                            control("Ver convite", k)
                                .key("invite-lookup")
                                .px(8.)
                                .h(32.)
                                .child(text("Ver").font(k.ty.ui_medium).color(k.c.text_muted))
                                .on_press(|s: &mut State| s.lookup_invite()),
                        ),
                    ),
            );

        match &modal.phase {
            InvitePhase::Idle => {}
            InvitePhase::Loading(_) => {
                body = body.child(
                    text("Consultando convite…")
                        .key("invite-loading")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                );
            }
            InvitePhase::Joining(_) => {
                body = body.child(
                    text("Entrando na comunidade…")
                        .key("invite-joining")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                );
            }
            InvitePhase::Failed(err) => {
                body = body.child(
                    text(err.clone())
                        .key("invite-error")
                        .font(k.ty.small)
                        .color(k.c.danger.fg)
                        .wrap(),
                );
            }
            InvitePhase::Ready(info) => {
                let mut preview = k.clone();
                let mut metrics = rune_kit::DialogMetrics::kit(k);
                metrics.radius = 16.;
                metrics.fill = Some(brand());
                preview.metrics.dialog = Some(metrics);
                preview_dialog(info, k, height).build(&preview, layer);
                return;
            }
        }

        let actions = row()
            .w_full()
            .gap(8.)
            .justify_end()
            .child(
                control("Cancelar", k)
                    .px(14.)
                    .h(34.)
                    .fill(k.c.layer_03)
                    .child(text("Cancelar").font(k.ty.ui_medium).color(k.c.text_base))
                    .on_press(State::close_invite_modal)
                    .key("invite-cancel"),
            )
            .child(
                primary("Entrar na comunidade", k)
                    .on_press(State::join_invite)
                    .key("invite-join"),
            );
        invite_dialog(
            "invite-dialog",
            "Entrar em uma comunidade",
            body.child(actions),
            State::close_invite_modal,
            k,
        )
        .build(k, layer);
    }
    if let Some(modal) = &s.social.share {
        let mut body = col().key("share-invite-body").w_full().gap(10.);
        match &modal.phase {
            SharePhase::Loading => {
                body = body.child(
                    text("Gerando convite…")
                        .key("share-invite-loading")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                );
            }
            SharePhase::Failed(err) => {
                body = body.child(
                    text(err.clone())
                        .key("share-invite-error")
                        .font(k.ty.small)
                        .color(k.c.danger.fg)
                        .wrap(),
                );
            }
            SharePhase::Ready(url, age) => {
                let link = url.clone();
                body = body.child(invite_recipients(s, modal, k, height)).child(
                    input_shell(k)
                        .fill(field_color(k))
                        .key("share-invite-link")
                        .child(
                            text(url.clone())
                                .font(k.ty.ui)
                                .color(k.c.text_base)
                                .grow(1.)
                                .min_w(0.)
                                .truncate(),
                        )
                        .child(
                            primary(
                                if s.copied.is_copied() {
                                    "Copiado"
                                } else {
                                    "Copiar"
                                },
                                k,
                            )
                            .key("share-invite-copy")
                            .on_press(
                                move |s: &mut State, tx: &mut Tx| {
                                    tx.copy(link.clone());
                                    s.copied.trigger_tx(CopyButton::DEFAULT_DURATION, tx);
                                },
                            ),
                        ),
                );
                if let Some(seconds) = age {
                    let expiry = match *seconds {
                        0 => "Este link de convite nunca expira.".into(),
                        604800 => "Validade: 7 dias a partir da criação.".into(),
                        n => format!("Validade: {n} s a partir da criação."),
                    };
                    body = body.child(
                        text(expiry)
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap()
                            .key("invite-expiry"),
                    );
                }
            }
        }
        invite_dialog(
            "share-invite-dialog",
            &format!("Convidar amigos para {}", modal.community_name),
            body,
            State::close_share_invite,
            k,
        )
        .build(k, layer);
    }
}

pub fn sample_invite(s: &mut State) {
    s.social.invite = Some(InviteModal {
        input: TextEdit::new("https://fluxer.com/invite/rust-br"),
        phase: InvitePhase::Ready(Box::new(InviteInfo {
            code: "rust-br".into(),
            guild_id: "30".into(),
            guild_name: "Rust Brasil".into(),
            guild_icon: None,
            channel_name: Some("boas-vindas".into()),
            member_count: Some(420),
            online_count: Some(58),
        })),
    });
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Runtime};

    use super::*;
    use crate::{app, session::Event};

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
    fn friends_view_opens_switches_tabs_and_starts_existing_dm() {
        let mut rt = scene("signed-in");
        press(&mut rt, "friends-row");
        assert!(rt.state.social.friends_open);
        assert!(rt.find("friend-2").is_some());

        press(&mut rt, "tab-pending");
        assert_eq!(rt.state.social.tab, FriendsTab::Pending);
        assert!(rt.find("pending-3").is_some());
        assert!(rt.find("accept-3").is_some());
        assert!(rt.find("pending-4").is_some());

        rt.update(|s, _| {
            if let Session::SignedIn {
                link: crate::session::Link::Live(d),
                ..
            } = &mut s.session
            {
                d.relationships
                    .iter_mut()
                    .find(|r| r.id == "4")
                    .unwrap()
                    .kind = Relationship::BLOCKED;
            }
        });
        for _ in 0..5 {
            rt.frame(1. / 60.);
        }
        press(&mut rt, "tab-blocked");
        assert_eq!(rt.state.social.tab, FriendsTab::Blocked);
        assert!(rt.find("unblock-4").is_some());

        press(&mut rt, "tab-add");
        assert_eq!(rt.state.social.tab, FriendsTab::Add);
        assert!(rt.find("add-friend-form").is_some());

        press(&mut rt, "tab-all");
        press(&mut rt, "dm-2");
        assert!(!rt.state.social.friends_open);
        assert_eq!(
            rt.state.chat.as_ref().map(|c| c.channel.as_str()),
            Some("200")
        );
    }

    #[test]
    fn online_and_all_follow_presence_and_search() {
        let mut rt = scene("friends");
        assert_eq!(rt.state.social.tab, FriendsTab::Online);
        assert!(rt.find("dm-2").is_some());
        assert!(rt.find("tab-blocked").is_none());
        rt.update(|s, _| {
            if let Session::SignedIn {
                link: crate::session::Link::Live(d),
                ..
            } = &mut s.session
            {
                d.relationships
                    .iter_mut()
                    .find(|r| r.id == "2")
                    .unwrap()
                    .status = "offline".into();
            }
        });
        rt.frame(1. / 60.);
        assert!(rt.find("friends-empty").is_some());
        press(&mut rt, "tab-all");
        assert!(rt.find("friend-2").is_some());
        rt.update(|s, _| s.social.search = TextEdit::new("missing"));
        rt.frame(1. / 60.);
        assert!(rt.find("friends-empty").is_some());
        rt.update(|s, _| s.social.search = TextEdit::new(" BIA "));
        rt.frame(1. / 60.);
        press(&mut rt, "friend-more-2");
        assert_eq!(rt.state.social.menu.as_deref(), Some("2"));
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(1. / 60.);
        assert!(rt.state.social.menu.is_none());
    }

    #[test]
    fn dm_shortcuts_find_friends_and_existing_chats() {
        let mut rt = scene("friends");
        press(&mut rt, "new-dm");
        assert_eq!(rt.state.social.tab, FriendsTab::All);
        assert!(rt.find("dm-2").is_some());
        press(&mut rt, "place");
        assert!(rt.find("quick-search").is_some());
        rt.update(|s, _| s.social.quick = Some(TextEdit::new("Fluxer em Português")));
        rt.frame(1. / 60.);
        assert!(rt.find("jump-102").is_some());
        assert!(rt.find("jump-200").is_none());
        rt.update(|s, _| s.social.quick = Some(TextEdit::default()));
        rt.frame(1. / 60.);
        press(&mut rt, "jump-200");
        assert!(rt.state.social.quick.is_none());
        assert!(!rt.state.social.friends_open);
    }

    #[test]
    fn quick_switcher_leaves_modified_arrows_to_the_search_field() {
        let mut rt = scene("friends");
        press(&mut rt, "place");
        rt.update(|s, tx| {
            assert!(!quick_matches(s, "").is_empty());
            for mods in [
                rune::Mods::CMD,
                rune::Mods::CTRL,
                rune::Mods::ALT,
                rune::Mods::SHIFT,
            ] {
                for key in [Key::Up, Key::Down] {
                    assert!(!quick_key(s, &KeyEvent { key, mods }, tx));
                }
            }
            assert!(quick_key(s, &KeyEvent::from(Key::Down), tx));
        });
    }

    #[test]
    fn quick_switcher_uses_keyboard_and_ignores_empty_results() {
        let mut rt = scene("friends");
        press(&mut rt, "place");
        rt.update(|s, tx| {
            s.social.quick = Some(TextEdit::new("nothing matches"));
            tx.focus("quick-search", true);
        });
        rt.frame(1. / 60.);
        rt.update(|_, tx| assert_eq!(tx.focused(), Some("input")));
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1. / 60.);
        assert!(rt.state.social.quick.is_some());
        rt.update(|s, tx| {
            s.social.quick = Some(TextEdit::new("Fluxer em Português"));
            tx.focus("quick-search", true);
        });
        rt.frame(1. / 60.);
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1. / 60.);
        rt.update(|_, tx| assert_eq!(tx.focused(), Some("jump-100")));
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1. / 60.);
        rt.update(|_, tx| assert_eq!(tx.focused(), Some("jump-102")));
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1. / 60.);
        rt.key(KeyEvent::from(Key::Up));
        rt.frame(1. / 60.);
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1. / 60.);
        assert!(rt.state.social.quick.is_none());
        assert_eq!(rt.state.chat.as_ref().unwrap().channel, "102");
    }

    #[test]
    fn profile_card_can_start_a_dm_and_closes_itself() {
        let mut rt = scene("profile");
        assert!(rt.find("profile-dm").is_some());
        assert!(rt.find("profile-relationship").is_none());
        press(&mut rt, "profile-name");
        assert!(rt.find("profile-relationship").is_some());

        press(&mut rt, "profile-dm");
        assert!(rt.state.profile.is_none());
        assert_eq!(
            rt.state.chat.as_ref().map(|c| c.channel.as_str()),
            Some("200")
        );
    }

    #[test]
    fn server_invite_dialog_opens_previews_and_handles_errors_and_escape() {
        let mut rt = scene("chat");
        press(&mut rt, "join-invite");
        assert!(rt.find("invite-body").is_some());

        rt.update(|s, _| {
            if let Some(m) = &mut s.social.invite {
                m.input = TextEdit::new("https://fluxer.com/invite/rust-br");
            }
            s.lookup_invite();
            // Wrong account is ignored.
            s.on_invite_preview("999", "rust-br", Err(NetError::Unreachable(String::new())));
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("invite-loading").is_some());

        rt.update(|s, _| {
            s.on_invite_preview(
                "1",
                "rust-br",
                Ok(InviteInfo {
                    code: "rust-br".into(),
                    guild_id: "30".into(),
                    guild_name: "Rust Brasil".into(),
                    guild_icon: None,
                    channel_name: Some("boas-vindas".into()),
                    member_count: Some(420),
                    online_count: Some(58),
                }),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("invite-preview").is_some());

        rt.key(KeyEvent::from(Key::Escape));
        for _ in 0..5 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.social.invite.is_none());
    }

    #[test]
    fn community_invite_button_creates_share_dialog_and_sign_out_clears_social_state() {
        let mut rt = scene("chat");
        press(&mut rt, "community-invite");
        assert!(rt.find("share-invite-loading").is_some());

        rt.update(|s, _| {
            s.on_invite_created(
                "1",
                s.social.share.as_ref().unwrap().request,
                Ok(("https://fluxer.com/invite/fluxer-mock".into(), Some(604800))),
            );
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("share-invite-link").is_some());
        press(&mut rt, "share-invite-copy");
        assert!(rt.state.copied.is_copied());

        rt.update(|s, tx| s.on(Event::SignOut, tx));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.social.share.is_none());
        assert!(!rt.state.social.friends_open);
    }

    #[test]
    fn share_skips_known_members_of_the_destination_only() {
        let mut rt = scene("share-invite");
        rt.update(|s, _| crate::people::sample(s, false));
        rt.frame(1. / 60.);
        assert!(rt.find("invite-dm-2").is_none());
        assert!(rt.find("no-recipient").is_some());
        assert!(rt.find("already-members").is_some());
        rt.update(|s, _| {
            let mut partial = s.people.members_for("102").unwrap().clone();
            partial.rows.pop();
            s.people.set_list(partial);
        });
        rt.frame(1. / 60.);
        assert!(rt.find("already-members").is_none());
        assert!(rt.find("invite-dm-2").is_none());
        rt.update(|s, _| s.social.share.as_mut().unwrap().channel_id = "103".into());
        rt.frame(1. / 60.);
        assert!(rt.find("invite-dm-2").is_some());
    }

    #[test]
    fn reused_invites_show_lifetime_from_creation_not_remaining_time() {
        let mut rt = scene("share-invite");
        for (age, expected) in [
            (Some(604800), Some("Validade: 7 dias a partir da criação.")),
            (Some(3600), Some("Validade: 3600 s a partir da criação.")),
            (Some(0), Some("Este link de convite nunca expira.")),
            (None, None),
        ] {
            rt.update(|s, _| {
                let modal = s.social.share.as_mut().unwrap();
                modal.phase = SharePhase::Ready("https://fluxer.gg/aurora".into(), age);
            });
            for _ in 0..20 {
                rt.frame(1. / 60.);
            }
            let expiry = rt
                .elements()
                .into_iter()
                .find(|el| el.key.as_deref() == Some("invite-expiry"))
                .and_then(|el| el.text);
            assert_eq!(expiry.as_deref(), expected);
        }
    }

    #[test]
    fn invite_preserves_initial_case() {
        assert_eq!(invite_initials("Clube das Artes"), "CdA");
    }

    #[test]
    fn share_search_filters_friends_and_stays_open_after_inviting() {
        let mut rt = scene("share-invite");
        assert!(rt.find("invite-dm-2").is_some());
        assert!(rt.find("invite-dm-3").is_none());
        rt.update(|s, _| s.social.share.as_mut().unwrap().search = TextEdit::new("missing"));
        rt.frame(1. / 60.);
        assert!(rt.find("no-recipient").is_some());
        rt.update(|s, _| s.social.share.as_mut().unwrap().search = TextEdit::new("BIA"));
        rt.frame(1. / 60.);
        press(&mut rt, "invite-dm-2");
        assert!(rt.find("invite-expiry").is_some());
        assert!(rt.state.social.share.is_some());
        assert_eq!(rt.state.chat.as_ref().unwrap().channel, "102");
    }

    #[test]
    fn friends_page_hides_chat_and_go_to_channel_closes_friends() {
        let mut rt = scene("signed-in");
        rt.update(|s, tx| {
            s.go_to_channel("200", tx);
            s.set_focused(true);
        });
        rt.frame(1.0 / 60.0);
        press(&mut rt, "friends-row");
        assert!(rt.state.social.friends_open);
        assert!(!rt.state.sees("200"));

        rt.update(|s, tx| s.go_to_channel("200", tx));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.social.friends_open);
    }

    #[test]
    fn stale_preview_never_hides_a_different_invite_link() {
        let mut rt = scene("invite");
        rt.update(|s, _| {
            let m = s.social.invite.as_mut().unwrap();
            let InvitePhase::Ready(info) = m.phase.clone() else {
                panic!()
            };
            let code = info.code.clone();
            m.phase = InvitePhase::Loading(code.clone());
            m.input = TextEdit::new("different");
            s.on_invite_preview("1", &code, Ok(*info));
        });
        rt.frame(1. / 60.);
        assert!(rt.find("invite-preview").is_none());
        assert!(rt.find("invite-input").is_some());
    }

    #[test]
    fn edited_invite_input_uses_new_code_and_group_invite_opens_channel() {
        let mut rt = scene("chat");
        press(&mut rt, "join-invite");
        rt.update(|s, _| {
            if let Some(m) = &mut s.social.invite {
                m.input = TextEdit::new("rust-br");
                m.phase = InvitePhase::Ready(Box::new(InviteInfo {
                    code: "rust-br".into(),
                    guild_id: "30".into(),
                    guild_name: "Rust Brasil".into(),
                    guild_icon: None,
                    channel_name: None,
                    member_count: None,
                    online_count: None,
                }));
                m.input = TextEdit::new("https://fluxer.com/invite/novo-convite");
            }
            s.join_invite();
        });
        assert_eq!(
            rt.state.social.invite.as_ref().map(|m| &m.phase),
            Some(&InvitePhase::Joining("novo-convite".into()))
        );

        rt.update(|s, tx| {
            s.on_invite_joined(
                "1",
                Ok(InviteAccepted {
                    code: "novo-convite".into(),
                    guild_id: None,
                    channel_id: Some("200".into()),
                }),
                tx,
            );
        });
        assert!(rt.state.social.invite.is_none());
        assert_eq!(
            rt.state.chat.as_ref().map(|c| c.channel.as_str()),
            Some("200")
        );
    }
}
