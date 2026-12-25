//! What is unread: telling the server what was read, and the system's notifications.

use std::{cmp::Ordering, collections::HashMap};

use fluxo_net::{Channel, Notice};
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
}

impl Alerts {
    /// Forgets what is about one account.
    pub fn forget(&mut self) {
        self.marked.clear();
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

    pub fn set_focused(&mut self, focused: bool) {
        self.alerts.focused = focused;
        self.mark_read();
    }

    /// Whether the person is looking at the newest messages of this channel.
    pub fn sees(&self, channel: &str) -> bool {
        self.alerts.focused
            && self.chat.as_ref().is_some_and(|chat| {
                chat.channel == channel
                    && chat.at_end
                    && chat.fresh
                    && matches!(chat.page, Loaded::Ready { stale: false, .. })
            })
    }

    /// Tells the server that the person saw what is on the screen, if there is something new.
    pub fn mark_read(&mut self) {
        let (Some(chat), Some(directory)) = (&self.chat, self.directory()) else {
            return;
        };
        let Some((_, channel)) = find_channel(directory, &chat.channel) else {
            return;
        };
        if !self.online() || !self.sees(&channel.id) {
            return;
        }
        // The newest message can be deleted, and then only the channel knows of it.
        let last = chat.page().and_then(|page| page.messages.last());
        let last = last.map_or("", |message| &message.id);
        let newest = if compare(last, &channel.last).is_gt() {
            last
        } else {
            &channel.last
        };
        if compare(newest, &channel.seen).is_le() && channel.mentions == 0 {
            return;
        }
        let (channel, newest) = (channel.id.clone(), newest.to_owned());
        if newest.is_empty() || self.alerts.marked.get(&channel) == Some(&newest) {
            return;
        }
        if let Some(service) = &self.service {
            service.mark_read(channel.clone(), newest.clone());
        }
        self.alerts.take_down(|shown, _| shown == channel);
        self.alerts.marked.insert(channel, newest);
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
        Some(Notification::new(&notice.channel, title).body(text))
    }

    fn notice_words(&self, notice: &Notice) -> Option<(String, String)> {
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
        let text = notice.text.trim();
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
        self.go_to_channel(channel, tx);
    }

    /// What to say on a list about these channels: if something is unread, and how many mentions.
    pub fn unread<'a>(&self, channels: impl IntoIterator<Item = &'a Channel>) -> (bool, u64) {
        channels
            .into_iter()
            .filter(|channel| !self.sees(&channel.id))
            .fold((false, 0), |(unread, mentions), channel| {
                (
                    unread || channel.unread,
                    mentions.saturating_add(channel.mentions),
                )
            })
    }
}

/// Orders IDs, which are numbers without leading zeros. An empty one is before all others.
fn compare(a: &str, b: &str) -> Ordering {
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
