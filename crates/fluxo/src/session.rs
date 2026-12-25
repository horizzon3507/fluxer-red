//! Who is signed in, and how the app gets there.

use fluxo_net::{Secret, User};
use rune::machine::{Attempt, Effects, Seq};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// Looking for a login from an earlier launch.
    Restoring {
        attempt: Attempt,
    },
    /// There is a saved login, but the server didn't confirm it.
    Unconfirmed,
    SignedOut {
        problem: Option<Problem>,
    },
    /// Asking the server for a code.
    Starting {
        attempt: Attempt,
    },
    /// The person has to approve the code in the browser.
    Waiting {
        attempt: Attempt,
        code: String,
        page: String,
    },
    SignedIn(Account),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub user: User,
    pub token: Secret,
    /// The system's keychain has the token, so the next launch signs in by itself.
    pub saved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Offline,
    Denied,
    Expired,
    /// The server refuses logins from this network for a while.
    Blocked,
    /// The saved login was ended somewhere else.
    Revoked,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Launch,
    Retry,
    SignIn,
    Cancel,
    SignOut,
    Answer(Attempt, Answer),
}

/// What the work off the UI thread reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    NothingSaved,
    Unconfirmed,
    Code { code: String, page: String },
    SignedIn(Account),
    Failed(Problem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Restore(Attempt),
    SignIn(Attempt),
    /// Stops the login in progress and withdraws its code.
    Cancel,
    SignOut(Secret),
    /// Opens the page where the person approves the login.
    Open(String),
}

impl Session {
    pub fn step(&mut self, seq: &mut Seq, event: Event) -> Effects<Effect> {
        match (&*self, event) {
            (Self::SignedOut { .. }, Event::Launch) | (Self::Unconfirmed, Event::Retry) => {
                let attempt = seq.next();
                *self = Self::Restoring { attempt };
                Effects::one(Effect::Restore(attempt))
            }
            (Self::SignedOut { .. } | Self::Unconfirmed, Event::SignIn) => {
                let attempt = seq.next();
                *self = Self::Starting { attempt };
                Effects::one(Effect::SignIn(attempt))
            }
            (Self::Starting { .. } | Self::Waiting { .. }, Event::Cancel) => {
                *self = Self::SignedOut { problem: None };
                Effects::one(Effect::Cancel)
            }
            (Self::SignedIn(account), Event::SignOut) => {
                let token = account.token.clone();
                *self = Self::SignedOut { problem: None };
                Effects::one(Effect::SignOut(token))
            }
            (
                Self::Restoring { attempt }
                | Self::Starting { attempt }
                | Self::Waiting { attempt, .. },
                Event::Answer(of, answer),
            ) if *attempt == of => self.answer(of, answer),
            // The login finished just as it was cancelled, so it is already saved.
            (_, Event::Answer(_, Answer::SignedIn(account))) => {
                Effects::one(Effect::SignOut(account.token))
            }
            _ => Effects::none(),
        }
    }

    fn answer(&mut self, attempt: Attempt, answer: Answer) -> Effects<Effect> {
        let mut effects = Effects::none();
        *self = match answer {
            Answer::NothingSaved => Self::SignedOut { problem: None },
            Answer::Unconfirmed => Self::Unconfirmed,
            Answer::Code { code, page } => {
                effects = Effects::one(Effect::Open(page.clone()));
                Self::Waiting {
                    attempt,
                    code,
                    page,
                }
            }
            Answer::SignedIn(account) => Self::SignedIn(account),
            Answer::Failed(problem) => Self::SignedOut {
                problem: Some(problem),
            },
        };
        effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        Account {
            user: User {
                id: "1".into(),
                username: "marina".into(),
                global_name: None,
            },
            token: Secret::new("t"),
            saved: true,
        }
    }

    fn effects(session: &mut Session, seq: &mut Seq, event: Event) -> Vec<Effect> {
        session.step(seq, event).into_iter().collect()
    }

    #[test]
    fn a_login_opens_the_browser_and_ends_signed_in() {
        let (mut session, mut seq) = (Session::SignedOut { problem: None }, Seq::new());
        let [Effect::SignIn(attempt)] = effects(&mut session, &mut seq, Event::SignIn)[..] else {
            panic!("a login should start");
        };
        let code = Answer::Code {
            code: "A-B".into(),
            page: "https://p".into(),
        };
        assert_eq!(
            effects(&mut session, &mut seq, Event::Answer(attempt, code)),
            [Effect::Open("https://p".into())]
        );
        let done = Event::Answer(attempt, Answer::SignedIn(account()));
        assert!(effects(&mut session, &mut seq, done).is_empty());
        assert_eq!(session, Session::SignedIn(account()));
        assert_eq!(
            effects(&mut session, &mut seq, Event::SignOut),
            [Effect::SignOut(Secret::new("t"))]
        );
    }

    #[test]
    fn a_login_that_finishes_after_being_cancelled_is_undone() {
        let (mut session, mut seq) = (Session::SignedOut { problem: None }, Seq::new());
        effects(&mut session, &mut seq, Event::SignIn);
        let old = seq.current();
        assert_eq!(
            effects(&mut session, &mut seq, Event::Cancel),
            [Effect::Cancel]
        );
        effects(&mut session, &mut seq, Event::SignIn);
        let before = session.clone();
        let late = Event::Answer(old, Answer::SignedIn(account()));
        assert_eq!(
            effects(&mut session, &mut seq, late),
            [Effect::SignOut(Secret::new("t"))]
        );
        assert_eq!(session, before);
    }

    #[test]
    fn a_saved_login_survives_being_offline() {
        let (mut session, mut seq) = (Session::SignedOut { problem: None }, Seq::new());
        effects(&mut session, &mut seq, Event::Launch);
        let offline = Event::Answer(seq.current(), Answer::Unconfirmed);
        effects(&mut session, &mut seq, offline);
        assert_eq!(session, Session::Unconfirmed);
        assert!(matches!(
            effects(&mut session, &mut seq, Event::Retry)[..],
            [Effect::Restore(_)]
        ));
    }
}
