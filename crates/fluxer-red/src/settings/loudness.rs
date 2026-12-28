//! What the account hears of a community or a channel. It is the same in every client.

use std::fmt::Write as _;

use fluxer_red_net::{Change, Channel, Own, Rules, Volume};
use jiff::{Timestamp, ToSpan};
use rune::{El, Tx, col, icon, text};
use rune_kit::{
    IconButton, IconButtonVariant, Kit, Select, SelectAppearance, SelectOption, SelectState,
};

use crate::{
    app::State,
    home,
    session::{Link, Session},
};

use super::{Tab, choice, field, hint, switch};

/// The ID of the option for the whole community. No channel has it.
const WHOLE: &str = "whole";
const ON: &str = "on";
const FOREVER: &str = "forever";

/// The same times as in the official client, in minutes.
const TIMES: [(i64, &str); 8] = [
    (15, "Por 15 minutos"),
    (30, "Por 30 minutos"),
    (60, "Por 1 hora"),
    (180, "Por 3 horas"),
    (240, "Por 4 horas"),
    (480, "Por 8 horas"),
    (1440, "Por 24 horas"),
    (4320, "Por 3 dias"),
];

const LEVELS: [u64; 4] = [Volume::INHERIT, 0, 1, 2];

/// The unread badge levels, in the order of the official client: the default first.
const BADGE_LEVELS: [u64; 4] = [Volume::INHERIT, 0, 1, 2];

fn badge_name(level: u64) -> &'static str {
    match level {
        0 => "Todas as mensagens",
        1 => "Apenas menções",
        2 => "Nada",
        _ => "Padrão",
    }
}

#[derive(Debug, Default)]
pub struct Picker {
    /// The channel to change, or none for the whole community.
    pub(crate) channel: Option<String>,
    channels: SelectState,
    mutes: SelectState,
    /// The place just changed and the version it had. The next change starts from the new version, or
    /// it would undo this one.
    waiting: Option<(String, u64)>,
}

impl Picker {
    pub fn sync(&mut self, own: &Own) {
        if let Some((place, version)) = &self.waiting
            && version_of(own, place) != *version
        {
            self.waiting = None;
        }
    }

    pub fn failed(&mut self) {
        self.waiting = None;
    }

    pub fn moved(&mut self) {
        self.channel = None;
    }
}

fn version_of(own: &Own, place: &str) -> u64 {
    own.rules.get(place).map_or(0, |rules| rules.version)
}

fn is_muted(volume: &Volume) -> bool {
    volume.muted
        && (volume.until.is_empty()
            || volume
                .until
                .parse()
                .map_or(true, |end| Timestamp::now() < end))
}

impl State {
    /// Opens the settings of a channel, or of a whole community. An empty `place` is the direct messages.
    pub fn open_loudness(&mut self, place: &str, channel: Option<String>) {
        self.choose_place(place);
        self.settings.form.loudness.channel = channel;
        self.open_tab(Tab::Community);
    }

    /// Whether the channel, or the category it is in, is muted.
    pub fn is_muted(&self, place: &str, channel: &Channel) -> bool {
        let rules = self.own.as_ref().and_then(|own| own.rules.get(place));
        rules.is_some_and(|rules| {
            [&channel.id, &channel.parent]
                .into_iter()
                .filter_map(|id| rules.channels.get(id))
                .any(is_muted)
        })
    }

    /// The channel to change, if it is still there.
    fn loudness_channel(&self) -> Option<&Channel> {
        let form = &self.settings.form;
        let (id, place) = (form.loudness.channel.as_ref()?, form.place.as_ref()?);
        let directory = self.directory()?;
        let community = directory.communities.iter().find(|c| c.id == *place);
        let list = community.map_or(&directory.direct, |c| &c.channels);
        list.iter().find(|c| c.id == *id)
    }

    fn is_live(&self) -> bool {
        matches!(
            &self.session,
            Session::SignedIn {
                link: Link::Live(_),
                ..
            }
        )
    }

    fn change_volume(&mut self, change: impl FnOnce(&mut Volume)) {
        let channel = self.loudness_channel().map(|c| c.id.clone());
        let live = self.is_live();
        let form = &mut self.settings.form;
        let (Some(own), Some(community)) = (&self.own, form.place.clone()) else {
            return;
        };
        // Without the connection these rules can be old, and sending them would undo what is new.
        if !live || form.loudness.waiting.is_some() {
            return;
        }
        let rules = own.rules.get(&community).cloned().unwrap_or_default();
        let mut volume = volume_of(&rules, channel.as_deref());
        let old = volume.clone();
        change(&mut volume);
        if volume == old {
            return;
        }
        form.loudness.waiting = Some((community.clone(), rules.version));
        let change = match channel {
            None => Change::Volume {
                community,
                volume,
                no_everyone: rules.no_everyone,
                no_roles: rules.no_roles,
            },
            Some(channel) => {
                let mut channels = rules.channels;
                channels.insert(channel, volume);
                Change::Channels {
                    community,
                    channels,
                }
            }
        };
        self.change(change);
    }

