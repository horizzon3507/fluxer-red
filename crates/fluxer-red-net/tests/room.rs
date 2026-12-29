use std::{
    sync::mpsc::{Receiver, Sender, channel},
    thread::{self, JoinHandle},
    time::Duration,
};

use fluxer_red_mock::Mock;
use fluxer_red_net::{Ask, Instance, NetError, Page, RoomNews, Secret};
use serde_json::json;

const LIMIT: Duration = Duration::from_secs(10);

struct Bench {
    mock: Mock,
    asks: Sender<Ask>,
    news: Receiver<RoomNews>,
    thread: JoinHandle<()>,
    /// Gets one for each time the API was found somewhere else.
    moved: Receiver<()>,
}

impl Bench {
    fn open(mock: Mock, id: &'static str) -> Self {
        let instance = Instance::discover(mock.address()).unwrap();
        Self::read(mock, instance, id)
    }

    fn read(mock: Mock, instance: Instance, id: &'static str) -> Self {
        let token = Secret::new(mock.sign_in());
        let (asks, asked) = channel();
        let (send, news) = channel();
        let (found, moved) = channel();
        let thread = thread::spawn(move || {
            let mut tell = |news| drop(send.send(news));
            instance
                .read_channel(&token, "1", id, &asked, &mut tell, &mut |_| {
                    let _ = found.send(());
                })
                .unwrap();
        });
        Self {
            mock,
            asks,
            news,
            thread,
            moved,
        }
    }

    fn next(&self) -> RoomNews {
        self.news.recv_timeout(LIMIT).expect("news")
    }

    fn page(&self) -> Page {
        match self.next() {
            RoomNews::Page(page) | RoomNews::Older(page) => page,
            other => panic!("{other:?}"),
        }
    }
}

/// How each message starts.
fn texts(page: &Page) -> Vec<&str> {
    page.messages
        .iter()
        .map(|m| m.blocks[0].runs[0].text.as_str())
        .collect()
}

#[test]
fn pages_go_back_to_the_first_message() {
    let bench = Bench::open(Mock::start(), "102");
    let page = bench.page();
    assert_eq!((page.messages.len(), page.more), (50, true));
    for (count, more) in [(100, true), (120, false)] {
        bench.asks.send(Ask::Older).unwrap();
        let page = bench.page();
        assert_eq!((page.messages.len(), page.more), (count, more));
    }
    bench.asks.send(Ask::Refresh).unwrap();
    let page = bench.page();
    assert_eq!((page.messages.len(), page.more), (120, false));
    assert_eq!(texts(&page)[0], "Mensagem 1");
    drop(bench.asks);
    bench.thread.join().unwrap();
}

#[test]
fn a_frame_changes_the_page_and_a_refresh_finds_what_was_missed() {
    let bench = Bench::open(Mock::start(), "200");
    assert_eq!(bench.page().messages.len(), 2);
    let body = json!({ "id": "5000", "channel_id": "200", "type": 0, "author": { "id": "2" },
        "content": "ao vivo", "timestamp": "2026-12-25T00:00:00.000Z" });
    let frame = json!({ "op": 0, "s": 1, "t": "MESSAGE_CREATE", "d": body });
    bench.asks.send(Ask::Frame("{}".into())).unwrap();
    bench.asks.send(Ask::Frame(frame.to_string())).unwrap();
    assert_eq!(texts(&bench.page())[2], "ao vivo");
    let id = bench.mock.say("200", "perdida");
    bench.mock.edit("200", &id, "editada", true);
    bench.asks.send(Ask::Refresh).unwrap();
    let page = bench.page();
    assert_eq!(texts(&page)[2], "editada");
    assert!(page.messages[2].edited);
}

#[test]
fn a_refusal_is_told_and_too_many_requests_wait() {
    let mock = Mock::start();
    mock.refuse(Some((403, json!({ "code": "MISSING_ACCESS" }))));
    let bench = Bench::open(mock, "200");
    assert!(matches!(
        bench.next(),
        RoomNews::Failed(NetError::Api { status: 403, .. })
    ));
    let slow = json!({ "code": "RATE_LIMITED", "retry_after": 0.05 });
    bench.mock.refuse(Some((429, slow)));
    bench.asks.send(Ask::Refresh).unwrap();
    thread::sleep(Duration::from_millis(20));
    bench.mock.refuse(None);
    assert_eq!(bench.page().messages.len(), 2);
}

#[test]
fn a_channel_opened_on_a_retired_api_finds_the_new_one() {
    let mock = Mock::start();
    let (address, gateway) = (mock.address().to_owned(), mock.gateway_address());
    mock.announce("http://127.0.0.1:1", &gateway);
    let retired = Instance::discover(&address).unwrap();
    mock.announce(&address, &gateway);
    let bench = Bench::read(mock, retired, "200");
    assert_eq!(bench.page().messages.len(), 2);
    bench.moved.try_recv().expect("told where the API is now");
}

#[test]
fn an_empty_channel_answers_too() {
    let bench = Bench::open(Mock::start(), "103");
    assert_eq!(bench.page(), Page::default());
    bench.asks.send(Ask::Older).unwrap();
    assert_eq!(bench.next(), RoomNews::Older(Page::default()));
}

#[test]
fn older_messages_come_after_every_loaded_one_is_deleted() {
    let bench = Bench::open(Mock::start(), "102");
    let ids: Vec<String> = bench.page().messages.into_iter().map(|m| m.id).collect();
    for id in &ids {
        bench.mock.delete("102", id);
    }
    let body = json!({ "ids": ids, "channel_id": "102" });
    let frame = json!({ "op": 0, "s": 1, "t": "MESSAGE_DELETE_BULK", "d": body });
    bench.asks.send(Ask::Frame(frame.to_string())).unwrap();
    let page = bench.page();
    assert_eq!((page.messages.len(), page.more), (0, true));
    bench.asks.send(Ask::Older).unwrap();
    assert_eq!(bench.page().messages.len(), 50);
}

#[test]
fn someone_writing_is_told() {
    let bench = Bench::open(Mock::start(), "103");
    bench.page();
    let frame = |user: &str| {
        let user = json!({ "id": user, "username": "bia" });
        let data =
            json!({ "channel_id": "103", "user_id": user["id"], "member": { "user": user } });
        Ask::Frame(json!({ "op": 0, "t": "TYPING_START", "d": data }).to_string())
    };
    // The account's own doesn't count.
    bench.asks.send(frame("1")).unwrap();
    bench.asks.send(frame("2")).unwrap();
    let RoomNews::Typing(typist) = bench.next() else {
        panic!("someone is writing");
    };
    assert_eq!((typist.id.as_str(), typist.name.as_str()), ("2", "bia"));
}
