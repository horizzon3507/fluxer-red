//! The account's status, its profile and its name in each community.

use fluxer_red_net::{Change, CustomStatus, NetError, Own, Rules, Volume};
use jiff::Timestamp;
use rune::{Color, El, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, Select, SelectAppearance, SelectOption, SelectState,
    TextArea, TextInput,
};

use crate::{app::State, avatars, compose, session::Session};

use super::{
    divider, field, heading, hint,
    loudness::{self, Picker},
};

const CUSTOM_LIMIT: usize = 128;
const NAME_LIMIT: usize = 32;
const PRONOUNS_LIMIT: usize = 40;
const BIO_LIMIT: usize = 320;

/// The ID of the option for direct messages. No community has it.
const DIRECT: &str = "direct";

const STATUSES: [&str; 4] = ["online", "idle", "dnd", "invisible"];

/// A text being changed, and the one the server has.
#[derive(Debug, Default)]
struct Draft {
    edit: TextEdit,
    saved: String,
}

impl Draft {
    /// Takes in what the server has now, unless the person was writing something else.
    fn sync(&mut self, now: &str) {
        let settled = now != self.saved && (!self.changed() || self.words() == now);
        if self.edit.text == self.saved || settled {
            self.edit = TextEdit::new(now);
        }
        self.saved = now.to_owned();
    }

    fn words(&self) -> &str {
        self.edit.text.trim()
    }

    fn changed(&self) -> bool {
        self.words() != self.saved
    }
}

#[derive(Debug, Default)]
pub struct Form {
    custom: Draft,
    name: Draft,
    pronouns: Draft,
    bio: Draft,
    nick: Draft,
    /// The community of the nickname on the screen.
    pub place: Option<String>,
    pub places: SelectState,
    profile_types: SelectState,
    pub loudness: Picker,
    /// The status just chosen, until the server says it.
    status: Option<String>,
    /// What the server didn't answer yet.
    sent: Vec<Change>,
    trouble: Option<String>,
}

impl Form {
    pub fn sync(&mut self, own: &Own) {
        if !self.sending_status() {
            self.status = None;
        }
        self.custom.sync(&own.custom.text);
        self.name.sync(&own.name);
        self.pronouns.sync(&own.pronouns);
        self.bio.sync(&own.bio);
        self.sync_nick(own);
        self.loudness.sync(own);
    }

    #[cfg(test)]
    pub fn sent(&self) -> &[Change] {
        &self.sent
    }

    fn sending_status(&self) -> bool {
        let mut sent = self.sent.iter();
        sent.any(|change| matches!(change, Change::Status(_)))
    }

    fn sync_nick(&mut self, own: &Own) {
        let nick = self.place.as_ref().and_then(|id| own.nicks.get(id));
        self.nick.sync(nick.map_or("", String::as_str));
    }

    fn open(&mut self, place: String, own: &Own) {
        if self.place.as_ref() != Some(&place) {
            self.place = Some(place);
            self.nick = Draft::default();
            self.loudness.moved();
            self.sync_nick(own);
            self.trouble = None;
        }
    }

    /// What the button would send.
    fn changes(&self, own: &Own) -> Vec<Change> {
        let mut changes = vec![];
        if self.custom.changed() {
            let custom = match self.custom.words() {
                "" => CustomStatus::default(),
                text => CustomStatus {
                    text: text.into(),
                    // The server refuses a time that is over.
                    until: Some(own.custom.until.clone())
                        .filter(|until| until.parse().is_ok_and(|end| Timestamp::now() < end))
                        .unwrap_or_default(),
                    ..own.custom.clone()
                },
            };
            changes.push(Change::Custom(custom));
        }
        if self.name.changed() || self.pronouns.changed() || self.bio.changed() {
            changes.push(Change::Profile {
                name: self.name.words().into(),
                pronouns: self.pronouns.words().into(),
                bio: self.bio.words().into(),
            });
        }
        changes
    }
}

impl State {
    pub fn on_own(&mut self, own: Own) {
        if let Session::SignedIn { account, .. } = &mut self.session {
            account.user.username.clone_from(&own.username);
            account.user.global_name = Some(own.name.clone()).filter(|name| !name.is_empty());
            account.user.avatar = Some(own.avatar.clone()).filter(|hash| !hash.is_empty());
        }
        self.settings.form.sync(&own);
        if self.own.as_ref().map_or_else(
            || own.rules.values().any(|r| !r.channels.is_empty()),
            |old| {
                old.rules
                    .iter()
                    .filter_map(|(id, r)| (!r.channels.is_empty()).then_some((id, &r.channels)))
                    .ne(own.rules.iter().filter_map(|(id, r)| {
                        (!r.channels.is_empty()).then_some((id, &r.channels))
                    }))
            },
        ) {
            self.channel_rules_revision += 1;
        }
        self.own = Some(own);
        self.show_avatars();
    }

