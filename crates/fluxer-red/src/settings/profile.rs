//! The account's status, its profile and its name in each community.

use fluxer_red_net::{
    Asset, BadgeChoice, BadgePreview, Change, CustomStatus, Directory, MemberEdit, NetError, Own,
    Plans, Profile, Rules, Volume,
};
use std::sync::Arc;

use jiff::Timestamp;
use rune::{
    Color, El, TextEdit, Tx, col,
    image::{Image, ImageCache, SurfaceFit},
    row, text,
};
use rune_kit::{
    Button, ButtonVariant, Hsv, Kit, Select, SelectAppearance, SelectOption, SelectState, TextArea,
    TextAreaMetrics, TextInput,
};

use crate::{app::State, avatars, compose, service::Service, session::Session};

mod crop;
mod editor;
mod extras;
#[cfg(test)]
mod tests;

use editor::{Draft, Editor, Global, Mode, Picture, member_edit, member_mode};
pub use editor::{Refused, Slot, Upload};
pub use extras::overlay;

use super::{
    divider, field, heading, hint, linked_heading,
    loudness::{self, Picker},
};

const CUSTOM_LIMIT: usize = 128;
/// The width of the page in the official client.
const PAGE_WIDTH: f32 = 644.;
const NAME_LIMIT: usize = 32;
const PRONOUNS_LIMIT: usize = 40;
const BIO_LIMIT: usize = 320;
/// What the official client paints a profile without a color.
const DEFAULT_ACCENT: u64 = 0x4641D9;

/// The server counts a biography in UTF-16 units.
fn bio_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The ID of the option for direct messages. No community has it.
const DIRECT: &str = "direct";

const STATUSES: [&str; 4] = ["online", "idle", "dnd", "invisible"];

/// What the account's plan allows on the profile on the screen.
pub(super) struct Allowed {
    /// A banner, color and biography of its own, which only a community profile can lack.
    pub community: bool,
    pub banner: bool,
    pub animated_avatar: bool,
    pub premium_sold: bool,
}

fn global_look(flags: Option<u64>) -> MemberEdit {
    MemberEdit {
        bio: Some(String::new()),
        accent: Some(None),
        banner: Some(String::new()),
        flags,
        ..MemberEdit::default()
    }
}

/// A text being changed, and the one the server has.
#[derive(Debug, Default)]
pub struct Form {
    custom: Draft,
    global: Global,
    /// The community whose profile is on the screen, or the global one.
    scope: Option<String>,
    member: Editor,
    /// The badges, once the server lists them.
    badges: Option<Result<BadgePreview, ()>>,
    badge_search: TextEdit,
    /// The color picker's own state: RGB forgets the hue of a gray.
    picker: Option<Hsv>,
    modal: Option<extras::Modal>,
    crop: Option<crop::Crop>,
    fields: extras::Fields,
    /// The community of the notification settings on the screen.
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
    fn choose(&mut self, slot: &Slot, upload: Upload) {
        let look = self.look_mut();
        if slot.banner {
            look.banner.choose(upload);
        } else {
            look.avatar.choose(upload);
        }
    }