    /// Turns `@everyone`/`@here` or role mentions of the whole community on or off as mentions of
    /// the account. Like the official client, these are only for a whole community.
    fn suppress(&mut self, everyone: bool, roles: bool) {
        let live = self.is_live();
        let form = &mut self.settings.form;
        let (Some(own), Some(community)) = (&self.own, form.place.clone()) else {
            return;
        };
        if !live || form.loudness.waiting.is_some() {
            return;
        }
        let rules = own.rules.get(&community).cloned().unwrap_or_default();
        if rules.no_everyone == everyone && rules.no_roles == roles {
            return;
        }
        form.loudness.waiting = Some((community.clone(), rules.version));
        self.change(Change::Volume {
            community,
            volume: rules.volume,
            no_everyone: everyone,
            no_roles: roles,
        });
    }

    fn suppress_now(&self) -> (bool, bool) {
        let rules = self
            .settings
            .form
            .place
            .as_ref()
            .and_then(|place| self.own.as_ref().and_then(|own| own.rules.get(place)));
        rules.map_or((false, false), |rules| (rules.no_everyone, rules.no_roles))
    }

    /// Takes away the channel's own settings, so it follows the community again.
    fn drop_override(&mut self) {
        let live = self.is_live();
        let form = &mut self.settings.form;
        let (Some(own), Some(community)) = (&self.own, form.place.clone()) else {
            return;
        };
        if !live || form.loudness.waiting.is_some() {
            return;
        }
        let Some(channel) = form.loudness.channel.clone() else {
            return;
        };
        let rules = own.rules.get(&community).cloned().unwrap_or_default();
        if !rules.channels.contains_key(&channel) {
            return;
        }
        form.loudness.waiting = Some((community.clone(), rules.version));
        let mut channels = rules.channels;
        channels.remove(&channel);
        self.change(Change::Channels {
            community,
            channels,
        });
    }

    fn mute(&mut self, choice: &str) {
        let minutes: Option<i64> = choice.parse().ok();
        self.change_volume(|volume| {
            volume.muted = choice != ON;
            volume.until.clear();
            volume.window = 0;
            if let Some(minutes) = minutes {
                let end = Timestamp::now() + minutes.minutes();
                volume.window = minutes * 60_000;
                volume.until = Timestamp::from_millisecond(end.as_millisecond())
                    .unwrap_or(end)
                    .to_string();
            }
        });
    }
}

fn toggle_everyone(s: &mut State, _: &mut Tx) {
    let (everyone, roles) = s.suppress_now();
    s.suppress(!everyone, roles);
}

fn toggle_roles(s: &mut State, _: &mut Tx) {
    let (everyone, roles) = s.suppress_now();
    s.suppress(everyone, !roles);
}

fn volume_of(rules: &Rules, channel: Option<&str>) -> Volume {
    match channel {
        None => rules.volume.clone(),
        Some(id) => rules.channels.get(id).cloned().unwrap_or_default(),
    }
}

/// Opens the settings of the channel on the screen.
pub fn button(place: &str, channel: &Channel, k: &Kit) -> El {
    let (place, id) = (place.to_owned(), channel.id.clone());
    IconButton::from_el(icon(&crate::glyphs::BELL, 22.0).color(k.c.text_muted))
        .variant(IconButtonVariant::Ghost)
        .label("Avisos deste canal")
        .on_press(move |s: &mut State, _: &mut Tx| s.open_loudness(&place, Some(id.clone())))
        .build(k)
        .key("loudness-open")
}