    pub fn change(&mut self, change: Change) {
        if let (
            Some(service),
            Session::SignedIn {
                attempt, account, ..
            },
        ) = (&mut self.service, &self.session)
        {
            service.change(*attempt, account.token.clone(), change.clone());
        }
        self.settings.form.trouble = None;
        self.settings.form.sent.push(change);
    }

    pub fn on_changed(&mut self, change: &Change, result: Result<(), NetError>) {
        let form = &mut self.settings.form;
        if let Some(at) = form.sent.iter().position(|sent| sent == change) {
            form.sent.remove(at);
        }
        if let Err(error) = &result {
            if matches!(change, Change::Volume { .. } | Change::Channels { .. }) {
                form.loudness.failed();
            }
            form.trouble = Some(compose::explain(error));
        }
        if let Change::Status(sent) = change {
            let known = self.own.as_ref().is_some_and(|own| own.status == *sent);
            match form.status.clone() {
                Some(next) if next != *sent => self.change(Change::Status(next)),
                _ if known || result.is_err() => form.status = None,
                _ => {}
            }
        }
    }

    /// The status to show: the one just chosen, or the one the server has.
    pub fn status(&self) -> Option<&str> {
        let own = self.own.as_ref()?;
        let over = own
            .status_until
            .parse::<Timestamp>()
            .is_ok_and(|end| end <= Timestamp::now());
        let now = match own.status_after.as_str() {
            _ if !over => &own.status,
            "" => "online",
            after => after,
        };
        Some(self.settings.form.status.as_deref().unwrap_or(now))
    }

    fn set_status(&mut self, status: &str) {
        if self.status() != Some(status) {
            let form = &mut self.settings.form;
            form.status = Some(status.to_owned());
            // Two at once could arrive in the other order. `on_changed` sends the last choice.
            if !form.sending_status() {
                self.change(Change::Status(status.to_owned()));
            }
        }
    }

    fn save_profile(&mut self) {
        let form = &self.settings.form;
        let Some(own) = self.own.as_ref().filter(|_| form.sent.is_empty()) else {
            return;
        };
        for change in form.changes(own) {
            self.change(change);
        }
    }

    fn save_nick(&mut self) {
        let form = &self.settings.form;
        if form.sent.is_empty()
            && form.nick.changed()
            && let Some(community) = form.place.clone()
        {
            let nick = form.nick.words().to_owned();
            self.change(Change::Nick { community, nick });
        }
    }

    pub fn choose_place(&mut self, id: &str) {
        if let Some(own) = &self.own {
            self.settings.form.open(id.to_owned(), own);
        }
    }

    /// The community on the screen, or the first one.
    pub fn default_place(&mut self) {
        let Some(directory) = self.directory() else {
            return;
        };
        let listed = |id: &&String| {
            // Empty for the direct messages.
            id.is_empty() || directory.communities.iter().any(|c| c.id == **id)
        };
        let known = self.settings.form.place.as_ref().filter(listed);
        let place = known
            .or_else(|| self.home.community(directory).map(|c| &c.id))
            .or_else(|| directory.communities.first().map(|c| &c.id))
            .cloned();
        match place {
            Some(place) => self.choose_place(&place),
            None => self.choose_place(""),
        }
    }
}

pub fn status_name(status: &str) -> &'static str {
    match status {
        "idle" => "Inativo",
        "dnd" => "Não perturbe",
        "invisible" => "Invisível",
        _ => "Online",
    }
}

pub fn status_dot(status: &str, k: &Kit) -> El {
    let dot = row().w(8.0).h(8.0).radius(4.0).shrink_by(0.0);
    let filled = |color: Color| dot.fill(color);
    match status {
        "idle" => filled(k.c.warning.icon),
        "dnd" => filled(crate::theme::badge_red(k)),
        "invisible" | "offline" => row()
            .w(8.0)
            .h(8.0)
            .radius(4.0)
            .shrink_by(0.0)
            .border(1.5, k.c.text_muted),
        _ => filled(crate::theme::online(k)),
    }
    .a11y_hidden()
}

