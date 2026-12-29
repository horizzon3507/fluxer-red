//! Who is writing in the open channel, and telling others that the account is.

use fluxer_red_net::Person;
use rune::{El, Tx, row, text};
use rune_kit::Kit;

use crate::{app::State, chat::find_channel, message};

/// How long someone counts as writing after the server says so, in seconds.
const LASTS: f64 = 10.0;
/// The server is told again after this long, in seconds, while the account keeps writing.
const AGAIN: f64 = 8.0;

#[derive(Default)]
pub struct Typing {
    /// The others, each with when to stop showing them.
    people: Vec<(Person, f64)>,
    /// The channel and the text that were there on the last look.
    seen: Option<(String, String)>,
    /// When the server was last told, and about which channel.
    told: Option<(String, f64)>,
}

impl Typing {
    pub fn forget_people(&mut self) {
        self.people.clear();
    }

    /// Whoever sent a message is no longer writing it.
    pub fn sent(&mut self, person: &str) {
        self.people.retain(|(p, _)| p.id != person);
    }
}

impl State {
    pub fn on_typing(&mut self, person: Person, tx: &mut Tx) {
        let until = tx.clock() + LASTS;
        let people = &mut self.desk.typing.people;
        match people.iter_mut().find(|(p, _)| p.id == person.id) {
            Some((_, end)) => *end = until,
            None => people.push((person, until)),
        }
        tx.wake_at(until);
    }

    /// Runs with the clock. Returns whether what is on the screen changed.
    pub fn poll_typing(&mut self, clock: f64) -> bool {
        let people = &mut self.desk.typing.people;
        let before = people.len();
        people.retain(|(_, until)| *until > clock);
        let changed = people.len() != before;
        if let Some(channel) = self.started_writing(clock) {
            self.tell_typing(channel);
        }
        changed
    }

    /// The channel to tell that the account is writing, if it is time to.
    pub(super) fn started_writing(&mut self, clock: f64) -> Option<String> {
        let channel = &self.chat.as_ref()?.channel;
        let compose = self.desk.channels.get(channel)?;
        let typing = &mut self.desk.typing;
        let words = &compose.text.text;
        // The draft that comes back after an edit wasn't written now.
        if compose.edit.is_some() {
            typing.seen = None;
            return None;
        }
        if let Some((of, seen)) = &typing.seen
            && of == channel
            && seen == words
        {
            return None;
        }
        // The text of another channel is there without anyone writing it.
        let here = typing.seen.as_ref().is_some_and(|(of, _)| of == channel);
        typing.seen = Some((channel.clone(), words.clone()));
        if !here || words.trim().is_empty() {
            return None;
        }
        if let Some((of, at)) = &typing.told
            && of == channel
            && clock - at < AGAIN
        {
            return None;
        }
        typing.told = Some((channel.clone(), clock));
        Some(channel.clone())
    }

    /// A name for someone the server only gave the ID of.
    fn name_of<'a>(&'a self, person: &'a Person) -> &'a str {
        if !person.name.is_empty() {
            return &person.name;
        }
        let chat = self.chat.as_ref();
        let channel = chat.and_then(|c| find_channel(self.directory()?, &c.channel));
        let people = channel.into_iter().flat_map(|(_, c)| &c.people);
        let messages = chat.and_then(|c| c.page()).into_iter();
        let authors = messages.flat_map(|p| p.messages.iter().map(|m| &m.author));
        let known = people.chain(authors).find(|p| p.id == person.id);
        message::display_name(known.unwrap_or(person))
    }
}

/// Always there, so the field doesn't move when someone starts.
pub fn view(s: &State, k: &Kit) -> El {
    let names: Vec<&str> = s
        .desk
        .typing
        .people
        .iter()
        .map(|(p, _)| s.name_of(p))
        .collect();
    let words = match names.as_slice() {
        [] => String::new(),
        [one] => format!("{one} está digitando…"),
        [one, two] => format!("{one} e {two} estão digitando…"),
        _ => "Várias pessoas estão digitando…".into(),
    };
    row()
        .key("typing")
        .role("status")
        .w_full()
        .h(16.0)
        .items_center()
        .child(
            text(words)
                .key("typing-names")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .truncate(),
        )
}

pub fn sample(s: &mut State) {
    let person = |id: &str, name: &str| Person {
        id: id.into(),
        name: name.into(),
        avatar: String::new(),
        mention: 0,
    };
    s.desk.typing.people = vec![
        (person("2", ""), f64::MAX),
        (person("3", "Caio de Albuquerque"), f64::MAX),
    ];
}
