//! What is unread: telling the server what was read, and the system's notifications.

use std::{cmp::Ordering, collections::HashMap};

use fluxer_red_net::{Channel, Notice};
use rune::{Tx, machine::Attempt};
use rune_notify::Notification;

use crate::{
    app::State,
    chat::{Loaded, find_channel},
    home::channel_name,
    session::{Link, Session},
};

/// Longer texts are cut, because each system cuts them differently.
const TEXT_LIMIT: usize = 200;

#[derive(Default)]
pub struct Alerts {
    /// The app's window is the one in use.
    pub focused: bool,
    /// The last message told to the server as read in each channel.
    marked: HashMap<String, String>,
    /// The message of the notification on the screen for each channel.
    shown: HashMap<String, String>,
    badge_inputs: Option<(u64, bool)>,
}

impl Alerts {
    /// Forgets what is about one account.
    pub fn forget(&mut self) {
        self.marked.clear();
        self.clear_notices();
    }

    /// Lets the channel be told as read again.
    pub fn reopen(&mut self, channel: &str) {
        self.marked.remove(channel);
    }

    /// Takes down every notification.
    pub fn clear_notices(&mut self) {
        self.take_down(|_, _| true);
    }

    fn take_down(&mut self, done: impl Fn(&str, &str) -> bool) {
        self.shown.retain(|channel, id| {
            let done = done(channel, id);
            if done {
                rune_notify::remove(&[channel]);
            }
            !done
        });
    }
}

impl State {
    pub fn online(&self) -> bool {
        matches!(
            &self.session,
            Session::SignedIn {
                link: Link::Live(_),
                ..
            }
        )
    }

    pub fn allow_unfocused_interaction(&self) -> bool {
        self.window.is_none() || self.alerts.focused || self.prefs.now.keep_interaction_unfocused
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.alerts.focused = focused;
        self.mark_read();
    }

    /// Whether the person is looking at the newest messages of this channel.
    pub fn sees(&self, channel: &str) -> bool {
        self.chat
            .as_ref()
            .is_some_and(|chat| chat.channel == channel)
            && self.seen_channel() == Some(channel)
    }

    fn seen_channel(&self) -> Option<&str> {
        if !self.alerts.focused {
            return None;
        }
        let (community, channel) = self
            .directory()
            .map(|d| self.home.selection(d))
            .unwrap_or_default();
        self.seen_channel_in(community.is_some(), channel)
    }

    pub fn seen_channel_in(&self, in_community: bool, selected: Option<&Channel>) -> Option<&str> {
        let chat = self.chat.as_ref()?;
        if !self.alerts.focused
            || !chat.at_end
            || !chat.fresh
            || !matches!(chat.page, Loaded::Ready { stale: false, .. })
        {
            return None;
        }
        let friends_visible = self.social.friends_open && !in_community;
        (!self.people_cover_channel(selected, in_community)
            && !self.search.open
            && !self.favorites.open
            && !self.home.stars.picking()
            && self.settings.open.is_none()
            && self.social.quick.is_none()
            && !friends_visible)
            .then_some(chat.channel.as_str())
    }

    /// Remembers what the page being asked for will have. The page adds the messages after it.
    pub fn note_covered(&mut self) {
        if !self.online() {
            return;
        }
        let last = self.chat.as_ref().and_then(|chat| {
            let (_, channel) = find_channel(self.directory()?, &chat.channel)?;
            Some(channel.last.clone())
        });
        if let Some(chat) = &mut self.chat
            && chat.covers.is_none()
        {
            chat.covers = last;
        }
    }

    /// Tells the server that the person saw what is on the screen, if there is something new.
    pub fn mark_read(&mut self) {
        if let Some((channel, id)) = self.take_read()
            && let Some(service) = &self.service
        {
            service.mark_read(channel, id);
        }
    }

    /// The channel on the screen and its last message, if the server has to know it was read.
    fn take_read(&mut self) -> Option<(String, String)> {
        let chat = self.chat.as_ref()?;
        let (_, channel) = find_channel(self.directory()?, &chat.channel)?;
        if !self.online() || !self.sees(&channel.id) {
            return None;
        }
        let newest = chat.covers.as_deref()?;
        // Telling of an older message would clear the mentions after it.
        if compare(newest, &channel.last).is_lt() {
            return None;
        }
        let new = compare(newest, &channel.seen).is_gt() || channel.unread_mentions > 0;
        let (channel, newest) = (channel.id.clone(), newest.to_owned());
        let marked = self.alerts.marked.get(&channel);
        if newest.is_empty() || marked.is_some_and(|marked| compare(&newest, marked).is_le()) {
            return None;
        }
        // Kept even when it was read already, so making it unread elsewhere lasts while it is open.
        self.alerts.marked.insert(channel.clone(), newest.clone());
        if !new {
            return None;
        }
        self.alerts.take_down(|shown, _| shown == channel);
        Some((channel, newest))
    }