fn status_options(current: &str, k: &Kit) -> El {
    let mut options = col().w_full().gap(6.);
    for (i, pair) in STATUSES.chunks(2).enumerate() {
        let mut line = row().w_full().gap(6.);
        for (j, &status) in pair.iter().enumerate() {
            let active = current == status;
            let name = status_name(status);
            let item = row()
                .key(format!("status-{}", 2 * i + j))
                .grow(1.)
                .min_w(0.)
                .px(10.)
                .py(7.)
                .items_center()
                .gap(8.)
                .radius(8.)
                .focus_ring(2., -2., k.c.border_focus)
                .border(
                    1.,
                    if active {
                        k.c.bg_accent
                    } else {
                        k.c.border_base
                    },
                )
                .fill(if active { k.c.layer_03 } else { k.c.layer_01 })
                .hover(k.c.layer_02)
                .child(status_dot(status, k))
                .child(
                    text(name)
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .grow(1.)
                        .min_w(0.)
                        .wrap(),
                );
            line = line.child(
                rune_kit::headless::Button::new(item)
                    .label(name)
                    .pressed(active)
                    .on_press(move |s: &mut State, _: &mut Tx| s.set_status(status))
                    .build(),
            );
        }
        options = options.child(line);
    }
    options
}

fn identity(s: &State, size: f32, k: &Kit) -> (El, String) {
    let (asset, name) = match &s.session {
        Session::SignedIn { account, .. } => (
            avatars::account_asset(&account.user),
            account.user.display_name(),
        ),
        _ => (None, "Perfil"),
    };
    (avatars::face(s, asset, name, size, k), name.to_owned())
}

pub fn shortcut(s: &State, active: bool, k: &Kit) -> El {
    let (face, name) = identity(s, 40., k);
    let mut button = row()
        .key(format!("settings-tabs-{}", super::Tab::Profile as usize))
        .w_full()
        .padding(7.)
        .gap(10.)
        .items_center()
        .radius(8.)
        .focus_ring(2., -2., k.c.border_focus)
        .child(
            face.child(status_dot(s.status().unwrap_or("online"), k).pin(
                None,
                None,
                Some(0.),
                Some(0.),
            )),
        )
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(
                    text(name)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    row()
                        .items_center()
                        .gap(4.)
                        .child(rune::icon(&crate::profile::PENCIL, 12.).color(k.c.text_muted))
                        .child(
                            text("Editar seu perfil")
                                .font(k.ty.small_medium)
                                .color(k.c.text_base),
                        ),
                ),
        );
    if active {
        button = button.fill(k.c.layer_03);
    }
    col().w_full().pb(12.).child(
        rune_kit::headless::Button::new(button.hover(k.c.layer_03))
            .label("Editar seu perfil")
            .pressed(active)
            .on_press(|s: &mut State, _: &mut Tx| s.open_tab(super::Tab::Profile))
            .build(),
    )
}

pub fn message_preview(s: &State, k: &Kit) -> El {
    let now = Timestamp::now();
    let density = s.prefs.now.density;
    let compact = density == crate::prefs::Density::Compact;
    let hide_avatar = compact && !s.prefs.now.show_compact_avatars;
    let face_size = if compact { 16. } else { 40. };
    let group = |when: Timestamp, lines: &[&str]| {
        let (face, name) = identity(s, face_size, k);
        let face = if hide_avatar { rune::el().w(0.) } else { face };
        let time = when.to_zoned_datetime(s.zone.clone());
        let mut messages = col()
            .min_w(0.)
            .grow(1.)
            .gap(if compact { 1. } else { 6. })
            .child(
                row()
                    .items_center()
                    .gap(6.)
                    .child(
                        text(name)
                            .font(k.ty.body_medium)
                            .color(k.c.text_base)
                            .min_w(0.)
                            .truncate(),
                    )
                    .child(
                        text(format!("Hoje às {:02}:{:02}", time.hour(), time.minute()))
                            .font(k.ty.small)
                            .color(k.c.text_faint)
                            .shrink_by(0.),
                    ),
            );
        for words in lines {
            messages = messages.child(
                text((*words).to_owned())
                    .font(k.ty.body)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap(),
            );
        }
        row()
            .w_full()
            .shrink_by(0.)
            .gap(if hide_avatar { 0. } else { 12. })
            .items_start()
            .child(face)
            .child(messages)
    };
    let bg = k.c.surface_weak;
    col()
        .w_full()
        .h(176.)
        .px(20.)
        .pt(8.)
        .gap(f32::from(s.group_spacing(density)))
        .radius(6.)
        .clip_rounded(6.)
        .border(1., k.c.border_base)
        .fill(bg)
        .child(group(
            now,
            &[
                "É assim que as mensagens aparecem",
                "Com diferentes modos de exibição disponíveis",
                "Personalize o espaçamento e o tamanho",
            ],
        ))
        .child(group(
            now + jiff::SignedDuration::from_secs(600),
            &["Esperando você…"],
        ))
        .child(
            row()
                .pin(Some(0.), None, Some(0.), Some(0.))
                .h(36.)
                .gradient(bg.alpha(0.), bg),
        )
}