    pub fn sync(&mut self, own: &Own) {
        if !self.sending_status() {
            self.status = None;
        }
        self.custom.sync(&own.custom.text);
        self.global.sync(own);
        if let Some(community) = &self.scope {
            let nick = own.nicks.get(community).map_or("", String::as_str);
            self.member.name.sync(nick);
        }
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

    fn open(&mut self, place: String) {
        if self.place.as_ref() != Some(&place) {
            self.place = Some(place);
            self.loudness.moved();
            self.trouble = None;
        }
    }

    /// The profile on the screen.
    fn look(&self) -> &Editor {
        match self.scope {
            Some(_) => &self.member,
            None => &self.global.look,
        }
    }

    fn look_mut(&mut self) -> &mut Editor {
        match self.scope {
            Some(_) => &mut self.member,
            None => &mut self.global.look,
        }
    }

    /// Whether there is something to save or to throw away.
    fn dirty(&self) -> bool {
        match self.scope {
            Some(_) => self.member.changed(),
            None => self.global.changed() || self.custom.changed(),
        }
    }

    fn reset(&mut self) {
        match self.scope {
            Some(_) => self.member.reset(),
            None => {
                self.global.reset();
                self.custom.reset();
            }
        }
        self.trouble = None;
    }

    /// The accent on screen, which a community may inherit.
    fn shown_accent(&self) -> u64 {
        let everywhere = self.global.look.accent.now;
        self.look()
            .accent
            .now
            .or(self.scope.as_ref().and(everywhere))
            .unwrap_or(DEFAULT_ACCENT)
    }

    /// What the button would send.
    fn changes(&self, own: &Own) -> Vec<Change> {
        if let Some(community) = &self.scope {
            return self
                .member
                .changed()
                .then(|| Change::Member {
                    community: community.clone(),
                    edit: Box::new(member_edit(&self.member)),
                })
                .into_iter()
                .collect();
        }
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
        if self.global.changed() {
            changes.push(Change::Profile(Box::new(self.global.edit())));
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
        let mut reread = false;
        match change {
            Change::Profile(edit) if result.is_ok() => {
                form.global.look.avatar.saved(&edit.avatar);
                form.global.look.banner.saved(&edit.banner);
            }
            Change::Member { community, edit }
                if result.is_ok() && form.scope.as_ref() == Some(community) =>
            {
                form.member.avatar.saved(&edit.avatar);
                form.member.banner.saved(&edit.banner);
                let member = &mut form.member;
                for (draft, sent) in [
                    (&mut member.name, &edit.nick),
                    (&mut member.pronouns, &edit.pronouns),
                    (&mut member.bio, &edit.bio),
                ] {
                    if let Some(sent) = sent {
                        draft.saved.clone_from(sent);
                    }
                }
                if let Some(accent) = edit.accent {
                    member.accent.saved = accent;
                }
                if **edit == global_look(edit.flags) {
                    member.bio.reset();
                    member.sync_accent(None);
                    member.set_accent(None);
                    member.banner = Picture::default();
                    self.member_images.1 = None;
                }
                reread = true;
            }
            Change::Username { .. } if result.is_ok() => form.modal = None,
            _ => {}
        }
        if let Err(error) = &result {
            if matches!(change, Change::Volume { .. } | Change::Channels { .. }) {
                form.loudness.failed();
            }
            form.trouble = Some(if matches!(change, Change::Username { .. }) {
                extras::unconfirmed(error)
            } else {
                compose::explain(error)
            });
        }
        if let Change::Status(sent) = change {
            let known = self.own.as_ref().is_some_and(|own| own.status == *sent);
            match form.status.clone() {
                Some(next) if next != *sent => self.change(Change::Status(next)),
                _ if known || result.is_err() => form.status = None,
                _ => {}
            }
        }
        if reread {
            self.read_member_profile();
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

    pub fn save_profile(&mut self) {
        let form = &self.settings.form;
        let Some(own) = self.own.as_ref().filter(|_| form.sent.is_empty()) else {
            return;
        };
        for change in form.changes(own) {
            self.change(change);
        }
    }

    pub(super) fn allowed(&self) -> Allowed {
        let traits = self.own.as_ref().map_or(&[][..], |own| &own.traits);
        let plans = self.plans.as_ref();
        let grants = |feature: fn(&Plans, &[String]) -> bool| {
            plans.is_none_or(|plans| feature(plans, traits))
        };
        Allowed {
            community: self.settings.form.scope.is_none() || grants(Plans::per_guild_profiles),
            banner: grants(Plans::banner),
            animated_avatar: grants(Plans::animated_avatar),
            premium_sold: plans.is_some_and(|plans| plans.premium_sold),
        }
    }

    /// Drops the banner, color and biography a community profile still has from a plan that
    /// allowed them.
    pub fn use_global_profile(&mut self) {
        let form = &self.settings.form;
        let Some(community) = form.scope.clone().filter(|_| form.sent.is_empty()) else {
            return;
        };
        let flags = match form.member.avatar.mode.saved {
            Mode::Unset => fluxer_red_net::AVATAR_UNSET,
            _ => 0,
        };
        self.change(Change::Member {
            community,
            edit: Box::new(global_look(Some(flags))),
        });
    }

    /// Shows the profile of a community, or the global one. Unsaved changes keep the one on screen.
    pub fn choose_profile(&mut self, community: Option<String>) {
        let form = &mut self.settings.form;
        if form.scope == community || form.dirty() {
            return;
        }
        form.member = Editor::default();
        form.trouble = None;
        if let (Some(id), Some(own)) = (&community, &self.own) {
            form.member
                .name
                .sync(own.nicks.get(id).map_or("", String::as_str));
        }
        form.scope = community;
        self.member_images = (None, None);
        self.read_member_profile();
        self.show_avatars();
    }

    /// Asks again for what the profile settings only know from the server.
    pub(super) fn refresh_profile(&mut self) {
        let gone = self.settings.form.scope.as_ref().is_some_and(|id| {
            let listed = |d: &Directory| d.communities.iter().any(|c| c.id == *id);
            self.directory().is_some_and(|d| !listed(d))
        });
        if gone {
            self.settings.form.member = Editor::default();
            self.settings.form.scope = None;
        }
        self.read_member_profile();
        self.read_badges();
        self.show_avatars();
    }

    fn read_member_profile(&mut self) {
        if let (
            Some(community),
            Some(service),
            Session::SignedIn {
                attempt, account, ..
            },
        ) = (&self.settings.form.scope, &mut self.service, &self.session)
        {
            service.member_profile(
                *attempt,
                account.token.clone(),
                account.user.id.clone(),
                community.clone(),
            );
        }
    }

    pub fn on_member_profile(&mut self, community: &str, result: Result<Profile, NetError>) {
        let form = &mut self.settings.form;
        if form.scope.as_deref() != Some(community) {
            return;
        }
        let profile = match result {
            Ok(profile) => profile,
            Err(error) => {
                form.trouble = Some(compose::explain(&error));
                return;
            }
        };
        let member = profile.guild_member.unwrap_or_default();
        let look = profile.guild_member_profile.unwrap_or_default();
        let flags = member.profile_flags.unwrap_or(0);
        let banner = member.banner.or(look.banner);
        form.member.joined_at = member.joined_at;
        form.member
            .pronouns
            .sync(look.pronouns.as_deref().unwrap_or(""));
        form.member.bio.sync(look.bio.as_deref().unwrap_or(""));
        form.member.sync_accent(look.accent_color);
        form.member.avatar.mode.sync(member_mode(
            member.avatar.as_deref(),
            flags,
            fluxer_red_net::AVATAR_UNSET,
        ));
        form.member.banner.mode.sync(member_mode(
            banner.as_deref(),
            flags,
            fluxer_red_net::BANNER_UNSET,
        ));
        self.member_images = (member.avatar, banner);
        self.show_avatars();
    }

    fn reset_profile(&mut self) {
        let form = &mut self.settings.form;
        let badges = form.scope.is_none() && form.global.badges.changed();
        form.reset();
        if badges {
            // The preview was made for the choice being thrown away.
            if let Some(Ok(preview)) = &mut form.badges {
                preview.shown.clear();
            }
            self.read_badges();
        }
    }

    /// Asks which badges there are, and how they would look with the choice on the screen.
    pub fn read_badges(&mut self) {
        if let (
            Some(service),
            Session::SignedIn {
                attempt, account, ..
            },
        ) = (&mut self.service, &self.session)
        {
            service.badges(
                *attempt,
                account.token.clone(),
                self.settings.form.global.badges.now.clone(),
            );
        }
    }

    fn send_email_code(&mut self) {
        if let (
            Some(service),
            Session::SignedIn {
                attempt, account, ..
            },
        ) = (&mut self.service, &self.session)
        {
            service.email_code(*attempt, account.token.clone());
        }
    }

    pub fn on_email_code(&mut self, result: Result<String, NetError>) {
        let form = &mut self.settings.form;
        match result {
            Ok(ticket) => {
                form.fields.ticket = ticket;
                form.fields.code = TextEdit::default();
                form.trouble = None;
            }
            Err(error) => form.trouble = Some(extras::unconfirmed(&error)),
        }
    }

    /// Whether an answer about `choice` is for one no longer on the screen.
    pub fn stale_badges(&self, choice: &BadgeChoice) -> bool {
        let form = &self.settings.form;
        form.badges.is_some() && *choice != form.global.badges.now
    }

    pub fn on_badges(&mut self, result: Result<BadgePreview, NetError>) {
        self.settings.form.badges = Some(result.map_err(|_| ()));
        self.show_avatars();
    }

    pub fn on_picture_chosen(&mut self, slot: Slot, result: Result<Upload, Refused>) {
        let animated_avatar = self.allowed().animated_avatar;
        let form = &mut self.settings.form;
        // The profile on the screen can have changed while the dialog was open.
        if slot.community != form.scope {
            return;
        }
        match result {
            Ok(upload) if !slot.banner && upload.animated() && !animated_avatar => {
                form.trouble = Some("Avatares animados não estão liberados para sua conta.".into());
            }
            Ok(mut upload) => {
                form.trouble = None;
                match upload.source.take() {
                    Some(source) => {
                        form.crop = Some(crop::Crop::new(slot, upload, source));
                        form.modal = Some(extras::Modal::Crop);
                    }
                    None => form.choose(&slot, upload),
                }
            }
            Err(refused) => form.trouble = Some(refused.words().to_owned()),
        }
    }

    pub fn close_crop(&mut self) {
        self.settings.form.crop = None;
        self.settings.form.modal = None;
    }

    /// Takes the cropped image, or the file as it is when `skip` or nothing changed.
    pub fn finish_crop(&mut self, skip: bool) {
        let Some(crop) = self.settings.form.crop.take() else {
            return;
        };
        self.settings.form.modal = None;
        let upload = if skip || crop.keeps_original() {
            Ok(crop.original)
        } else {
            let cache = self.service.as_ref().map(Service::preview_cache);
            crop.cropped(&cache.unwrap_or_else(|| ImageCache::new(Arc::new(|| {}))))
        };
        match upload {
            Ok(upload) => self.settings.form.choose(&crop.slot, upload),
            Err(refused) => self.settings.form.trouble = Some(refused.words().to_owned()),
        }
    }

    /// The images the profile settings show that no message or member does.
    pub fn profile_settings_assets(&self) -> Vec<Asset> {
        let form = &self.settings.form;
        let mut assets = vec![];
        let Session::SignedIn { account, .. } = &self.session else {
            return assets;
        };
        if self.settings.open != Some(super::Tab::Profile) {
            return assets;
        }
        let user = account.user.id.clone();
        if let Some(own) = &self.own
            && !own.banner.is_empty()
        {
            assets.push(Asset::Banner {
                user: user.clone(),
                community: None,
                hash: own.banner.clone(),
            });
        }
        if let Some(community) = &form.scope {
            let (avatar, banner) = &self.member_images;
            if let Some(hash) = avatar {
                assets.push(Asset::MemberAvatar {
                    community: community.clone(),
                    user: user.clone(),
                    hash: hash.clone(),
                });
            }
            if let Some(hash) = banner {
                assets.push(Asset::Banner {
                    user,
                    community: Some(community.clone()),
                    hash: hash.clone(),
                });
            }
        }
        if let Some(Ok(badges)) = &form.badges {
            assets.extend(
                badges
                    .own
                    .iter()
                    .chain(&badges.shown)
                    .filter_map(|badge| badge.image.clone().map(Asset::Badge)),
            );
        }
        assets
    }

    pub fn choose_place(&mut self, id: &str) {
        if self.own.is_some() {
            self.settings.form.open(id.to_owned());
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
    let look = form.look();
    let global = &form.global.look;
    let or = |first: &str, next: &str| match first {
        "" => next.to_owned(),
        words => words.to_owned(),
    };
    let community = form.scope.clone();
    let username = own.username.as_str();
    let (name, pronouns, bio, accent) = match community {
        Some(_) => (
            or(look.name.words(), &or(global.name.words(), username)),
            look.pronouns.words().to_owned(),
            look.bio.words().to_owned(),
            look.accent.now.or(global.accent.now),
        ),
        None => (
            or(global.name.words(), username),
            global.pronouns.words().to_owned(),
            global.bio.words().to_owned(),
            global.accent.now,
        ),
    };
    let (member_avatar, member_banner) = &s.member_images;
    // What the community shows: its own image, the global one or none.
    let picture =
        |member: &Picture, global: &Picture, member_hash: Option<&String>, own_hash: &str| {
            let everywhere = || {
                let hash = (global.mode.now == Mode::Custom && !own_hash.is_empty())
                    .then(|| own_hash.to_owned());
                (global.upload.clone(), hash, None)
            };
            if form.scope.is_none() {
                return everywhere();
            }
            match member.mode.now {
                Mode::Unset => (None, None, None),
                Mode::Inherit => everywhere(),
                Mode::Custom => (member.upload.clone(), None, member_hash.cloned()),
            }
        };
    crate::profile::settings_preview(
        s,
        crate::profile::Preview {
            name,
            pronouns,
            bio,
            accent: Some(accent.unwrap_or(DEFAULT_ACCENT)),
            avatar: picture(
                &form.member.avatar,
                &global.avatar,
                member_avatar.as_ref(),
                &own.avatar,
            ),
            banner: picture(
                &form.member.banner,
                &global.banner,
                member_banner.as_ref(),
                &own.banner,
            ),
            community,
            joined_at: form.member.joined_at.clone(),
            custom: form.custom.words().to_owned(),
            timezone: form.global.timezone.now.clone(),
            badges: match &form.badges {
                Some(Ok(badges)) => badges.shown.clone(),
                _ => vec![],
            },
        },
        k,
    )
}

fn input(
    key: &str,
    label: &str,
    draft: &Draft,
    placeholder: &str,
    limit: usize,
    edit: fn(&mut State) -> &mut TextEdit,
    k: &Kit,
) -> El {
    TextInput::new(&draft.edit)
        .height(44.)
        .label(label)
        .placeholder(placeholder)
        .width(None)
        .max_len(limit)
        .on_edit(edit)
        .on_submit(|s: &mut State, _: &mut Tx| s.save_profile())
        .build(k)
        .key(key)
        .border(1., k.c.border_base)
}

fn button(
    key: &str,
    label: &str,
    variant: ButtonVariant,
    press: fn(&mut State, &mut Tx),
    k: &Kit,
) -> El {
    Button::new(label)
        .variant(variant)
        .on_press(press)
        .build(k)
        .key(key)
}

fn fields(s: &State, own: &Own, k: &Kit) -> El {
    let form = &s.settings.form;
    let look = form.look();
    let global = &form.global.look;
    let community = form.scope.as_deref();
    let username = own.username.as_str();
    let global_name = match global.name.words() {
        "" => username,
        name => name,
    };
    let mut fields = col().gap(24.);
    match community {
        None => {
            fields = fields
                .child(extras::username(k).pb(12.))
                .child(extras::labeled(
                    "Nome de exibição",
                    input(
                        "display-name",
                        "Nome de exibição",
                        &look.name,
                        username,
                        NAME_LIMIT,
                        |s| &mut s.settings.form.global.look.name.edit,
                        k,
                    ),
                    k,
                ));
        }
        Some(id) if own.fixed.iter().any(|fixed| fixed == id) => {
            fields = fields.child(extras::labeled(
                "Apelido na comunidade",
                hint("Esta comunidade não deixa você mudar o apelido.", k),
                k,
            ));
        }
        Some(_) => {
            let nick = input(
                "nick",
                "Apelido na comunidade",
                &look.name,
                global_name,
                NAME_LIMIT,
                |s| &mut s.settings.form.member.name.edit,
                k,
            );
            let about = hint("Este apelido só ficará visível nesta comunidade", k)
                .font(extras::type_of(k, 14., 21., 400.));
            fields = fields.child(extras::labeled(
                "Apelido na comunidade",
                col().w_full().gap(4.).child(nick).child(about),
                k,
            ));
        }
    }
    fields = fields.child(extras::labeled(
        "Pronomes",
        input(
            "pronouns",
            "Pronomes",
            &look.pronouns,
            "",
            PRONOUNS_LIMIT,
            |s| &mut s.settings.form.look_mut().pronouns.edit,
            k,
        ),
        k,
    ));
    if community.is_none() {
        fields = fields.child(extras::local_time(k).pt(1.));
    }
    let allowed = s.allowed();
    let dimmed = if allowed.community { 1. } else { 0.5 };
    // The official page leaves more room around the two images.
    // Radios stand further from their names than a button does.
    let (avatar, between, before_accent) = if form.scope.is_some() {
        (-1., -4., -4.)
    } else {
        (1., 13., 12.)
    };
    fields = fields.child(extras::picture(s, false, k).mt(avatar));
    if !allowed.community {
        fields = fields.child(extras::plan_notice(allowed.premium_sold, k));
        let member = &form.member;
        if s.member_images.1.is_some()
            || !member.bio.saved.is_empty()
            || member.accent.saved.is_some()
        {
            fields = fields.child(row().child(button(
                "use-global-profile",
                "Usar perfil global",
                ButtonVariant::Neutral,
                |s, _| s.use_global_profile(),
                &extras::button_kit(k, 34.),
            )));
        }
    }
    fields = fields.child(extras::picture(s, true, k).mt(between)).child(
        extras::accent(form, allowed.community, k)
            .mt(before_accent)
            .opacity(dimmed),
    );
    let left = BIO_LIMIT.saturating_sub(bio_len(&look.bio.edit.text));
    let words = global.bio.words().replace('\n', " ");
    let mut roomy = k.clone();
    roomy.metrics.text_area = Some(TextAreaMetrics {
        style: extras::type_of(k, 14., 20., 400.),
        padding: 12.,
    });
    let area = TextArea::new(&look.bio.edit)
        .label("Sobre mim")
        .placeholder(match community {
            Some(_) => &words,
            None => "",
        })
        .width(None)
        .auto_grow(3, 5)
        .max_len(BIO_LIMIT)
        .read_only(!allowed.community)
        .on_edit(|s: &mut State| &mut s.settings.form.look_mut().bio.edit)
        .plain()
        .build(&roomy)
        .key("bio")
        .ml(4.)
        .grow(1.)
        .min_w(0.);
    let tools = col()
        .w(40.)
        .shrink_by(0.)
        .pt(10.)
        .pb(14.)
        .gap(8.)
        .items_center()
        .child(extras::emoji_button(allowed.community, k))
        .child(col().grow(1.))
        .child(
            text(left.to_string())
                .key("bio-left")
                .font(k.ty.small)
                .color(k.c.text_muted),
        );
    let boxed = row()
        .w_full()
        .min_h(102.)
        .fill(k.c.bg_base)
        .radius(8.)
        .border(1., k.c.border_base)
        .child(area)
        .child(tools);
    fields = fields.child(
        col()
            .w_full()
            .gap(6.)
            .child(extras::labeled("Sobre mim", boxed, k))
            .child(hint("Você pode usar links, emojis e Markdown.", k))
            .opacity(dimmed),
    );
    if community.is_none() {
        let now = s
            .status()
            .and_then(|now| STATUSES.iter().find(|one| **one == now));
        fields = fields
            .child(divider(k))
            .child(extras::labeled(
                "Status",
                status_options(now.copied().unwrap_or("online"), k),
                k,
            ))
            .child(extras::labeled(
                "Status personalizado",
                input(
                    "custom",
                    "Status personalizado",
                    &form.custom,
                    "",
                    CUSTOM_LIMIT,
                    |s| &mut s.settings.form.custom.edit,
                    k,
                ),
                k,
            ));
    }
    fields
}

pub fn page(s: &State, k: &Kit, width: f32, layer: &mut Vec<El>) -> El {
    let Some(own) = &s.own else {
        return waiting(k);
    };
    let form = &s.settings.form;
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
    let fields = fields(s, own, k);
    let editor = if width >= 1024. {
        row()
            .w_full()
            .gap(38.)
            .items_start()
            .child(fields.grow(1.).min_w(0.))
            .child(card.w((width * 0.24).min(300.)).shrink_by(0.))
    } else {
        col()
            .w_full()
            .gap(24.)
            .child(fields.w_full())
            .child(card.w_full().max_w(340.))
    };
    let mut page = col().w_full().gap(16.);
    let mut community_name = None;
    if let Some(directory) = s.directory().filter(|d| !d.communities.is_empty()) {
        let name = |name: &str| match name {
            "" => "Comunidade sem nome".to_owned(),
            name => name.to_owned(),
        };
        community_name = directory
            .communities
            .iter()
            .find(|c| Some(&c.id) == form.scope.as_ref())
            .map(|c| name(&c.name));
        let options = std::iter::once(SelectOption::new("global", "Perfil global")).chain(
            directory
                .communities
                .iter()
                .map(|c| SelectOption::new(c.id.clone(), name(&c.name))),
        );
        let faces: Vec<_> = directory
            .communities
            .iter()
            .map(|c| {
                let image = crate::avatars::community_asset(c)
                    .and_then(|asset| s.avatars.get(&asset))
                    .cloned();
                (c.id.clone(), name(&c.name), image)
            })
            .collect();
        let chosen = faces
            .iter()
            .find(|(id, ..)| Some(id) == form.scope.as_ref())
            .map(|(_, name, image)| community_face(name, image.as_ref(), k));
        let face_kit = k.clone();
        let mut selector = Select::options("profile-type", options)
            .label("Tipo de perfil")
            .current(Some(form.scope.as_deref().unwrap_or("global")))
            .appearance(SelectAppearance::Field)
            .fill()
            .disabled(form.dirty())
            .open_state(&form.profile_types, |s: &mut State| {
                &mut s.settings.form.profile_types
            })
            .on_choose(|s: &mut State, id, _| {
                s.choose_profile((id != "global").then(|| id.to_owned()));
            })
            .option_leading(move |option| {
                let (_, name, image) = faces.iter().find(|(id, ..)| id == option.id)?;
                Some(community_face(name, image.as_ref(), &face_kit))
            });
        if let Some(face) = chosen {
            selector = selector.leading(face);
        }
        let selector = selector.build(k, layer).h(44.).border(1., k.c.border_base);
        page = page.child(extras::labeled("Tipo de perfil", selector, k));
        if form.scope.is_some() {
            page = page.child(
                hint(
                    "Você está editando seu perfil para esta comunidade. Ele só ficará visível aqui e substituirá seu perfil global.",
                    k,
                )
                .key("profile-scope-note"),
            );
        }
        let below = if form.scope.is_some() { 7. } else { 13. };
        page = page.child(col().pt(18.).pb(below).w_full().child(divider(k)));
    }
    let title = match community_name {
        Some(name) => format!("Personalização de perfil para {name}"),
        None => "Personalização do perfil".to_owned(),
    };
    page = page
        .child(
            col()
                .w_full()
                .gap(6.)
                .child(linked_heading(&title, k))
                .child(hint(
                    "Edite a aparência do seu perfil e veja uma prévia ao vivo",
                    k,
                )),
        )
        .child(editor);
    if form.scope.is_none() {
        page = page.child(divider(k)).child(extras::badges(
            form,
            s.plans.as_ref().is_some_and(|plans| !plans.self_hosted),
            k,
        ));
    }
    col().w_full().items_center().child(page.max_w(PAGE_WIDTH))
}

/// The picture of a community beside its name, or its initials.
fn community_face(name: &str, image: Option<&Image>, k: &Kit) -> El {
    let face = col()
        .key("community-face")
        .size(28., 28.)
        .shrink_by(0.)
        .radius(14.)
        .clip_rounded(14.)
        .center()
        .a11y_hidden();
    match image {
        Some(image) => face.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => face.fill(Color::srgb(0x38393d)).child(
            text(
                name.split_whitespace()
                    .filter_map(|word| word.chars().next())
                    .collect::<String>(),
            )
            .font(extras::type_of(k, 9., 9., 500.))
            .color(Color::WHITE),
        ),
    }
}

/// The notification settings of one community. The list of communities opens over the window, in
/// `layer`.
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
    if let Some(trouble) = &form.trouble {
        page = page.child(trouble_line(trouble, k));
    }
    page
}

pub fn save_bar(s: &State, k: &Kit) -> Option<El> {
    let form = &s.settings.form;
    s.own.as_ref()?;
    let dirty = form.dirty();
    (dirty || form.trouble.is_some() || !form.sent.is_empty()).then(|| {
        col()
            .w_full()
            .shrink_by(0.)
            .padding(12.)
            .fill(k.c.bg_base)
            .child(save(form, dirty, k))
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

/// The buttons, and what went wrong the last time.
fn save(form: &Form, dirty: bool, k: &Kit) -> El {
    let busy = !form.sent.is_empty();
    let mut line = row().w_full().items_center().gap(12.0);
    if let Some(trouble) = &form.trouble {
        line = line.child(trouble_line(trouble, k).grow(1.0).min_w(0.0));
    } else if dirty {
        line = line.child(
            hint("Você tem alterações não salvas.", k)
                .grow(1.0)
                .min_w(0.0),
        );
    } else {
        line = line.child(row().grow(1.0));
    }
    line.child(
        Button::new("Redefinir")
            .variant(ButtonVariant::Ghost)
            .disabled(busy || !dirty)
            .on_press(|s: &mut State, _: &mut Tx| s.reset_profile())
            .build(k)
            .key("reset"),
    )
    .child(
        Button::new(if busy {
            "Salvando…"
        } else {
            "Salvar alterações"
        })
        .variant(ButtonVariant::Submit)
        .disabled(busy || !dirty)
        .on_press(|s: &mut State, _: &mut Tx| s.save_profile())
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
        discriminator: "4821".into(),
        banner: String::new(),
        accent: None,
        timezone: "America/Sao_Paulo".into(),
        timezone_flags: 1,
        hidden_badges: vec![],
        badge_masked: false,
        badge_date_hidden: false,
        pass_date_hidden: false,
        pass_count_hidden: false,
        traits: vec![],
    }
}