    pub fn on_notice(&mut self, attempt: Attempt, notice: Notice) {
        let current =
            matches!(&self.session, Session::SignedIn { attempt: a, .. } if *a == attempt);
        if !current || self.sees(&notice.channel) {
            return;
        }
        let Some(notification) = self.notification(&notice) else {
            return;
        };
        if rune_notify::post(&notification) {
            self.alerts.shown.insert(notice.channel, notice.id);
        }
    }

    /// One for each channel, so a busy one doesn't fill the screen.
    fn notification(&self, notice: &Notice) -> Option<Notification> {
        let (title, text) = self.notice_words(notice)?;
        Some(
            Notification::new(&notice.channel, title)
                .body(text)
                .sound(self.prefs.now.sound),
        )
    }

    pub fn notice_words(&self, notice: &Notice) -> Option<(String, String)> {
        if !self.prefs.now.notify || self.status() == Some("dnd") {
            return None;
        }
        let directory = self.directory()?;
        let (community, channel) = find_channel(directory, &notice.channel)?;
        let author = match notice.author.as_str() {
            "" => "Pessoa desconhecida",
            name => name,
        };
        let place = channel_name(channel, community.is_some());
        let community = community.and_then(|id| directory.communities.iter().find(|c| c.id == id));
        let title = match community {
            Some(c) if !c.name.is_empty() => format!("{author} em {place}, {}", c.name),
            None if place == author => place,
            _ => format!("{author} em {place}"),
        };
        let text = if self.prefs.now.preview {
            notice.text.trim()
        } else {
            ""
        };
        let mut short: String = text.chars().take(TEXT_LIMIT).collect();
        if short.len() < text.len() {
            short.push('…');
        } else if short.is_empty() {
            short = "Nova mensagem".into();
        }
        Some((title, short))
    }

    /// Takes down the notifications of messages that were read, here or in another session.
    pub fn drop_read_notices(&mut self) {
        let Some(directory) = self.directory() else {
            return;
        };
        let read: HashMap<String, String> = self
            .alerts
            .shown
            .keys()
            .filter_map(|id| find_channel(directory, id))
            .map(|(_, channel)| (channel.id.clone(), channel.seen.clone()))
            .collect();
        self.alerts.take_down(|channel, id| {
            read.get(channel)
                .is_none_or(|seen| compare(id, seen).is_le())
        });
    }

    pub fn open_notice(&mut self, channel: &str, tx: &mut Tx) {
        self.dismiss_settings();
        self.go_to_channel(channel, tx);
    }

    /// Keeps the count on the app's icon in the dock or the taskbar what the account has of
    /// unread mentions. Nothing shows with the choice off, or when there is nothing unread.
    /// The unread mentions of every community and direct message, or nothing when the
    /// account doesn't want the badge.
    pub fn badge_count(&self) -> u64 {
        if !self.prefs.now.badge {
            return 0;
        }
        self.directory().map_or(0, |directory| {
            directory
                .communities
                .iter()
                .flat_map(|community| community.channels.iter())
                .chain(directory.direct.iter())
                .map(|channel| channel.unread_mentions)
                .sum()
        })
    }

    pub fn sync_badge(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let inputs = (self.directory_revision, self.prefs.now.badge);
        if self.alerts.badge_inputs == Some(inputs) {
            return;
        }
        self.alerts.badge_inputs = Some(inputs);
        let count = self.badge_count();
        if self.badged == Some(count) {
            return;
        }
        self.badged = Some(count);
        let words = match count {
            1 => "1 menção não lida".to_owned(),
            n => format!("{n} menções não lidas"),
        };
        window.set_taskbar(
            rune::Taskbar::new().badge(u32::try_from(count).unwrap_or(u32::MAX), words),
        );
    }

    /// What to say on a list about these channels: if something is unread, and how many mentions.
    pub fn unread<'a>(&self, channels: impl IntoIterator<Item = &'a Channel>) -> (bool, u64) {
        unread_except(channels, self.seen_channel())
    }
}

pub fn unread_except<'a>(
    channels: impl IntoIterator<Item = &'a Channel>,
    seen: Option<&str>,
) -> (bool, u64) {
    channels
        .into_iter()
        .filter(|channel| seen != Some(channel.id.as_str()))
        .fold((false, 0), |(unread, mentions), channel| {
            (
                unread || channel.unread,
                mentions.saturating_add(channel.mentions),
            )
        })
}

/// Orders IDs, which are numbers without leading zeros. An empty one is before all others.
pub fn compare(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// A number of mentions that fits its place.
pub fn count(mentions: u64) -> String {
    if mentions > 99 {
        "99+".into()
    } else {
        mentions.to_string()
    }
}

#[cfg(test)]
mod tests;
