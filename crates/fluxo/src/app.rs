use fluxo_net::{Community, Secret, User};
use rune::{AppSpec, Cx, El, QuitCleanup, Tx, machine::Seq};
use rune_kit::{CopyButtonState, Kit};

use crate::{
    login,
    service::Service,
    session::{Account, Effect, Event, Link, Problem, Session},
};

pub struct State {
    pub session: Session,
    pub copied: CopyButtonState,
    seq: Seq,
    /// Not there in tests and headless runs, which never use the network.
    service: Option<Service>,
}

impl State {
    pub fn new() -> Self {
        Self {
            session: Session::SignedOut { problem: None },
            copied: CopyButtonState::new(),
            seq: Seq::new(),
            service: None,
        }
    }

    pub fn connect(&mut self, service: Service, tx: &mut Tx) {
        self.service = Some(service);
        self.on(Event::Launch, tx);
    }

    pub fn quit(&mut self, cleanup: QuitCleanup) {
        if let Some(service) = &mut self.service {
            service.shut_down(move || cleanup.finish());
        }
    }

    pub fn on(&mut self, event: Event, tx: &mut Tx) {
        for effect in self.session.step(&mut self.seq, event) {
            if let Effect::Open(page) = &effect {
                // The page is also on the screen, to copy, if no browser opens.
                let _ = tx.open_url_redacted(page);
                continue;
            }
            let Some(service) = &mut self.service else {
                continue;
            };
            match effect {
                Effect::Restore(attempt) => service.restore(attempt),
                Effect::SignIn(attempt) => service.sign_in(attempt),
                Effect::Cancel => service.cancel(),
                Effect::Follow(attempt, token) => service.follow(attempt, token),
                Effect::SignOut(token) => service.sign_out(token),
                Effect::Open(_) => {}
            }
        }
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.press_on_return();
    login::view(s, &Kit::neutral(cx.system_dark()))
}

pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        min_size: Some((360.0, 480.0)),
        poll: Some(|s, clock, _| s.copied.poll(clock)),
        scenes: &[
            ("signed-out", |_| {}),
            ("restoring", |s| {
                s.session = Session::Restoring {
                    attempt: s.seq.next(),
                }
            }),
            ("unconfirmed", |s| s.session = Session::Unconfirmed),
            ("starting", |s| {
                s.session = Session::Starting {
                    attempt: s.seq.next(),
                }
            }),
            ("waiting", |s| {
                s.session = Session::Waiting {
                    attempt: s.seq.next(),
                    code: "K7P2QX-9M4TRB".into(),
                    page: "https://fluxer.com/login".into(),
                }
            }),
            ("offline", |s| failed(s, Problem::Offline)),
            ("denied", |s| failed(s, Problem::Denied)),
            ("expired", |s| failed(s, Problem::Expired)),
            ("blocked", |s| failed(s, Problem::Blocked)),
            ("revoked", |s| failed(s, Problem::Revoked)),
            ("server-error", |s| failed(s, Problem::Server)),
            ("signed-in", |s| {
                signed_in(s, "Marina", true, Link::Live(communities()))
            }),
            ("connecting", |s| {
                signed_in(s, "Marina", true, Link::Connecting)
            }),
            ("reconnecting", |s| {
                signed_in(s, "Marina", true, Link::Lost(communities()))
            }),
            ("outdated", |s| signed_in(s, "Marina", true, Link::Outdated)),
            ("signed-in-unsaved", |s| {
                signed_in(
                    s,
                    "Maria Antonieta de Albuquerque Cavalcanti",
                    false,
                    Link::Live(communities()),
                )
            }),
        ],
        ..AppSpec::new("Fluxo", (1080.0, 720.0), State::new, view)
    }
}

fn failed(s: &mut State, problem: Problem) {
    s.session = Session::SignedOut {
        problem: Some(problem),
    };
}

fn signed_in(s: &mut State, name: &str, saved: bool, link: Link) {
    let account = Account {
        user: User {
            id: "1".into(),
            username: "marina".into(),
            global_name: Some(name.into()),
        },
        token: Secret::new("scene"),
        saved,
    };
    s.session = Session::SignedIn {
        attempt: s.seq.next(),
        account,
        link,
    };
}

fn communities() -> Vec<Community> {
    ["Fluxer em Português", "Clube do Livro", "Rust Brasil"]
        .into_iter()
        .enumerate()
        .map(|(id, name)| Community {
            id: id.to_string(),
            name: name.into(),
            available: true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Runtime};

    fn runtime(state: State) -> Runtime<State> {
        let mut rt = Runtime::new(state, view, (360.0, 480.0), Env::new(true, 2.0));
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
    fn a_login_can_start_and_be_cancelled_from_the_screen() {
        let mut rt = runtime(State::new());
        press(&mut rt, "sign-in");
        assert!(matches!(rt.state.session, Session::Starting { .. }));
        press(&mut rt, "cancel");
        assert_eq!(rt.state.session, Session::SignedOut { problem: None });
    }

    #[test]
    fn return_presses_the_focused_button() {
        let mut rt = runtime(State::new());
        for key in [Key::Tab, Key::Enter] {
            rt.key(KeyEvent::from(key));
            rt.frame(1.0 / 60.0);
        }
        assert!(matches!(rt.state.session, Session::Starting { .. }));
    }

    #[test]
    fn every_scene_fits_the_smallest_window() {
        for (name, set) in spec().scenes {
            let mut state = State::new();
            set(&mut state);
            let rt = runtime(state);
            let ([x, y, w, h], _) = rt.presented("card").expect("the card is drawn");
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= 360.0 && y + h <= 480.0,
                "{name}: {x} {y} {w} {h}"
            );
        }
    }
}
