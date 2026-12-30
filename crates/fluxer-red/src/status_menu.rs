use fluxer_red_net::{Asset, Change, CustomStatus, NetError, Own, User};
use jiff::{SignedDuration, Timestamp};
use rune::{Color, Cx, El, SurfaceFit, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::{
    Kit, Placement, Popover, Select, SelectAppearance, SelectOption, SelectState, TextInput,
    headless::Dialog,
};

use crate::{
    app::State, avatars, compose, embeds::Playback, glyphs, session::Session, settings::Tab,
};

const CARD: &str = "footer-status-card";
const PRESENCE: &str = "footer-presence-menu";
const DURATION: &str = "footer-duration-menu";
const CURRENT: &str = "footer-current-status";
const EMOJI: &str = "custom-status-emoji";
const COPY: &rune::Icon = &rune_kit::glyphs::COPY;
const CLOSE: &rune::Icon = &rune_kit::glyphs::CLOSE;
static ID: rune::Icon = rune::Icon {
    name: "status-user-id",
    view: 24.,
    body: r#"<rect x="3" y="4" width="18" height="16" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="9" cy="10" r="2"/><path d="M5.5 16a3.5 3.5 0 0 1 7 0zM14 9h4v2h-4zM14 13h4v2h-4z"/>"#,
};

const STATUSES: [&str; 4] = ["online", "idle", "dnd", "invisible"];
const LIMIT: usize = 128;
const DURATIONS: [(u64, &str, &str); 9] = [
    (0, "Até eu mudar", "Não limpar"),
    (15, "Por 15 minutos", "15 minutos"),
    (30, "Por 30 minutos", "30 minutos"),
    (60, "Por 1 hora", "1 hora"),
    (180, "Por 3 horas", "3 horas"),
    (240, "Por 4 horas", "4 horas"),
    (480, "Por 8 horas", "8 horas"),
    (1440, "Por 24 horas", "24 horas"),
    (4320, "Por 3 dias", "3 dias"),
];

#[derive(Default)]
pub struct StatusMenu {
    card: bool,
    presence: bool,
    duration: Option<&'static str>,
    editor: Option<Editor>,
    wanted: Option<Change>,
    sending: Option<Change>,
    reset: Option<Timestamp>,
    expired_custom: Option<Timestamp>,
    trouble: Option<String>,
}

struct Editor {
    text: TextEdit,
    emoji: String,
    emoji_id: String,
    minutes: u64,
    choices: SelectState,
    opened: Timestamp,
    picker: bool,
    saving: bool,
    trouble: Option<String>,
}

impl Editor {
    fn new(status: Option<&CustomStatus>, now: Timestamp) -> Self {
        Self {
            text: TextEdit::new(status.map_or("", |s| &s.text)),
            emoji: status.map_or_else(String::new, |s| s.emoji.clone()),
            emoji_id: status.map_or_else(String::new, |s| s.emoji_id.clone()),
            minutes: status.map_or(1440, |s| match s.until.parse::<Timestamp>() {
                Ok(end) => {
                    let seconds = (end - now).as_secs();
                    DURATIONS[1..]
                        .iter()
                        .find(|(minutes, _, _)| *minutes as i64 * 60 + 60 >= seconds)
                        .map_or(4320, |(minutes, _, _)| *minutes)
                }
                Err(_) => 0,
            }),
            choices: SelectState::default(),
            opened: now,
            picker: false,
            saving: false,
            trouble: None,
        }
    }

    fn draft(&self) -> CustomStatus {
        CustomStatus {
            text: self.text.text.trim().to_owned(),
            emoji: self.emoji.clone(),
            emoji_id: self.emoji_id.clone(),
            until: String::new(),
        }
    }

    fn clear(&mut self) {
        self.text.clear();
        self.emoji.clear();
        self.emoji_id.clear();
    }

    fn limit_text(&mut self) {
        let mut len = 0;
        if let Some((end, _)) = self.text.text.char_indices().find(|&(_, ch)| {
            len += ch.len_utf16();
            len > LIMIT
        }) {
            self.text.replace_text(self.text.text[..end].to_owned());
        }
    }
}

impl StatusMenu {
    pub fn sample(&mut self, presence: bool, duration: bool) {
        self.card = true;
        self.presence = presence;
        self.duration = duration.then_some("idle");
    }

    pub fn close_card(&mut self) {
        self.card = false;
        self.close_presence();
    }

    fn close_presence(&mut self) {
        self.presence = false;
        self.duration = None;
    }

    pub fn sync(&mut self, own: &Own) {
        if self.sending.is_none() && self.wanted.as_ref().is_some_and(|c| is_current(c, own)) {
            self.wanted = None;
        }
        if own.status_until.parse::<Timestamp>().ok() != self.reset {
            self.reset = None;
        }
        if own.custom.until.parse::<Timestamp>().ok() != self.expired_custom {
            self.expired_custom = None;
        }
    }
}

fn is_current(change: &Change, own: &Own) -> bool {
    let Change::Status { status, resets_at } = change else {
        return false;
    };
    own.status == *status
        && match resets_at {
            Some(at) => at.parse::<Timestamp>().ok() == own.status_until.parse().ok(),
            None => own.status_until.is_empty(),
        }
}

fn expires(now: Timestamp, minutes: u64) -> Option<Timestamp> {
    (minutes != 0).then(|| now + SignedDuration::from_secs(minutes as i64 * 60))
}

fn has_custom(status: &CustomStatus) -> bool {
    !(status.text.is_empty() && status.emoji.is_empty() && status.emoji_id.is_empty())
}

fn fallback(own: &Own) -> &str {
    if own.status_after.is_empty() {
        "online"
    } else {
        &own.status_after
    }
}

impl State {
    pub fn status(&self) -> Option<&str> {
        let own = self.own.as_ref()?;
        if let Some(Change::Status { status, resets_at }) = &self.status_menu.wanted {
            return Some(
                if resets_at
                    .as_deref()
                    .and_then(|until| until.parse::<Timestamp>().ok())
                    .is_some_and(|end| end <= Timestamp::now())
                {
                    "online"
                } else {
                    status
                },
            );
        }
        Some(
            if own
                .status_until
                .parse::<Timestamp>()
                .is_ok_and(|end| end <= Timestamp::now())
            {
                fallback(own)
            } else {
                &own.status
            },
        )
    }

    pub fn custom_status(&self) -> Option<&CustomStatus> {
        let status = &self.own.as_ref()?.custom;
        (has_custom(status)
            && !status
                .until
                .parse::<Timestamp>()
                .is_ok_and(|end| end <= Timestamp::now()))
        .then_some(status)
    }

    pub(crate) fn set_status(&mut self, status: &str, minutes: u64) {
        let change = Change::Status {
            status: status.to_owned(),
            resets_at: expires(Timestamp::now(), minutes).map(|at| at.to_string()),
        };
        self.status_menu.trouble = None;
        self.status_menu.close_card();
        self.status_menu.wanted = Some(change.clone());
        if self.status_menu.sending.is_none() {
            self.status_menu.sending = Some(change.clone());
            self.change(change);
        }
    }

    pub fn status_changed(&mut self, change: &Change, result: Result<(), NetError>) {
        match change {
            Change::Status { .. } if self.status_menu.sending.as_ref() == Some(change) => {
                self.status_menu.sending = None;
                if let Some(next) = &self.status_menu.wanted
                    && next != change
                {
                    let next = next.clone();
                    self.status_menu.sending = Some(next.clone());
                    self.change(next);
                } else if let Err(error) = result {
                    self.status_menu.wanted = None;
                    self.status_menu.trouble = Some(compose::explain(&error));
                } else if self.own.as_ref().is_some_and(|own| is_current(change, own)) {
                    self.status_menu.wanted = None;
                }
            }
            Change::Custom(_) => {
                if let Some(editor) = self.status_menu.editor.as_mut() {
                    if let Err(error) = result {
                        editor.saving = false;
                        editor.trouble = Some(compose::explain(&error));
                    } else {
                        self.status_menu.editor = None;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn poll_status(&mut self, tx: &mut Tx) -> bool {
        let Some(own) = &self.own else { return false };
        let now = Timestamp::now();
        for end in [&own.status_until, &own.custom.until] {
            if let Ok(end) = end.parse::<Timestamp>()
                && end > now
            {
                tx.wake_at_unix(end.as_millisecond().saturating_add(1));
            }
        }
        let custom = own
            .custom
            .until
            .parse::<Timestamp>()
            .ok()
            .filter(|&end| end <= now);
        let repaint = self.status_menu.expired_custom != custom;
        self.status_menu.expired_custom = custom;
        if self.status_menu.sending.is_none()
            && matches!(
                self.session,
                Session::SignedIn {
                    link: crate::session::Link::Live(_),
                    ..
                }
            )
            && let Ok(end) = own.status_until.parse::<Timestamp>()
            && end <= now
            && self.status_menu.reset != Some(end)
        {
            let status = fallback(own).to_owned();
            self.status_menu.reset = Some(end);
            self.set_status(&status, 0);
            return true;
        }
        repaint
    }

    pub fn edit_custom_status(&mut self) {
        self.status_menu.close_card();
        self.status_menu.editor = Some(Editor::new(self.custom_status(), Timestamp::now()));
    }

    fn save_custom_status(&mut self) {
        let Some(editor) = self
            .status_menu
            .editor
            .as_mut()
            .filter(|editor| !editor.saving)
        else {
            return;
        };
        let mut draft = editor.draft();
        if has_custom(&draft) {
            draft.until = expires(Timestamp::now(), editor.minutes)
                .map_or_else(String::new, |at| at.to_string());
        }
        editor.saving = true;
        editor.trouble = None;
        self.change(Change::Custom(draft));
    }

    pub fn toggle_status_card(&mut self) {
        if self.status_menu.card {
            self.status_menu.close_card();
        } else {
            self.status_menu.card = true;
            self.show_avatars();
        }
    }

    fn editor(&mut self) -> &mut Editor {
        self.status_menu
            .editor
            .as_mut()
            .expect("custom status editor is open")
    }

    fn dismiss_status_editor(&mut self) {
        if !self.editor().saving {
            self.status_menu.editor = None;
        }
    }

    pub fn status_assets(&self, user: &User) -> Vec<Asset> {
        if !self.status_menu.card && self.status_menu.editor.is_none() {
            return vec![];
        }
        let mut assets: Vec<_> = banner_asset(self, user).into_iter().collect();
        for id in self
            .custom_status()
            .map(|status| status.emoji_id.as_str())
            .into_iter()
            .chain(
                self.status_menu
                    .editor
                    .as_ref()
                    .map(|editor| editor.emoji_id.as_str()),
            )
        {
            assets.extend(avatars::emoji_asset_for(self, id));
        }
        assets
    }
}

pub fn status_name(status: &str) -> &'static str {
    match status {
        "online" => "Online",
        "idle" => "Inativo",
        "dnd" => "Não perturbe",
        "invisible" => "Invisível",
        _ => "Offline",
    }
}

pub fn status_dot(status: &str, size: f32, k: &Kit) -> El {
    let mark = el().size(size, size).radius(size / 2.);
    match status {
        "online" => mark.fill(crate::theme::online(k)),
        "idle" => mark.fill(Color::srgb(0xf5b818)).child(
            el().size(size * 0.72, size * 0.72)
                .radius(size / 2.)
                .fill(k.c.bg_deep)
                .pin(Some(0.), Some(0.), None, None),
        ),
        "dnd" => mark.fill(crate::theme::badge_red(k)).child(
            el().size(size * 0.56, size * 0.16)
                .radius(1.)
                .fill(k.c.bg_deep)
                .pin(Some(size * 0.22), Some(size * 0.42), None, None),
        ),
        _ => mark.border(size * 0.23, k.c.icon_muted),
    }
}

fn banner_asset(s: &State, user: &User) -> Option<Asset> {
    let own = s.own.as_ref()?;
    (!own.banner.is_empty()).then(|| Asset::Banner {
        user: user.id.clone(),
        community: None,
        hash: own.banner.clone(),
    })
}

fn accent(s: &State, k: &Kit) -> Color {
    s.own
        .as_ref()
        .and_then(|own| own.accent)
        .map_or(k.c.bg_accent, |rgb| Color::srgb(rgb as u32))
}

fn banner(s: &State, user: &User, k: &Kit) -> El {
    let mut banner = el().h(104.).w_full().fill(accent(s, k));
    if let Some(image) = banner_asset(s, user).and_then(|asset| s.avatars.get(&asset)) {
        banner = banner.pixels_fit(image.pixels(), SurfaceFit::Fill);
    }
    banner
}

fn tag(user: &User) -> String {
    user.discriminator
        .as_deref()
        .filter(|tag| !tag.is_empty())
        .map_or_else(
            || user.username.clone(),
            |tag| format!("{}#{tag}", user.username),
        )
}

fn glyph(glyph: &'static rune::Icon, size: f32, k: &Kit) -> El {
    icon(glyph, size).color(k.c.icon_base)
}

fn action(key: &str, label: &str, k: &Kit) -> El {
    row()
        .key(key)
        .label(label)
        .gap(10.)
        .min_h(32.)
        .w_full()
        .items_center()
        .px(10.)
        .py(6.)
        .radius(6.)
        .hover(k.c.layer_03)
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
}

fn icon_action(key: &str, label: &str, content: El, k: &Kit) -> El {
    row()
        .key(key)
        .label(label)
        .size(30., 30.)
        .center()
        .radius(6.)
        .hover(k.c.layer_03)
        .focusable(true)
        .focus_ring(2., 0., k.c.border_focus)
        .child(content)
}

fn primary(key: &str, label: &str, with_icon: bool, k: &Kit) -> El {
    let mut button = action(key, label, k)
        .center()
        .fill(k.c.bg_accent)
        .hover(k.c.bg_accent.alpha(0.86));
    let white = Color::srgb(0xffffff);
    if with_icon {
        button = button.child(icon(&glyphs::PENCIL_SIMPLE, 16.).color(white));
    }
    button.child(text(label).font(k.ty.ui_medium).color(white))
}

fn emoji(s: &State, name: &str, id: &str, k: &Kit) -> El {
    if name.is_empty() && id.is_empty() {
        return glyph(&glyphs::SMILEY_FILL, 16., k);
    }
    avatars::emoji(s, avatars::emoji_asset_for(s, id), 18., Playback::Still)
        .unwrap_or_else(|| text(name).font(k.ty.ui).color(k.c.text_base))
}

fn identity(s: &State, user: &User, copy: bool, status: &str, k: &Kit) -> El {
    let mut handle = row().gap(2.).items_center().child(
        text(tag(user))
            .font(k.ty.small)
            .color(k.c.text_muted)
            .truncate(),
    );
    if copy {
        let tag = tag(user);
        handle = handle.child(
            icon_action(
                "copy-username",
                "Copiar nome de usuário",
                glyph(COPY, 14., k),
                k,
            )
            .size(22., 22.)
            .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(tag.clone())),
        );
    }
    let face = col()
        .size(84., 84.)
        .radius(42.)
        .fill(k.c.bg_deep)
        .center()
        .pin(Some(12.), Some(56.), None, None)
        .child(avatars::face(
            s,
            avatars::account_asset(user),
            user.display_name(),
            76.,
            k,
        ))
        .child(
            col()
                .size(23., 23.)
                .radius(11.5)
                .fill(k.c.bg_deep)
                .center()
                .pin(None, None, Some(3.), Some(3.))
                .child(status_dot(status, 16., k)),
        );
    col()
        .w_full()
        .child(banner(s, user, k))
        .child(
            col()
                .pt(44.)
                .px(16.)
                .min_w(0.)
                .child(
                    text(user.display_name())
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(handle),
        )
        .child(face)
}

fn custom_line(s: &State, status: Option<&CustomStatus>, k: &Kit) -> El {
    let placeholder = "Definir um status personalizado";
    let (label, name, id) = status.map_or((placeholder, "", ""), |status| {
        (
            status.text.as_str(),
            status.emoji.as_str(),
            status.emoji_id.as_str(),
        )
    });
    row()
        .min_h(30.)
        .min_w(0.)
        .gap(6.)
        .items_center()
        .child(emoji(s, name, id, k))
        .child(
            text(label)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        )
}

fn card(s: &State, user: &User, status: &str, k: &Kit) -> El {
    let id = user.id.clone();
    col()
        .w_full()
        .radius(9.)
        .clip_rounded(9.)
        .fill(k.c.bg_deep)
        .border(1., accent(s, k))
        .child(identity(s, user, true, status, k))
        .child(
            col()
                .px(12.)
                .py(8.)
                .gap(10.)
                .child(
                    action("edit-custom-status", "Definir um status personalizado", k)
                        .px(4.)
                        .py(0.)
                        .on_press(|s: &mut State, _: &mut Tx| s.edit_custom_status())
                        .child(custom_line(s, s.custom_status(), k)),
                )
                .child(
                    col()
                        .padding(4.)
                        .radius(10.)
                        .fill(k.c.bg_base)
                        .child(
                            action(CURRENT, status_name(status), k)
                                .on_hover(|s: &mut State| s.status_menu.presence = true)
                                .on_press(|s: &mut State, _: &mut Tx| s.status_menu.presence = true)
                                .child(status_dot(status, 14., k))
                                .child(
                                    text(status_name(status))
                                        .font(k.ty.ui_medium)
                                        .color(k.c.text_base)
                                        .grow(1.),
                                )
                                .child(glyph(&glyphs::CARET_RIGHT, 14., k)),
                        )
                        .child(
                            action("copy-user-id", "Copiar ID de usuário", k)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    tx.copy(id.clone());
                                    s.status_menu.close_card();
                                })
                                .child(glyph(&ID, 16., k))
                                .child(
                                    text("Copiar ID de usuário")
                                        .font(k.ty.ui_medium)
                                        .color(k.c.text_base),
                                ),
                        ),
                )
                .child(
                    primary("footer-edit-profile", "Editar perfil", true, k)
                        .on_press(|s: &mut State, _: &mut Tx| s.open_tab(Tab::Profile)),
                )
                .children(
                    s.status_menu
                        .trouble
                        .as_ref()
                        .map(|error| text(error).font(k.ty.small).color(k.c.danger.icon)),
                ),
        )
}

fn presence_options(k: &Kit) -> El {
    let mut menu = col();
    for status in STATUSES {
        let label = status_name(status);
        let subtitle = match status {
            "dnd" => Some("Você não receberá notificações no computador"),
            "invisible" => Some("Você aparecerá offline"),
            _ => None,
        };
        let mut option = action(status, label, k)
            .on_hover(move |s: &mut State| {
                s.status_menu.duration = (status != "online").then_some(status)
            })
            .on_press(move |s: &mut State, _: &mut Tx| s.set_status(status, 0))
            .child(status_dot(status, 14., k))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .child(text(label).font(k.ty.ui_medium).color(k.c.text_base))
                    .children(
                        subtitle
                            .map(|line| text(line).font(k.ty.small).color(k.c.text_muted).wrap()),
                    ),
            );
        if status != "online" {
            option = option.child(
                icon_action(
                    &format!("{status}-duration"),
                    "Duração",
                    glyph(&glyphs::CARET_RIGHT, 14., k),
                    k,
                )
                .on_press(move |s: &mut State, _: &mut Tx| s.status_menu.duration = Some(status)),
            );
        }
        menu = menu.child(option);
    }
    menu
}

fn duration_options(status: &'static str, k: &Kit) -> El {
    DURATIONS.iter().fold(col(), |menu, &(minutes, label, _)| {
        menu.child(
            action(&format!("presence-for-{minutes}"), label, k)
                .on_press(move |s: &mut State, _: &mut Tx| s.set_status(status, minutes))
                .child(text(label).font(k.ty.ui).color(k.c.text_base)),
        )
    })
}

fn expiration_label(label: &str, minutes: u64, now: Timestamp) -> String {
    let Some(end) = expires(now, minutes) else {
        return label.to_owned();
    };
    let local = jiff::tz::TimeZone::system();
    let now = local.to_datetime(now);
    let end = local.to_datetime(end);
    let day = if end.date() == now.date() {
        "hoje".to_owned()
    } else if now.date().tomorrow().ok() == Some(end.date()) {
        "amanhã".to_owned()
    } else {
        end.strftime("%d/%m").to_string()
    };
    format!("{label} ({day} às {})", end.strftime("%H:%M"))
}

fn editor_overlay(
    s: &State,
    user: &User,
    status: &str,
    k: &Kit,
    cx: &Cx<State>,
    layer: &mut Vec<El>,
) {
    let Some(editor) = &s.status_menu.editor else {
        return;
    };
    let draft = editor.draft();
    let mut preview = col()
        .w(296.)
        .max_w((cx.window_width() - 56.).max(0.))
        .min_h(228.)
        .radius(8.)
        .clip_rounded(8.)
        .fill(k.c.bg_deep)
        .border(1., accent(s, k))
        .child(identity(s, user, false, status, k));
    if has_custom(&draft) {
        preview = preview.child(col().px(16.).child(custom_line(s, Some(&draft), k)));
    }
    let field = TextInput::new(&editor.text)
        .height(40.)
        .width(None)
        .max_len(LIMIT)
        .placeholder("O que está acontecendo?")
        .label("O que está acontecendo?")
        .on_edit(|s: &mut State| &mut s.editor().text)
        .on_change(|s: &mut State, _| s.editor().limit_text())
        .build(k)
        .key("custom-status-text")
        .grow(1.);
    let input = row()
        .items_center()
        .radius(8.)
        .fill(k.c.layer_02)
        .px(4.)
        .child(
            icon_action(
                EMOJI,
                if editor.emoji.is_empty() && editor.emoji_id.is_empty() {
                    "Escolha um emoji"
                } else {
                    "Alterar emoji"
                },
                emoji(s, &editor.emoji, &editor.emoji_id, k),
                k,
            )
            .on_press(|s: &mut State, _: &mut Tx| {
                s.editor().picker = !s.editor().picker;
            }),
        )
        .child(field);
    let input = if !editor.text.text.is_empty() || has_custom(&draft) {
        input.child(
            icon_action(
                "clear-custom-status",
                "Limpar status personalizado",
                glyph(CLOSE, 15., k),
                k,
            )
            .on_press(|s: &mut State, _: &mut Tx| s.editor().clear()),
        )
    } else {
        input
    };
    let choices = DURATIONS.iter().map(|&(minutes, _, label)| {
        SelectOption::new(
            minutes.to_string(),
            expiration_label(label, minutes, editor.opened),
        )
    });
    let selector = Select::options("custom-status-expiration", choices)
        .label("Limpar depois de")
        .current(Some(&editor.minutes.to_string()))
        .appearance(SelectAppearance::Field)
        .fill()
        .max_height(320.)
        .open_state(&editor.choices, |s: &mut State| &mut s.editor().choices)
        .on_choose(|s: &mut State, id, _| {
            if let Ok(minutes) = id.parse() {
                s.editor().minutes = minutes;
            }
        });
    let mut dropdown = vec![];
    let trigger = selector.build(k, &mut dropdown);
    let title = "Definir seu status";
    Dialog::new("custom-status")
        .open(true)
        .label(title)
        .scrim(col().fill(Color::srgb(0).alpha(0.78)))
        .layer_box(col().center())
        .content_key("custom-status-panel")
        .on_close(State::dismiss_status_editor)
        .content(
            col()
                .w(446.)
                .max_w((cx.window_width() - 24.).max(0.))
                .padding(16.)
                .radius(8.)
                .fill(k.c.page)
                .border(1., k.c.border_base)
                .gap(14.)
                .child(
                    row()
                        .items_center()
                        .child(
                            text(title)
                                .font(k.ty.body_medium)
                                .color(k.c.text_base)
                                .grow(1.),
                        )
                        .child(
                            icon_action("close-custom-status", "Fechar", glyph(CLOSE, 18., k), k)
                                .on_press(|s: &mut State, _: &mut Tx| s.dismiss_status_editor()),
                        ),
                )
                .child(row().center().child(preview))
                .child(
                    col()
                        .gap(5.)
                        .child(
                            row().justify_end().child(
                                text(format!(
                                    "{}/{LIMIT}",
                                    editor.text.text.encode_utf16().count()
                                ))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                            ),
                        )
                        .child(input),
                )
                .child(
                    col()
                        .pt(14.)
                        .gap(5.)
                        .child(
                            text("Limpar depois de")
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        )
                        .child(trigger.h(42.)),
                )
                .children(
                    editor
                        .trouble
                        .as_ref()
                        .map(|error| text(error).font(k.ty.small).color(k.c.danger.icon)),
                )
                .child(
                    primary(
                        "save-custom-status",
                        if editor.saving {
                            "Atualizando…"
                        } else {
                            "Atualizar meu status"
                        },
                        false,
                        k,
                    )
                    .on_press(|s: &mut State, _: &mut Tx| s.save_custom_status()),
                ),
        )
        .build(layer);
    layer.extend(dropdown);
    if editor.picker {
        let (width, picker) = compose::emoji_panel(
            s,
            k,
            420_f32.min(cx.window_width() - 24.),
            400_f32.min(cx.window_height() - 32.),
            Playback::Still,
            |s: &mut State, _: &mut Tx, emoji| {
                let editor = s.editor();
                editor.emoji = emoji.name;
                editor.emoji_id = emoji.id;
                editor.picker = false;
                s.show_avatars();
            },
            |s| s.editor().picker = false,
        );
        Popover::new("custom-status-emoji-picker")
            .open(true)
            .anchor_key(EMOJI)
            .placement(Placement::TopStart)
            .width(width)
            .padding(0.)
            .child(picker)
            .on_close(|s: &mut State| s.editor().picker = false)
            .build_overlay(k, layer);
    }
}

pub fn overlay(s: &State, user: &User, online: bool, k: &Kit, cx: &Cx<State>, layer: &mut Vec<El>) {
    let status = if online {
        s.status().unwrap_or("online")
    } else {
        "offline"
    };
    if s.status_menu.card {
        Popover::new(CARD)
            .open(true)
            .anchor_key("account")
            .focus_return_key("account-profile")
            .content_key(CARD)
            .label("Menu do usuário")
            .placement(Placement::TopStart)
            .width(304.)
            .padding(0.)
            .gutter(6.)
            .exclude_dismiss_keys(["account-profile", PRESENCE, DURATION])
            .non_blocking_dismiss(true)
            .close_on_escape(!s.status_menu.presence)
            .child(card(s, user, status, k))
            .on_close(|s: &mut State| s.status_menu.close_card())
            .build_overlay(k, layer);
        if s.status_menu.presence {
            Popover::new(PRESENCE)
                .open(true)
                .anchor_key(CARD)
                .content_key(PRESENCE)
                .label("Status")
                .placement(Placement::RightEnd)
                .width(278.)
                .padding(4.)
                .gutter(8.)
                .exclude_dismiss_keys([CARD, DURATION])
                .non_blocking_dismiss(true)
                .close_on_escape(s.status_menu.duration.is_none())
                .child(presence_options(k))
                .on_close(|s: &mut State| s.status_menu.close_presence())
                .build_overlay(k, layer);
        }
        if let Some(status) = s.status_menu.duration {
            Popover::new(DURATION)
                .open(true)
                .anchor_key(status)
                .content_key(DURATION)
                .label("Duração")
                .placement(Placement::RightEnd)
                .width(220.)
                .padding(4.)
                .gutter(7.)
                .exclude_dismiss_keys([CARD, PRESENCE])
                .non_blocking_dismiss(true)
                .child(duration_options(status, k))
                .on_close(|s: &mut State| s.status_menu.duration = None)
                .build_overlay(k, layer);
        }
    }
    editor_overlay(s, user, status, k, cx, layer);
}