fn preview(s: &State, own: &Own, k: &Kit) -> El {
    let form = &s.settings.form;
    let name = match form.name.words() {
        "" => own.username.as_str(),
        name => name,
    };
    crate::profile::settings_preview(s, name, form.bio.words(), form.pronouns.words(), k)
}

pub fn page(s: &State, k: &Kit, width: f32, layer: &mut Vec<El>) -> El {
    let Some(own) = &s.own else {
        return waiting(k);
    };
    let form = &s.settings.form;
    let now = s
        .status()
        .and_then(|now| STATUSES.iter().find(|one| **one == now));
    let line =
        |key: &str, label: &str, draft: &Draft, limit, edit: fn(&mut State) -> &mut TextEdit| {
            Field::new()
                .label(label)
                .control(
                    TextInput::new(&draft.edit)
                        .height(44.)
                        .label(label)
                        .width(None)
                        .max_len(limit)
                        .on_edit(edit)
                        .on_submit(|s: &mut State, _: &mut Tx| s.save_profile())
                        .build(k)
                        .key(key)
                        .border(1., k.c.border_base),
                )
                .build(k)
        };
    let fields = col()
        .gap(20.0)
        .child(line(
            "display-name",
            "Nome de exibição",
            &form.name,
            NAME_LIMIT,
            |s| &mut s.settings.form.name.edit,
        ))
        .child(line(
            "pronouns",
            "Pronomes",
            &form.pronouns,
            PRONOUNS_LIMIT,
            |s| &mut s.settings.form.pronouns.edit,
        ))
        .child(
            Field::new()
                .label("Biografia")
                .control(
                    TextArea::new(&form.bio.edit)
                        .label("Biografia")
                        .width(None)
                        .auto_grow(2, 5)
                        .max_len(BIO_LIMIT)
                        .on_edit(|s: &mut State| &mut s.settings.form.bio.edit)
                        .build(k)
                        .key("bio")
                        .border(1., k.c.border_base),
                )
                .build(k),
        )
        .child(field(
            "Status",
            status_options(now.copied().unwrap_or("online"), k),
            k,
        ))
        .child(line(
            "custom",
            "Status personalizado",
            &form.custom,
            CUSTOM_LIMIT,
            |s| &mut s.settings.form.custom.edit,
        ));
    let card = col()
        .gap(16.)
        .child(
            row().w_full().center().child(
                text("Prévia do perfil")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_muted),
            ),
        )
        .child(preview(s, own, k));
    let editor = if width >= 1024. {
        row()
            .w_full()
            .gap((width * 0.03).clamp(32., 56.))
            .items_start()
            .child(fields.grow(2.).min_w(0.))
            .child(card.w((width * 0.21).min(300.)).shrink_by(0.))
    } else {
        col()
            .w_full()
            .gap(24.)
            .child(fields.w_full())
            .child(card.w_full().max_w(340.))
    };
    let mut page = col().w_full().gap(16.);
    if let Some(directory) = s.directory().filter(|d| !d.communities.is_empty()) {
        let options = std::iter::once(SelectOption::new("global", "Perfil global")).chain(
            directory
                .communities
                .iter()
                .map(|c| SelectOption::new(c.id.clone(), c.name.as_str())),
        );
        let selector = Select::options("profile-type", options)
            .label("Tipo de perfil")
            .current(Some("global"))
            .appearance(SelectAppearance::Field)
            .fill()
            .open_state(&form.profile_types, |s: &mut State| {
                &mut s.settings.form.profile_types
            })
            .on_choose(|s: &mut State, id, _| {
                if id != "global" {
                    s.choose_place(id);
                    s.open_tab(super::Tab::Community);
                }
            })
            .build(k, layer)
            .h(44.)
            .border(1., k.c.border_base);
        page = page
            .child(field("Tipo de perfil", selector, k))
            .child(col().py(18.).w_full().child(divider(k)));
    }
    page.child(heading("Personalização do perfil", k))
        .child(hint(
            "Edite a aparência do seu perfil e veja uma prévia ao vivo",
            k,
        ))
        .child(editor)
}

