//! CPU-side UI benchmark: no native window, GPU presentation, or network.
// The app is binary-only; use its modules directly without pulling in the launcher.
#![allow(dead_code)]
// Clippy checks this harness with cfg(test) but without running Rust's test harness.
#![cfg_attr(test, allow(unused_imports))]

mod alerts;
mod app;
mod autocomplete;
mod avatars;
mod chat;
mod compose;
mod discovery;
mod embeds;
mod favorites;
mod glyphs;
mod home;
mod login;
mod members_page;
mod message;
mod panels;
mod people;
mod pictures;
mod pins;
mod prefs;
mod profile;
mod search;
mod service;
mod session;
mod settings;
mod social;
mod status_menu;
mod theme;
mod twemoji;

use std::{
    cell::Cell,
    hint::black_box,
    time::{Duration, Instant},
};

use app::State;
use fluxer_red_net::{Channel, Community, Directory, Page, Person, Reply, RoomNews, Secret, User};
use rune::{Env, Key, KeyEvent, Runtime, Tx, WindowHandle, machine::Attempt};
use session::{Account, Link, Session};

const COMMUNITY: &str = "100";
const CHANNEL: &str = "10001";
const RECENT_DM: &str = "20000";
const RECENT_CHANNEL: &str = "10002";
const MESSAGES: usize = 256;
const WARMUP: usize = 24;
const SAMPLES: usize = 120;
const FRAME: f64 = 1.0 / 60.0;

fn person(i: usize) -> Person {
    let name = if i.is_multiple_of(4) {
        "Ana"
    } else {
        "Gabriel"
    };
    Person {
        id: (1_000 + i).to_string(),
        name: format!("{name} {i:02}"),
        avatar: format!("avatar-{i}"),
        mention: 0,
    }
}

fn channel(id: usize, kind: u64, name: String, parent: String) -> Channel {
    let unread = kind != 4 && id.is_multiple_of(7);
    Channel {
        id: id.to_string(),
        kind,
        name,
        parent,
        url: String::new(),
        topic: String::new(),
        people: Vec::new(),
        last: "31000".into(),
        preview: String::new(),
        seen: if unread { "30999" } else { "31000" }.into(),
        unread,
        mentions: u64::from(unread && id.is_multiple_of(2)),
        unread_mentions: u64::from(unread && id.is_multiple_of(2)),
        can_write: kind != 4,
        can_mention_everyone: false,
        can_manage_messages: false,
        can_delete: false,
        can_pin: false,
    }
}

fn directory() -> Directory {
    Directory {
        communities: (0..50)
            .map(|i| {
                let base = 10_000 + i * 100;
                let channels = (0..if i == 0 { 8 } else { 2 })
                    .flat_map(|group| {
                        let category = base + group * 11;
                        std::iter::once(channel(
                            category,
                            4,
                            format!("Categoria {group}"),
                            String::new(),
                        ))
                        .chain((1..=10).map(move |j| {
                            channel(
                                category + j,
                                0,
                                format!("projeto-{i:02}-{group}-{j}"),
                                category.to_string(),
                            )
                        }))
                    })
                    .collect();
                Community {
                    id: (100 + i).to_string(),
                    name: format!("Comunidade {i:02}"),
                    icon: format!("icon-{i}"),
                    available: true,
                    channels,
                    ..Community::default()
                }
            })
            .collect(),
        direct: (0..80)
            .map(|i| Channel {
                people: vec![person(i)],
                ..channel(20_000 + i, 1, String::new(), String::new())
            })
            .collect(),
        relationships: (0..80)
            .map(|i| {
                let user = person(i);
                fluxer_red_net::Relationship {
                    id: user.id.clone(),
                    user,
                    kind: fluxer_red_net::Relationship::FRIEND,
                    status: if i.is_multiple_of(3) {
                        "online"
                    } else {
                        "offline"
                    }
                    .into(),
                }
            })
            .collect(),
    }
}