pub fn view(s: &State, own: &Own, place: &str, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let directory = s.directory()?;
    let community = directory.communities.iter().find(|c| c.id == place);
    let list = community.map_or(&directory.direct, |c| &c.channels);
    let picker = &s.settings.form.loudness;
    let channel = s.loudness_channel();
    let whole = if community.is_some() {
        "Toda a comunidade"
    } else {
        "Todas as mensagens diretas"
    };
    let options = std::iter::once(SelectOption::new(WHOLE, whole)).chain(
        list.iter()
            .filter(|c| c.kind != home::LINK)
            .map(|c| SelectOption::new(c.id.clone(), home::channel_name(c, community.is_some()))),
    );
    let scope = Select::options("scope-select", options)
        .label("Canal ou categoria")
        .current(Some(channel.map_or(WHOLE, |c| c.id.as_str())))
        .appearance(SelectAppearance::Field)
        .fill()
        .max_height(280.0)
        .open_state(&picker.channels, |s: &mut State| {
            &mut s.settings.form.loudness.channels
        })
        .on_choose(|s: &mut State, id, _| {
            s.settings.form.loudness.channel = (id != WHOLE).then(|| id.to_owned());
        })
        .build(k, layer);

    let rules = own.rules.get(place).cloned().unwrap_or_default();
    let volume = volume_of(&rules, channel.map(|c| c.id.as_str()));
    let muted = is_muted(&volume);
    let mut mutes = vec![SelectOption::new(ON, "Não")];
    mutes.extend(TIMES.map(|(minutes, name)| SelectOption::new(minutes.to_string(), name)));
    mutes.push(SelectOption::new(FOREVER, "Até eu ativar novamente"));
    let now = match (muted, volume.until.is_empty()) {
        (false, _) => Some(ON),
        (true, true) => Some(FOREVER),
        (true, false) => None,
    };
    let mute = Select::options("mute-select", mutes)
        .label("Silenciar")
        .current(now)
        .placeholder(until(s, &volume))
        .appearance(SelectAppearance::Field)
        .fill()
        .disabled(picker.waiting.is_some() || !s.is_live())
        .max_height(280.0)
        .open_state(&picker.mutes, |s: &mut State| {
            &mut s.settings.form.loudness.mutes
        })
        .on_choose(|s: &mut State, id, _| s.mute(id))
        .build(k, layer);
    let mut page = col()
        .w_full()
        .gap(18.0)
        .child(field("Canal ou categoria", scope, k))
        .child(field("Silenciar", mute, k));
    if community.is_some() {
        page = page.child(field(
            "Nível de notificação",
            choice(
                "level",
                "Nível de notificação",
                &LEVELS,
                volume.level,
                |level| match level {
                    0 => "Todas as mensagens",
                    1 => "Apenas menções",
                    2 => "Nada",
                    _ => "Padrão",
                },
                |s, level, _| s.change_volume(|volume| volume.level = level),
                k,
            ),
            k,
        ));
        page = page.child(field(
            "Indicadores de não lidas",
            choice(
                "badges",
                "Indicadores de não lidas",
                &BADGE_LEVELS,
                volume.badges,
                badge_name,
                |s, level, _| s.change_volume(|volume| volume.badges = level),
                k,
            ),
            k,
        ));
    }
    if community.is_some() && channel.is_none() {
        let (no_everyone, no_roles) = s.suppress_now();
        page = page
            .child(switch(
                "suppress-everyone",
                "Silenciar @everyone e @here",
                "As menções a todos nesta comunidade não avisam você.",
                no_everyone,
                toggle_everyone,
                k,
            ))
            .child(switch(
                "suppress-roles",
                "Silenciar todas as menções de cargo",
                "As menções a cargos nesta comunidade não avisam você.",
                no_roles,
                toggle_roles,
                k,
            ));
    }
    if let Some(channel) = channel
        && rules.channels.contains_key(&channel.id)
    {
        page = page.child(
            rune_kit::headless::Button::new(
                text("Remover exceção")
                    .font(k.ty.ui_medium)
                    .color(k.c.danger.fg)
                    .key("drop-override")
                    .focus_ring(2., -2., k.c.border_focus),
            )
            .label("Remover exceção")
            .on_press(|s: &mut State, _: &mut Tx| s.drop_override())
            .build(),
        );
    }
    let mut words = String::from(if s.is_live() {
        ""
    } else {
        "Reconectando ao Fluxer… Dá para mudar quando a conexão voltar."
    });
    if channel.is_some() && is_muted(&rules.volume) {
        let _ = write!(words, " {whole} já está em silêncio.");
    }
    if !words.is_empty() {
        page = page.child(hint(words.trim(), k).key("loudness-note"));
    }
    Some(page)
}

fn until(s: &State, volume: &Volume) -> String {
    volume.until.parse::<Timestamp>().map_or_else(
        |_| "Silenciado".into(),
        |end| {
            let end = end.to_zoned_datetime(s.zone.clone());
            format!(
                "Até {:02}/{:02} às {:02}:{:02}",
                end.day(),
                end.month(),
                end.hour(),
                end.minute()
            )
        },
    )
}

#[cfg(test)]
mod tests;