/// The settings of one community. The list of communities opens over the window, in `layer`.
pub fn community(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let (Some(own), Some(directory)) = (&s.own, s.directory()) else {
        return waiting(k);
    };
    let form = &s.settings.form;
    let Some(place) = &form.place else {
        return waiting(k);
    };
    let direct = SelectOption::new(DIRECT, "Mensagens diretas");
    let options = directory.communities.iter().map(|c| {
        let name = match c.name.as_str() {
            "" => "Comunidade sem nome",
            name => name,
        };
        SelectOption::new(c.id.clone(), name)
    });
    let current = if place.is_empty() { DIRECT } else { place };
    let select = Select::options("place-select", options.chain([direct]))
        .label("Comunidade")
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .fill()
        .open_state(&form.places, |s: &mut State| &mut s.settings.form.places)
        .on_choose(|s: &mut State, id, _| {
            s.choose_place(if id == DIRECT { "" } else { id });
        })
        .build(k, layer)
        .h(44.)
        .border(1., k.c.border_base);
    let mut page = col()
        .w_full()
        .gap(20.0)
        .child(field("Comunidade", select, k))
        .child(divider(k))
        .child(heading("Configurações de notificação", k))
        .children(loudness::view(s, own, place, k, layer));
    if place.is_empty() {
        if let Some(trouble) = &form.trouble {
            page = page.child(trouble_line(trouble, k));
        }
        return page;
    }
    page = page.child(divider(k));
    if own.fixed.contains(place) {
        return page.child(hint("Esta comunidade não deixa você mudar o apelido.", k));
    }
    let name = match own.name.as_str() {
        "" => &own.username,
        name => name,
    };
    page.child(
        Field::new()
            .label("Apelido na comunidade")
            .suffix("Este apelido só ficará visível nesta comunidade")
            .control(
                TextInput::new(&form.nick.edit)
                    .label("Apelido na comunidade")
                    .placeholder(name)
                    .width(None)
                    .max_len(NAME_LIMIT)
                    .on_edit(|s: &mut State| &mut s.settings.form.nick.edit)
                    .on_submit(|s: &mut State, _: &mut Tx| s.save_nick())
                    .build(k)
                    .key("nick")
                    .h(44.)
                    .border(1., k.c.border_base),
            )
            .build(k),
    )
    .child(save(form, form.nick.changed(), |s, _| s.save_nick(), k))
}

pub fn save_bar(s: &State, k: &Kit) -> Option<El> {
    let own = s.own.as_ref()?;
    let form = &s.settings.form;
    let changed = !form.changes(own).is_empty();
    (changed || form.trouble.is_some() || !form.sent.is_empty()).then(|| {
        col()
            .w_full()
            .shrink_by(0.)
            .padding(12.)
            .fill(k.c.bg_base)
            .child(save(form, changed, |s, _| s.save_profile(), k))
    })
}

fn waiting(k: &Kit) -> El {
    hint("Esperando a conexão com o Fluxer…", k)
}

fn trouble_line(trouble: &str, k: &Kit) -> El {
    hint(trouble, k)
        .key("trouble")
        .color(k.c.danger.fg)
        .role("alert")
}

/// The button, and what went wrong the last time.
fn save(form: &Form, changed: bool, press: fn(&mut State, &mut Tx), k: &Kit) -> El {
    let busy = !form.sent.is_empty();
    let mut line = row().w_full().items_center().gap(12.0);
    if let Some(trouble) = &form.trouble {
        line = line.child(trouble_line(trouble, k).grow(1.0).min_w(0.0));
    } else {
        line = line.child(row().grow(1.0));
    }
    line.child(
        Button::new(if busy {
            "Salvando…"
        } else {
            "Salvar alterações"
        })
        .variant(ButtonVariant::Submit)
        .disabled(busy || !changed)
        .on_press(press)
        .build(k)
        .key("save"),
    )
}

pub fn sample() -> Own {
    Own {
        username: "marina".into(),
        name: "Marina".into(),
        avatar: "ava-marina".into(),
        bio: "Leio de tudo.\nModero o Fluxer em Português.".into(),
        pronouns: "ela/dela".into(),
        status: "dnd".into(),
        status_until: String::new(),
        status_after: String::new(),
        custom: CustomStatus {
            text: "Lendo até as 18h".into(),
            ..CustomStatus::default()
        },
        nicks: [("10".into(), "Mari".into())].into(),
        fixed: vec!["11".into()],
        rules: [(
            "10".into(),
            Rules {
                version: 1,
                channels: [(
                    "100".into(),
                    Volume {
                        muted: true,
                        ..Volume::default()
                    },
                )]
                .into(),
                ..Rules::default()
            },
        )]
        .into(),
        mention: 0,
    }
}