fn chat(id: &str, first: usize) -> chat::Chat {
    let messages = (0..MESSAGES)
        .map(|i| {
            let mut message = chat::sample(
                &(first + i).to_string(),
                &format!("Atualização {i}: vamos revisar os detalhes do projeto amanhã."),
            );
            message.author = person((i / 3) % 32);
            message.time = format!("2025-01-{:02}T12:{:02}:00Z", 1 + i / 60, i % 60);
            if i > 0 && i.is_multiple_of(5) {
                message.reply = Some(Reply {
                    id: (first + i - 1).to_string(),
                    author: person(((i - 1) / 3) % 32),
                    text: "Vamos revisar os detalhes do projeto.".into(),
                });
            }
            message
        })
        .collect();
    let mut chat = chat::Chat::new(Attempt(0), id.into());
    chat.on(RoomNews::Page(Page {
        messages,
        more: false,
    }));
    chat
}

fn account() -> State {
    let mut s = State::new();
    s.zone = jiff::tz::TimeZone::UTC;
    s.session = Session::SignedIn {
        attempt: Attempt(0),
        account: Account {
            user: User {
                discriminator: None,
                id: "1".into(),
                username: "marina".into(),
                global_name: Some("Marina".into()),
                avatar: None,
            },
            token: Secret::new("benchmark"),
            saved: true,
        },
        link: Link::Live(directory()),
    };
    s.home.open(Some(COMMUNITY.into()), CHANNEL.into());
    s.desk.open(CHANNEL);
    s.chat = Some(chat(CHANNEL, 30_000));
    s.recent.save(chat(RECENT_DM, 40_000));
    s.recent.save(chat(RECENT_CHANNEL, 50_000));
    s
}

fn runtime() -> Runtime<State> {
    let mut rt = Runtime::new(
        account(),
        app::spec().view,
        (1280., 800.),
        Env::new(true, 1.0),
    );
    rt.frame(FRAME);
    rt
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(FRAME);
}

fn type_char(rt: &mut Runtime<State>, ch: &str) {
    press(rt, Key::Text(ch.into()));
}

fn focus_composer(rt: &mut Runtime<State>, prefix: &str) {
    rt.update(|s, tx| {
        s.compose().unwrap().text = rune::TextEdit::new(prefix);
        tx.focus("compose", false);
    });
    rt.frame(FRAME);
}

fn open_quick_switcher(rt: &mut Runtime<State>) {
    let on_key = app::spec().on_key.unwrap();
    rt.update(|s, tx| assert!(on_key(s, &KeyEvent::from(Key::Command('k')), tx)));
    rt.frame(FRAME);
    assert!(rt.find("quick-search").is_some());
}

fn measure(name: &str, mut sample: impl FnMut(usize) -> f64) {
    let mut times = Vec::with_capacity(SAMPLES);
    for i in 0..WARMUP + SAMPLES {
        let elapsed = sample(i);
        if i >= WARMUP {
            times.push(elapsed);
        }
    }
    times.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "{name:30} {:>12.2} {:>12.2} {mean:>12.2}",
        percentile(50),
        percentile(95)
    );
}

fn timed(action: impl FnOnce()) -> f64 {
    let start = Instant::now();
    action();
    start.elapsed().as_secs_f64() * 1_000_000.
}

thread_local! {
    static SWITCH_VIEW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

fn timed_switch_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    let start = Instant::now();
    let result = app::view(s, cx);
    SWITCH_VIEW.set(SWITCH_VIEW.get() + start.elapsed());
    result
}

