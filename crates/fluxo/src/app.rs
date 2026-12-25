use fluxo_net::{Channel, Community, Directory, Person, Secret, User};
use rune::{AppSpec, Cx, El, KeyEvent, QuitCleanup, Tx, machine::Seq};
use rune_kit::{CopyButtonState, Kit, shell::is_sidebar_toggle};

use crate::{
    home::{self, Home},
    login,
    service::Service,
    session::{Account, Effect, Event, Link, Problem, Session},
};

pub struct State {
    pub session: Session,
    pub home: Home,
    pub copied: CopyButtonState,
    seq: Seq,
    /// Not there in tests and headless runs, which never use the network.
    service: Option<Service>,
}

impl State {
    pub fn new() -> Self {
        Self {
            session: Session::SignedOut { problem: None },
            home: Home::new(),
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
        let effects = self.session.step(&mut self.seq, event);
        if !matches!(self.session, Session::SignedIn { .. }) {
            self.home.forget();
        }
        for effect in effects {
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
    let k = Kit::neutral(cx.system_dark());
    if let Session::SignedIn { account, link, .. } = &s.session
        && let Link::Live(directory) | Link::Lost(directory) = link
    {
        let online = matches!(link, Link::Live(_));
        return home::view(s, account, directory, online, &k, cx);
    }
    login::view(s, &k)
}

fn on_key(s: &mut State, key: &KeyEvent, _: &mut Tx) -> bool {
    let hit = is_sidebar_toggle(key);
    if hit {
        s.home.toggle_list();
    }
    hit
}

pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        min_size: Some((360.0, 480.0)),
        on_key: Some(on_key),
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
                signed_in(s, "Marina", true, Link::Live(directory()))
            }),
            ("community", |s| {
                signed_in(s, "Marina", true, Link::Live(directory()));
                s.home.go_to(Some("10".into()));
                s.home.open(Some("10".into()), "102".into());
            }),
            ("connecting", |s| {
                signed_in(s, "Marina", true, Link::Connecting)
            }),
            ("reconnecting", |s| {
                signed_in(s, "Marina", true, Link::Lost(directory()))
            }),
            ("outdated", |s| signed_in(s, "Marina", true, Link::Outdated)),
            ("signed-in-unsaved", |s| {
                signed_in(
                    s,
                    "Maria Antonieta de Albuquerque Cavalcanti",
                    false,
                    Link::Live(directory()),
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

fn directory() -> Directory {
    let channel = |id: &str, kind, name: &str, parent: &str| Channel {
        id: id.into(),
        kind,
        name: name.into(),
        parent: parent.into(),
        url: String::new(),
        people: vec![],
    };
    let direct = |id: &str, kind, people: &[&str]| Channel {
        people: people
            .iter()
            .map(|name| Person {
                id: (*name).into(),
                name: (*name).into(),
            })
            .collect(),
        ..channel(id, kind, "", "")
    };
    let community = |id: &str, name: &str, available, channels| Community {
        id: id.into(),
        name: name.into(),
        available,
        channels,
    };
    Directory {
        communities: vec![
            community(
                "10",
                "Fluxer em Português",
                true,
                vec![
                    channel("100", 5, "avisos", ""),
                    channel("101", 4, "Conversa", ""),
                    channel("102", 0, "geral", "101"),
                    channel("103", 0, "ajuda-com-nome-bem-comprido-para-caber", "101"),
                    channel("104", 2, "Sala de voz", "101"),
                    Channel {
                        url: "https://fluxer.com".into(),
                        ..channel("105", 998, "Site do Fluxer", "101")
                    },
                ],
            ),
            community("11", "Clube do Livro", false, vec![]),
            community("12", "Rust Brasil", true, vec![]),
        ],
        direct: vec![
            direct("201", 3, &["caio", "Davi"]),
            direct("200", 1, &["Bia"]),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, Runtime};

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
            let Some(([x, y, w, h], _)) = rt.presented("card") else {
                assert!(rt.presented("page").is_some(), "{name}: nothing is drawn");
                continue;
            };
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= 360.0 && y + h <= 480.0,
                "{name}: {x} {y} {w} {h}"
            );
        }
    }

    fn open(rt: &Runtime<State>) -> Option<String> {
        let Session::SignedIn {
            link: Link::Live(directory),
            ..
        } = &rt.state.session
        else {
            return None;
        };
        rt.state.home.channel(directory).map(|c| c.id.clone())
    }

    fn at_home() -> Runtime<State> {
        let mut state = State::new();
        signed_in(&mut state, "Marina", true, Link::Live(directory()));
        let mut rt = Runtime::new(state, view, (1080.0, 720.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn each_community_remembers_its_channel() {
        let mut rt = at_home();
        press(&mut rt, "channel-200");
        press(&mut rt, "community-10");
        assert_eq!(open(&rt), None);
        press(&mut rt, "channel-102");
        press(&mut rt, "direct");
        assert_eq!(open(&rt).as_deref(), Some("200"));
        press(&mut rt, "community-10");
        assert_eq!(open(&rt).as_deref(), Some("102"));
    }

    #[test]
    fn a_press_opens_the_list_of_a_narrow_window_however_long_the_pointer_rests() {
        for rest in [0, 10, 60] {
            let mut state = State::new();
            signed_in(&mut state, "Marina", true, Link::Live(directory()));
            let mut rt = runtime(state);
            let shown = |rt: &Runtime<State>| {
                rt.presented("rail")
                    .is_some_and(|([x, _, w, _], _)| x + w > 1.0)
            };
            let (x, y) = rt.find("sidebar-toggle").unwrap();
            rt.pointer_move(x, y);
            for _ in 0..rest {
                rt.frame(1.0 / 60.0);
            }
            assert!(!shown(&rt), "{rest}");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            assert!(shown(&rt), "{rest}");
        }
    }

    #[test]
    fn a_channel_that_goes_away_closes() {
        let mut rt = at_home();
        press(&mut rt, "community-10");
        press(&mut rt, "channel-102");
        let mut left = directory();
        left.communities.remove(0);
        if let Session::SignedIn { link, .. } = &mut rt.state.session {
            *link = Link::Live(left);
        }
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("channel-200").is_some());
        assert_eq!(open(&rt), None);
        press(&mut rt, "channel-200");
        assert_eq!(open(&rt).as_deref(), Some("200"));
    }

    #[test]
    fn the_arrow_keys_pass_over_a_link_without_opening_it() {
        let mut rt = at_home();
        press(&mut rt, "community-10");
        press(&mut rt, "channel-104");
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1.0 / 60.0);
        assert!(rt.take_url_requests().is_empty());
        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.take_url_requests(), ["https://fluxer.com"]);
        assert_eq!(open(&rt).as_deref(), Some("104"));
    }

    #[test]
    fn signing_out_forgets_the_open_places() {
        let mut rt = at_home();
        press(&mut rt, "community-10");
        press(&mut rt, "sign-out");
        assert_eq!(rt.state.session, Session::SignedOut { problem: None });
        signed_in(&mut rt.state, "Bia", true, Link::Live(directory()));
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("channel-200").is_some());
        assert_eq!(open(&rt), None);
    }

    #[test]
    fn a_community_opens_from_the_keyboard() {
        let mut rt = at_home();
        for _ in 0..8 {
            if rt.find("channel-102").is_some() {
                return;
            }
            rt.key(KeyEvent::from(Key::Tab));
            rt.frame(1.0 / 60.0);
            rt.key(KeyEvent::from(Key::Down));
            rt.frame(1.0 / 60.0);
            rt.key(KeyEvent::from(Key::Enter));
            rt.frame(1.0 / 60.0);
        }
        panic!("no community opened");
    }
}
