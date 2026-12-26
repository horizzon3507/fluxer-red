use rune::{Env, Runtime};

use super::*;
use crate::{
    app::spec,
    session::{Answer, Event, Session},
};

fn start(scene: &str, width: f32) -> Runtime<State> {
    let mut state = State::new();
    let set = spec().scenes.iter().find(|(name, _)| *name == scene);
    set.unwrap().1(&mut state);
    let mut rt = Runtime::new(state, spec().view, (width, 720.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn list(channel: &str, rows: usize, size: u64) -> Members {
    Members {
        channel: channel.into(),
        total: size,
        online: 1,
        size,
        rows: (0..rows)
            .map(|i| MemberRow {
                tag: String::new(),
                id: i.to_string(),
                name: format!("Pessoa {i}"),
                status: "online".into(),
                count: 0,
                avatar: String::new(),
                guild_avatar: String::new(),
                color: 0,
            })
            .collect(),
    }
}

fn answer(rt: &mut Runtime<State>, list: Members) {
    rt.update(move |s, tx| {
        let Session::SignedIn { attempt, .. } = &s.session else {
            panic!("signed in");
        };
        let attempt = *attempt;
        s.on(Event::Answer(attempt, Answer::Members(list)), tx);
    });
    settle(rt);
}

#[test]
fn the_list_is_asked_for_only_while_it_is_open() {
    let mut rt = start("chat", 1080.0);
    assert_eq!(rt.state.focus().list, "");
    press(&mut rt, "people-toggle");
    let focus = rt.state.focus();
    assert_eq!(
        (focus.community.as_str(), focus.list.as_str(), focus.pages),
        ("10", "102", 1)
    );
    assert!(rt.find("people-loading").is_some());

    answer(&mut rt, list("999", 1, 1));
    assert!(
        rt.find("person-0").is_none(),
        "that one is of another channel"
    );
    answer(&mut rt, list("102", 3, 3));
    assert!(rt.find("person-2").is_some());

    press(&mut rt, "people-toggle");
    assert_eq!(rt.state.focus().list, "");
    assert!(rt.state.people.list.is_none());
}

#[test]
fn a_list_that_does_not_come_is_explained_until_it_does() {
    let mut rt = start("chat", 1080.0);
    press(&mut rt, "people-toggle");
    let since = rt.state.people.asked.as_ref().unwrap().2;
    assert!(!rt.state.people.poll(since + PATIENCE - 0.1));
    assert!(rt.state.people.poll(since + PATIENCE));
    assert!(!rt.state.people.poll(since + PATIENCE + 1.0));
    rt.update(|_, _| {});
    settle(&mut rt);
    assert!(rt.find("people-late").is_some());
    answer(&mut rt, list("102", 1, 1));
    assert!(rt.find("people-late").is_none() && rt.find("person-0").is_some());
}

#[test]
fn more_is_asked_for_near_the_end_one_page_at_a_time() {
    let mut rt = start("chat", 1080.0);
    press(&mut rt, "people-toggle");
    answer(&mut rt, list("102", 100, 5000));
    assert_eq!(rt.state.focus().pages, 1);
    rt.state.ask_people(80);
    rt.state.ask_people(100);
    assert_eq!(
        rt.state.focus().pages,
        2,
        "the second page has not come yet"
    );
    answer(&mut rt, list("102", 200, 5000));
    for pages in 2..=MOST {
        answer(&mut rt, list("102", (pages * PAGE) as usize, 5000));
        rt.state.ask_people(1000);
    }
    assert_eq!(rt.state.focus().pages, MOST);

    let mut short = start("chat", 1080.0);
    press(&mut short, "people-toggle");
    answer(&mut short, list("102", 40, 40));
    short.state.ask_people(40);
    assert_eq!(short.state.focus().pages, 1);
}

#[test]
fn in_a_narrow_window_the_list_covers_the_messages_and_nothing_is_read() {
    let mut rt = start("chat", 360.0);
    rt.update(|s, _| {
        s.chat.as_mut().unwrap().fresh = true;
        s.set_focused(true);
    });
    assert!(rt.state.sees("102"));
    press(&mut rt, "people-toggle");
    answer(&mut rt, list("102", 2, 2));
    assert!(rt.find("person-1").is_some() && rt.find("messages").is_none());
    assert!(!rt.state.sees("102"));
    press(&mut rt, "people-toggle");
    assert!(rt.find("messages").is_some() && rt.state.sees("102"));
}

#[test]
fn the_messages_come_back_where_they_were() {
    let mut rt = start("chat", 360.0);
    rt.set_viewport((360.0, 300.0), 2.0);
    settle(&mut rt);
    let place = |rt: &mut Runtime<State>| {
        rt.update(|_, tx| {
            tx.read_anchors("messages", 1, |s: &mut State, seen, _| {
                s.people.place = seen.first().cloned();
            });
        });
        rt.state.people.place.take().expect("a message")
    };
    let end = place(&mut rt);
    rt.update(|_, tx| tx.scroll_to_instant("chat-102", 0.0, 90.0));
    settle(&mut rt);
    let before = place(&mut rt);
    assert_ne!(before, end);
    press(&mut rt, "people-toggle");
    assert!(rt.find("messages").is_none());
    press(&mut rt, "people-toggle");
    assert_eq!(place(&mut rt), before);
    assert!(!rt.state.chat.as_ref().unwrap().at_end);

    rt.update(|_, tx| tx.scroll_to_bottom("chat-102"));
    settle(&mut rt);
    press(&mut rt, "people-toggle");
    press(&mut rt, "people-toggle");
    assert_eq!(place(&mut rt), end);
}

#[test]
fn the_button_shows_the_list_at_every_width() {
    for width in [
        360.0, 500.0, 700.0, 790.0, 799.0, 800.0, 801.0, 860.0, 1080.0,
    ] {
        let mut rt = start("chat", width);
        press(&mut rt, "people-toggle");
        if width == 800. {
            assert_eq!(rt.state.people.pane.width(), 240.);
        }
        assert!(rt.find("people").is_some(), "{width}");
        assert_eq!(rt.find("messages").is_some(), width >= 800.0, "{width}");
    }
}

#[test]
fn a_list_left_open_does_not_hide_a_conversation_without_one() {
    let mut rt = start("chat", 360.0);
    press(&mut rt, "people-toggle");
    assert!(rt.state.people_cover());
    rt.update(|s, tx| s.go_to_channel("200", tx));
    settle(&mut rt);
    assert!(!rt.state.people_cover() && rt.find("people").is_none());
}

#[test]
fn a_list_opened_again_leaves_out_what_was_not_asked_for() {
    let mut rt = start("chat", 1080.0);
    press(&mut rt, "people-toggle");
    answer(&mut rt, list("102", 300, 300));
    assert_eq!(rows(&rt.state).len(), 100);
}

#[test]
fn a_group_of_two_lists_both() {
    let mut rt = start("chat", 1080.0);
    rt.update(|s, tx| {
        if let Session::SignedIn {
            link: crate::session::Link::Live(directory),
            ..
        } = &mut s.session
        {
            let group = directory.direct.iter_mut().find(|c| c.kind == home::GROUP);
            let group = group.unwrap();
            group.people.truncate(1);
            let id = group.id.clone();
            s.go_to_channel(&id, tx);
        }
    });
    settle(&mut rt);
    press(&mut rt, "people-toggle");
    let people = rt.elements();
    let people = people
        .iter()
        .filter(|e| format!("{e:?}").contains("listitem"));
    assert!(people.count() >= 2);
    assert!(rt.find("person-1").is_some());
}

#[test]
fn the_button_shows_the_list_when_the_channels_are_hidden() {
    for width in [499.0, 500.0, 507.0, 508.0] {
        let mut rt = start("chat", width);
        rt.update(|s, _| s.home.toggle_list());
        settle(&mut rt);
        press(&mut rt, "people-toggle");
        // One that doesn't fit is still there, past the edge of the window.
        let (x, _) = rt.find("people").unwrap();
        assert!(x < width, "{width}");
    }
}

#[test]
fn messages_come_after_the_list() {
    let mut rt = start("chat", 1080.0);
    let ready = match &rt.state.chat.as_ref().unwrap().page {
        crate::chat::Loaded::Ready { page, .. } => page.clone(),
        _ => panic!("the scene has messages"),
    };
    press(&mut rt, "people-toggle");
    for channel in ["103", "102", "103", "102"] {
        rt.update(|s, tx| s.go_to_channel(channel, tx));
        settle(&mut rt);
        answer(&mut rt, list(channel, 5, 5));
        let page = ready.clone();
        rt.update(|s, _| {
            s.chat.as_mut().unwrap().page = crate::chat::Loaded::Ready { page, stale: false };
        });
        settle(&mut rt);
        assert!(rt.find("person-1").is_some() && rt.find("messages").is_some());
    }
}