fn main() {
    println!(
        "Large account: 50 communities, 80 DMs, 80 active community channels, {MESSAGES} messages per chat"
    );
    println!("{WARMUP} warmup + {SAMPLES} samples per case; CPU-side Rune frames (no GPU/network)");
    println!(
        "{:30} {:>12} {:>12} {:>12}",
        "scenario", "p50 (µs)", "p95 (µs)", "mean (µs)"
    );

    for (name, prefix, ch, mention) in [
        ("view_typing_plain", "Olá, tudo", " ", false),
        ("view_typing_mention", "Olá @an", "a", true),
    ] {
        let mut rt = runtime();
        focus_composer(&mut rt, prefix);
        let expected = format!("{prefix}{ch}");
        measure(name, |_| {
            let elapsed = timed(|| type_char(&mut rt, ch));
            assert_eq!(rt.state.compose_ref().unwrap().text.text, expected);
            if mention {
                assert!(rt.find("autocomplete").is_some());
            }
            press(&mut rt, Key::Backspace);
            elapsed
        });
    }

    {
        let mut rt = runtime();
        open_quick_switcher(&mut rt);
        for ch in ["p", "r", "o", "j", "e", "t", "o", "-"] {
            type_char(&mut rt, ch);
        }
        measure("view_quick_switcher", |_| {
            let elapsed = timed(|| type_char(&mut rt, "0"));
            assert_eq!(rt.state.social.quick.as_ref().unwrap().text, "projeto-0");
            assert!(rt.find("jump-10001").is_some());
            press(&mut rt, Key::Backspace);
            elapsed
        });
    }

    {
        let mut rt = runtime();
        open_quick_switcher(&mut rt);
        measure("view_quick_switcher_empty", |_| {
            type_char(&mut rt, "x");
            let elapsed = timed(|| press(&mut rt, Key::Backspace));
            assert!(rt.state.social.quick.as_ref().unwrap().text.is_empty());
            assert!(rt.find("jump-20000").is_some());
            elapsed
        });
    }

    {
        let mut rt = runtime();
        rt.set_wheel_glide(false);
        let wheel = |rt: &mut Runtime<State>, delta| {
            rt.wheel(700., 350., delta);
            rt.frame(FRAME);
        };
        for _ in 0..12 {
            wheel(&mut rt, 144.);
        }
        measure("scroll_chat", |i| {
            let before = rt.state.chat.as_ref().unwrap().rows.clone();
            let elapsed = timed(|| wheel(&mut rt, if i.is_multiple_of(2) { 144. } else { -144. }));
            assert_ne!(rt.state.chat.as_ref().unwrap().rows, before);
            elapsed
        });
    }

    for (name, destination_community, destination) in [
        ("switch_conversation_warm", None, RECENT_DM),
        (
            "switch_same_community_warm",
            Some(COMMUNITY),
            RECENT_CHANNEL,
        ),
    ] {
        let mut rt = Runtime::new(
            account(),
            timed_switch_view,
            (1280., 800.),
            Env::new(true, 1.0),
        );
        rt.frame(FRAME);
        let (mut update, mut view, mut commit) = (0., 0., 0.);
        measure(name, |i| {
            let (community, id) = if i.is_multiple_of(2) {
                (destination_community, destination)
            } else {
                (Some(COMMUNITY), CHANNEL)
            };
            SWITCH_VIEW.set(Duration::ZERO);
            let event = timed(|| {
                rt.update(|s, tx| {
                    s.home.open(community.map(str::to_owned), id.into());
                    s.follow_home(tx);
                });
            });
            let frame = timed(|| {
                rt.frame(FRAME);
            });
            if i >= WARMUP {
                let view_elapsed = SWITCH_VIEW.get().as_secs_f64() * 1_000_000.;
                update += event;
                view += view_elapsed;
                commit += (frame - view_elapsed).max(0.);
            }
            let chat = rt.state.chat.as_ref().unwrap();
            assert_eq!(chat.channel, id);
            assert_eq!(chat.page().unwrap().messages.len(), MESSAGES);
            event + frame
        });
        println!(
            "  warm switch mean (µs): update/follow_home {:.2}; root view {:.2}; remaining Rune frame {:.2}",
            update / SAMPLES as f64,
            view / SAMPLES as f64,
            commit / SAMPLES as f64
        );
    }

    {
        let mut s = account();
        s.window = Some(WindowHandle::new("runtime-perf"));
        let poll = app::spec().poll.unwrap();
        let badge = s.badge_count();
        assert!(badge > 0);
        let mut tx = Tx::default();
        poll(&mut s, 0.0, &mut tx);
        assert_eq!(s.badged, Some(badge));
        measure("poll_idle_badge", |i| {
            let mut tx = Tx::default();
            let mut changed = true;
            let elapsed = timed(|| changed = poll(black_box(&mut s), i as f64 * FRAME, &mut tx));
            assert!(!changed);
            assert_eq!(s.badged, Some(badge));
            elapsed
        });
    }
}
