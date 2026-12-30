use std::sync::mpsc::{Receiver, channel};

use fluxer_red_mock::Mock;
use serde_json::json;

use super::*;

pub(super) struct Bench {
    pub(super) mock: Mock,
    pub(super) service: Service,
    answers: Receiver<(Attempt, Answer)>,
    rooms: Receiver<(Attempt, RoomNews)>,
    notices: Receiver<(Attempt, Notice)>,
    writes: Receiver<(String, Write, Result<(), NetError>)>,
    pub(super) files: Receiver<FileNews>,
}

impl Bench {
    pub(super) fn new() -> Self {
        let mock = Mock::start();
        let address = mock.address().into();
        Self::on(mock, address, Credentials::memory())
    }

    /// Makes the service anew, as closing the app and opening it does.
    pub(super) fn restart(&mut self, address: String, vault: Credentials) {
        let mock = std::mem::replace(&mut self.mock, Mock::start());
        *self = Self::on(mock, address, vault);
    }

    fn on(mock: Mock, address: String, vault: Credentials) -> Self {
        let (send, answers) = channel();
        let report: Report = Arc::new(move |attempt, answer| {
            let _ = send.send((attempt, answer));
        });
        let (send, rooms) = channel();
        let room_report: RoomReport = Arc::new(move |attempt, news| {
            let _ = send.send((attempt, news));
        });
        let (send, writes) = channel();
        let write_report: WriteReport = Arc::new(move |channel, write, result| {
            let _ = send.send((channel, write, result));
        });
        let (send, notices) = channel();
        let notice_report: NoticeReport = Arc::new(move |attempt, notice| {
            let _ = send.send((attempt, notice));
        });
        let (send, files) = channel();
        let file_report: FileReport = Arc::new(move |news| {
            let _ = send.send(news);
        });
        let mut service = Service::new(
            address,
            vault,
            report,
            room_report,
            write_report,
            notice_report,
            file_report,
        );
        service.work.poll = Duration::from_millis(5);
        service.work.lost = Duration::from_millis(5);
        service.work.settle = Duration::from_millis(5);
        Self {
            mock,
            service,
            answers,
            rooms,
            notices,
            writes,
            files,
        }
    }

    pub(super) fn next(&self) -> Answer {
        loop {
            match self.any() {
                Answer::Own(_) => {}
                answer => return answer,
            }
        }
    }

    fn any(&self) -> Answer {
        loop {
            let answer = self.answers.recv_timeout(Duration::from_secs(10));
            match answer.expect("an answer").1 {
                // Told once per connection, before anything else.
                Answer::Plans(_) => {}
                answer => return answer,
            }
        }
    }

    pub(super) fn room(&self) -> (Attempt, RoomNews) {
        self.rooms
            .recv_timeout(Duration::from_secs(10))
            .expect("news of the channel")
    }

    pub(super) fn login_until_code(&mut self) {
        self.service.sign_in(Attempt(1));
        assert!(matches!(self.next(), Answer::Code { .. }));
    }

    fn restore(&self) -> Answer {
        self.service.restore(Attempt(2));
        self.next()
    }

    fn wait_for(&self, what: impl Fn(&Mock) -> bool) {
        let start = Instant::now();
        while !what(&self.mock) {
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn member_moderation_dispatches_every_mutation_to_the_mock() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    let server = Instance::discover(bench.mock.address()).unwrap();
    let search = |query: &str| {
        server
            .search_members(
                &token,
                "10",
                &fluxer_red_net::MemberSearchParams {
                    query: Some(query.into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .members
    };
    let dispatch = |service: &mut Service, user: &str, action| {
        let request = Arc::new(());
        service.moderate_member(
            request.clone(),
            token.clone(),
            "10".into(),
            user.into(),
            action,
        );
        let FileNews::MemberModerated(received, result) =
            bench.files.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("expected member moderation result");
        };
        assert!(Arc::ptr_eq(&request, &received));
        result
    };
    let nickname = |nick: Option<&str>| MemberModeration::UpdateMemberNickname {
        own: false,
        nick: nick.map(str::to_owned),
    };
    dispatch(&mut bench.service, "3", nickname(Some("Alias"))).unwrap();
    assert_eq!(search("alias")[0].user_id, "3");
    dispatch(&mut bench.service, "3", nickname(None)).unwrap();
    assert!(search("alias").is_empty());
    for assigned in [true, false] {
        dispatch(
            &mut bench.service,
            "3",
            MemberModeration::SetMemberRole {
                role: "91".into(),
                assigned,
            },
        )
        .unwrap();
        assert_eq!(
            search("caio")[0].role_ids.iter().any(|id| id == "91"),
            assigned
        );
    }
    let until = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() + 60)
        .unwrap()
        .to_string();
    for until in [Some(until), None] {
        dispatch(
            &mut bench.service,
            "3",
            MemberModeration::TimeoutMember {
                until: until.clone(),
                reason: None,
            },
        )
        .unwrap();
        let request = Arc::new(());
        bench
            .service
            .member_timeout(request.clone(), token.clone(), "10".into(), "3".into());
        let FileNews::MemberTimeout(received, result) =
            bench.files.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("expected timeout result");
        };
        assert!(Arc::ptr_eq(&request, &received));
        assert_eq!(result, Some(until));
    }
    assert!(matches!(
        dispatch(&mut bench.service, "2", MemberModeration::KickMember),
        Err(NetError::Api { status: 403, .. })
    ));
    dispatch(&mut bench.service, "3", MemberModeration::KickMember).unwrap();
    assert!(search("caio").is_empty());
    dispatch(
        &mut bench.service,
        "4",
        MemberModeration::BanMember {
            delete_seconds: 86_400,
            reason: Some("Spam".into()),
            duration: 3600,
        },
    )
    .unwrap();
    assert!(search("davi").is_empty());
}

#[test]
fn an_approved_login_is_there_on_the_next_launch_until_signing_out() {
    let mut bench = Bench::new();
    assert_eq!(bench.restore(), Answer::NothingSaved);
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("the login should work");
    };
    assert!(account.saved);
    assert_eq!(bench.restore(), Answer::SignedIn(account.clone()));

    bench.service.sign_out(account.token);
    bench.wait_for(|mock| mock.sessions() == 0);
    assert_eq!(bench.restore(), Answer::NothingSaved);
}

#[test]
fn a_revoked_login_is_forgotten() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    bench.next();
    bench.mock.revoke_all();
    assert_eq!(bench.restore(), Answer::Failed(Problem::Revoked));
    assert_eq!(bench.restore(), Answer::NothingSaved);
}

#[test]
fn a_failing_server_does_not_lose_the_saved_login() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    bench.next();
    bench.mock.refuse(Some((503, json!({}))));
    assert_eq!(bench.restore(), Answer::Unconfirmed);
    bench.mock.refuse(None);
    assert!(matches!(bench.restore(), Answer::SignedIn(_)));
}

#[test]
fn a_401_from_discovery_does_not_lose_the_saved_login() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    bench.next();
    bench.mock.refuse_discovery(true);
    assert_eq!(bench.restore(), Answer::Unconfirmed);
    bench.mock.refuse_discovery(false);
    assert!(matches!(bench.restore(), Answer::SignedIn(_)));
}

#[test]
fn a_login_waits_out_a_failing_server() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.refuse(Some((503, json!({}))));
    thread::sleep(Duration::from_millis(50));
    bench.mock.refuse(None);
    bench.mock.settle_login("completed");
    assert!(matches!(bench.next(), Answer::SignedIn(_)));
}

#[test]
fn each_failed_login_says_why() {
    for (status, problem) in [("denied", Problem::Denied), ("expired", Problem::Expired)] {
        let mut bench = Bench::new();
        bench.login_until_code();
        bench.mock.settle_login(status);
        assert_eq!(bench.next(), Answer::Failed(problem));
    }
    let mut bench = Bench::new();
    bench.login_until_code();
    bench
        .mock
        .refuse(Some((400, json!({ "code": "INVALID_HANDOFF_CODE" }))));
    assert_eq!(bench.next(), Answer::Failed(Problem::Blocked));
}

#[test]
fn cancelling_withdraws_the_code_and_reports_nothing() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.service.cancel();
    bench.wait_for(|mock| mock.open_logins() == 0);
    assert!(
        bench
            .answers
            .recv_timeout(Duration::from_millis(50))
            .is_err()
    );
}

#[test]
fn signing_out_an_old_login_keeps_the_newer_one() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(newer) = bench.next() else {
        panic!("the login should work");
    };
    bench.service.sign_out(Secret::new(bench.mock.sign_in()));
    bench.wait_for(|mock| mock.sessions() == 1);
    assert_eq!(bench.restore(), Answer::SignedIn(newer));
}

#[test]
fn shutting_down_waits_for_the_logout() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.sign_out(token);
    let (done, wait) = channel();
    bench.service.shut_down(move || done.send(()).unwrap());
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(bench.mock.sessions(), 0);
}

#[test]
fn shutting_down_waits_for_member_moderation() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    let request = Arc::new(());
    bench.service.moderate_member(
        request.clone(),
        token,
        "10".into(),
        "3".into(),
        MemberModeration::KickMember,
    );
    assert_eq!(bench.service.running.len(), 1);
    let (done, wait) = channel();
    bench.service.shut_down(move || done.send(()).unwrap());
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    let FileNews::MemberModerated(received, result) = bench.files.try_recv().unwrap() else {
        panic!("expected member moderation result before shutdown completed");
    };
    assert!(Arc::ptr_eq(&request, &received));
    result.unwrap();
}

#[test]
fn shutdown_applies_remaining_favorite_edits_in_order() {
    use fluxer_red_net::{FavoriteChannel, FavoriteEdit};
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    let add = |id: &str| {
        FavoriteEdit::Add(FavoriteChannel {
            id: id.into(),
            guild: "10".into(),
            ..Default::default()
        })
    };
    bench
        .service
        .favorite_channels(Attempt(1), token.clone(), Some(add("102")));
    let flush = bench.service.finish_favorites(
        token.clone(),
        [FavoriteEdit::Remove("102".into()), add("104")].into(),
    );
    let (done, wait) = channel();
    bench.service.shut_down(move || {
        flush();
        done.send(()).unwrap();
    });
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    let saved = Instance::discover(bench.mock.address())
        .unwrap()
        .favorite_channels(&token, None)
        .unwrap();
    assert_eq!(saved.channels.len(), 1);
    assert_eq!(saved.channels[0].id, "104");
}

#[test]
fn shutting_down_withdraws_a_pending_code() {
    let mut bench = Bench::new();
    bench.login_until_code();
    let (done, wait) = channel();
    bench.service.shut_down(move || done.send(()).unwrap());
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(bench.mock.open_logins(), 0);
}

#[test]
fn friend_presence_reaches_the_ui_on_ready_and_on_changes() {
    use crate::session::{Event, Link, Session};
    use rune::machine::Seq;

    let mut bench = Bench::new();
    bench.mock.set_ready_friends(
        vec![json!({"id":"2","type":1,"user":{"id":"2","username":"bia"}})],
        vec![json!({"user":{"id":"2"},"status":"online"})],
    );
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("expected a signed-in account");
    };
    let attempt = Attempt(1);
    bench.service.follow(attempt, account.token.clone());
    let mut session = Session::SignedIn {
        attempt,
        account,
        link: Link::Connecting,
    };
    let mut seq = Seq::new();
    for status in ["online", "idle", "dnd", "offline"] {
        if status != "online" {
            bench.mock.dispatch(
                "PRESENCE_UPDATE",
                json!({"user":{"id":"2"},"status":status}),
            );
        }
        session.step(&mut seq, Event::Answer(attempt, bench.next()));
        let Session::SignedIn {
            link: Link::Live(directory),
            ..
        } = &session
        else {
            panic!("expected a live directory");
        };
        let friend = crate::social::relationship_of(directory, "2").unwrap();
        assert_eq!(friend.status, status);
        assert_eq!(friend.user.name, "bia");
        if status == "online" {
            assert_eq!(bench.next(), Answer::RefreshFavorites);
        }
    }
}

#[test]
fn hidden_channel_indicators_do_not_hide_unread_mentions_from_the_app_badge() {
    use crate::{
        app::State,
        chat::find_channel,
        session::{Event, Link, Session},
    };
    use rune::machine::Seq;

    let mut state = State::new();
    assert_eq!(state.badge_count(), 0);
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("expected a signed-in account");
    };
    let attempt = Attempt(1);
    bench.service.follow(attempt, account.token.clone());
    state.session = Session::SignedIn {
        attempt,
        account,
        link: Link::Connecting,
    };
    let mut seq = Seq::new();
    let mut update = |state: &mut State, badge, displayed| {
        let answer = bench.next();
        assert!(matches!(answer, Answer::Live(_)));
        state.session.step(&mut seq, Event::Answer(attempt, answer));
        let (_, channel) = find_channel(state.directory().unwrap(), "102").unwrap();
        assert_eq!(state.badge_count(), badge);
        assert_eq!(state.unread([channel]), displayed);
    };
    update(&mut state, 0, (false, 0));
    assert_eq!(bench.next(), Answer::RefreshFavorites);

    let mention = |id: &str| {
        bench.mock.dispatch(
            "MESSAGE_CREATE",
            json!({"id":id,"channel_id":"102","author":{"id":"2"},"mentions":[{"id":"1"}]}),
        );
    };
    mention("1121");
    update(&mut state, 1, (true, 1));
    bench.mock.set_notifications(
        json!({"guild_id":"10","channel_overrides":{"102":{"unread_badges":2}}}),
    );
    update(&mut state, 1, (false, 0));
    mention("1122");
    update(&mut state, 2, (false, 0));
    bench.service.mark_read("102".into(), "1122".into());
    update(&mut state, 0, (false, 0));
}

#[test]
fn accepting_group_dm_friends_uses_their_last_presence_without_another_update() {
    let mut bench = Bench::new();
    bench.mock.set_ready_friends(
        vec![json!({"id":"3","type":3})],
        vec![
            json!({"user":{"id":"3"},"status":"online"}),
            json!({"user":{"id":"4"},"status":"idle"}),
        ],
    );
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token);
    let Answer::Live(initial) = bench.next() else {
        panic!("expected a live directory");
    };
    assert_eq!(bench.next(), Answer::RefreshFavorites);
    assert!(
        crate::social::relationship_of(&initial, "3")
            .unwrap()
            .status
            .is_empty()
    );
    bench
        .mock
        .dispatch("PRESENCE_UPDATE", json!({"user":{"id":"4"},"status":"dnd"}));
    for (id, status) in [("3", "online"), ("4", "dnd")] {
        bench
            .mock
            .dispatch("RELATIONSHIP_ADD", json!({"id":id,"type":1}));
        let Answer::Live(directory) = bench.next() else {
            panic!("expected a friend update");
        };
        assert_eq!(
            crate::social::relationship_of(&directory, id)
                .unwrap()
                .status,
            status
        );
    }
}

#[test]
fn the_live_connection_ends_with_the_login() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token.clone());
    assert!(matches!(bench.next(), Answer::Live(d) if d.communities.len() == 3));
    assert_eq!(bench.next(), Answer::RefreshFavorites);
    bench.service.sign_out(token);
    bench.wait_for(|mock| mock.seen().goodbyes == 1 && mock.sessions() == 0);
    assert!(
        bench
            .answers
            .recv_timeout(Duration::from_millis(50))
            .is_err()
    );
}

#[test]
fn a_login_revoked_while_connected_is_forgotten() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("the login should work");
    };
    bench.service.follow(Attempt(3), account.token);
    assert!(matches!(bench.next(), Answer::Live(_)));
    assert_eq!(bench.next(), Answer::RefreshFavorites);
    bench.mock.revoke_all();
    bench.mock.cut(Some(4004));
    assert_eq!(bench.next(), Answer::Failed(Problem::Revoked));
    assert_eq!(bench.restore(), Answer::NothingSaved);
}

#[test]
fn a_refusal_the_api_does_not_confirm_keeps_the_login() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token);
    assert!(matches!(bench.next(), Answer::Live(_)));
    assert_eq!(bench.next(), Answer::RefreshFavorites);
    bench.mock.cut(Some(4004));
    assert_eq!(bench.next(), Answer::Down);
    assert!(matches!(bench.next(), Answer::Live(_)));
}

#[test]
fn shutting_down_says_goodbye() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token);
    bench.next();
    let (done, wait) = channel();
    bench.service.shut_down(move || done.send(()).unwrap());
    wait.recv_timeout(Duration::from_secs(10)).unwrap();
    bench.wait_for(|mock| mock.seen().goodbyes == 1);
}

#[test]
fn an_open_channel_follows_the_live_connection() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    let count = |news| match news {
        RoomNews::Page(page) => page.messages.len(),
        other => panic!("{other:?}"),
    };
    bench.service.follow(Attempt(1), token.clone());
    assert!(matches!(bench.next(), Answer::Live(_)));
    bench
        .service
        .open_room(Attempt(2), "102".into(), token.clone(), "1".into());
    assert!(matches!(bench.room(), (Attempt(2), RoomNews::Page(_))));
    // The first closes, so nothing else comes from it.
    bench
        .service
        .open_room(Attempt(3), "200".into(), token, "1".into());
    let (attempt, news) = bench.room();
    assert_eq!((attempt, count(news)), (Attempt(3), 2));
    bench.mock.say("102", "em outro canal");
    bench.mock.say("200", "ao vivo");
    // The live connection may have come up after the first page, which reads it again.
    loop {
        let (attempt, news) = bench.room();
        assert_eq!(attempt, Attempt(3));
        if count(news) == 3 {
            break;
        }
    }
}

#[test]
fn a_channel_opened_offline_comes_when_asked_again() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.mock.refuse_discovery(true);
    bench
        .service
        .open_room(Attempt(1), "200".into(), token, "1".into());
    assert!(matches!(bench.room().1, RoomNews::Failed(_)));
    bench.mock.refuse_discovery(false);
    bench.service.ask_room(Ask::Older);
    bench.service.ask_room(Ask::Refresh);
    assert!(matches!(bench.room().1, RoomNews::Page(_)));
}

#[test]
fn what_is_written_shows_in_the_open_channel_without_a_live_connection() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench
        .service
        .open_room(Attempt(1), "103".into(), token.clone(), "1".into());
    assert!(matches!(bench.room().1, RoomNews::Page(page) if page.messages.is_empty()));
    let draft = Draft {
        sticker: None,
        nonce: "a".into(),
        text: "Oi".into(),
        reply: None,
        reply_mention: true,
        files: vec![],
    };
    let write = Write::Send(draft, Transfer::default());
    bench.service.write(token, "103".into(), write.clone());
    assert!(matches!(bench.room().1, RoomNews::Page(page) if page.messages[0].source == "Oi"));
    let limit = Duration::from_secs(10);
    let (channel, written, result) = bench.writes.recv_timeout(limit).unwrap();
    assert_eq!((channel.as_str(), written), ("103", write));
    assert!(result.is_ok());
}

#[test]
fn a_notice_arrives_and_what_was_read_reaches_the_server() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token);
    assert!(matches!(bench.next(), Answer::Live(_)));
    bench.mock.say("200", "Oi");
    let (attempt, notice) = bench.notices.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((attempt, notice.channel.as_str()), (Attempt(1), "200"));
    bench.service.mark_read("200".into(), "1".into());
    bench.service.mark_read("200".into(), notice.id.clone());
    bench.wait_for(|mock| mock.read_up_to("200").as_ref() == Some(&notice.id));
}

#[test]
fn an_image_comes_ready_to_be_drawn_and_a_file_that_is_not_one_does_not() {
    let bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    let picture = |file: &str| {
        let url = format!("{}/files/{file}?ex=ffffffff", bench.mock.address());
        bench.service.picture(token.clone(), "7".into(), url, 800);
        match bench.files.recv_timeout(Duration::from_secs(10)) {
            Ok(FileNews::Picture { id, image }) if id == "7" => image,
            _ => panic!("an answer about the image"),
        }
    };
    assert_eq!(picture("1/tela.png").unwrap().size(), Some([960, 600]));
    assert!(picture("3/notas.txt").is_none());
    assert!(picture("99/nada.png").is_none());
}

#[test]
fn an_icon_or_avatar_comes_ready_and_an_unknown_one_does_not() {
    let bench = Bench::new();
    let fetch = |wanted: Asset| {
        bench.service.asset(wanted.clone());
        match bench.files.recv_timeout(Duration::from_secs(10)) {
            Ok(FileNews::Asset { asset, image }) if asset == wanted => image,
            _ => panic!("an answer about the asset"),
        }
    };
    let icon = fetch(Asset::Icon {
        community: "10".into(),
        hash: "ico-fluxer".into(),
    });
    assert_eq!(icon.unwrap().size(), Some([960, 600]));
    let avatar = fetch(Asset::Avatar {
        user: "1".into(),
        hash: "ava-marina".into(),
    });
    assert_eq!(avatar.unwrap().size(), Some([960, 600]));
    let missing = fetch(Asset::Avatar {
        user: "99".into(),
        hash: "missing".into(),
    });
    assert!(missing.is_none());
}

#[test]
fn files_are_read_and_the_ones_that_cannot_be_are_named() {
    let bench = Bench::new();
    let dir = std::env::temp_dir().join(format!("fluxer-red-files-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.txt"), "oi").unwrap();
    let big = File::create(dir.join("filme.mp4")).unwrap();
    big.set_len(MAX_BYTES + 1).unwrap();
    let read = |names: &[&str]| {
        let paths = names.iter().map(|name| dir.join(name)).collect();
        bench.service.read_files("5".into(), paths);
        match bench.files.recv_timeout(Duration::from_secs(10)) {
            Ok(FileNews::Read { files, refused, .. }) => (files, refused),
            _ => panic!("an answer about the files"),
        }
    };
    let (files, refused) = read(&["filme.mp4", "a.txt"]);
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].name.as_str(), &files[0].bytes[..]),
        ("a.txt", &b"oi"[..])
    );
    assert_eq!(refused, Some(Trouble::TooBig("filme.mp4".into())));
    // A folder isn't a file.
    let (files, refused) = read(&["."]);
    assert!(files.is_empty() && matches!(refused, Some(Trouble::Unreadable(_))));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn permissions_from_the_local_instance_control_writing_and_moderation() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token);
    let Answer::Live(dir) = bench.next() else {
        panic!("expected live directory");
    };
    let find = |id: &str| {
        dir.communities
            .iter()
            .flat_map(|c| &c.channels)
            .chain(&dir.direct)
            .find(|c| c.id == id)
            .unwrap()
    };
    // #avisos denies SEND_MESSAGES to @everyone; Marina is in Equipe (MANAGE_MESSAGES).
    assert!(!find("100").can_write);
    assert!(find("100").can_delete);
    // #geral allows writing and Marina moderates it.
    assert!(find("102").can_write);
    assert!(find("102").can_delete);
    // #leituras in Clube do Livro: Marina is a regular member.
    assert!(find("110").can_write);
    assert!(!find("110").can_delete);
    // Direct messages: can write, cannot delete others' messages.
    assert!(find("200").can_write);
    assert!(!find("200").can_delete);
}

#[test]
fn a_login_saved_under_the_old_name_is_restored_and_migrated() {
    let bench = Bench::new();
    let token = bench.mock.sign_in();
    bench
        .service
        .work
        .vault
        .write_account(LEGACY_VAULT, &bench.service.work.address, token.as_bytes())
        .unwrap();

    let Answer::SignedIn(account) = bench.restore() else {
        panic!("the legacy login should restore");
    };
    assert_eq!(account.token.expose(), token);
    assert!(account.saved);

    let migrated = bench
        .service
        .work
        .vault
        .read_account(VAULT, &bench.service.work.address)
        .unwrap()
        .expect("token should be saved under fluxer-red");
    assert_eq!(migrated.secret(), token.as_bytes());
    assert!(
        bench
            .service
            .work
            .vault
            .read_account(LEGACY_VAULT, &bench.service.work.address)
            .unwrap()
            .is_none(),
        "legacy fluxo entry should be removed after migration"
    );
}

#[test]
fn a_revoked_login_saved_under_the_old_name_is_forgotten() {
    let bench = Bench::new();
    let token = bench.mock.sign_in();
    bench
        .service
        .work
        .vault
        .write_account(LEGACY_VAULT, &bench.service.work.address, token.as_bytes())
        .unwrap();
    bench.mock.revoke_all();

    assert_eq!(bench.restore(), Answer::Failed(Problem::Revoked));
    assert!(
        bench
            .service
            .work
            .vault
            .read_account(LEGACY_VAULT, &bench.service.work.address)
            .unwrap()
            .is_none()
    );
}

#[test]
fn signing_in_with_another_account_clears_a_legacy_login() {
    let mut bench = Bench::new();
    let old_token = bench.mock.sign_in();
    bench
        .service
        .work
        .vault
        .write_account(
            LEGACY_VAULT,
            &bench.service.work.address,
            old_token.as_bytes(),
        )
        .unwrap();

    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("the new login should work");
    };
    assert_ne!(account.token.expose(), old_token);

    bench.service.sign_out(account.token);
    bench.wait_for(|mock| mock.sessions() == 1);
    assert_eq!(bench.restore(), Answer::NothingSaved);
}

#[test]
fn every_image_format_is_shown() {
    for (name, bytes) in [
        ("bmp", &include_bytes!("formats/red.bmp")[..]),
        ("gif", include_bytes!("formats/red.gif")),
        ("ico", include_bytes!("formats/red.ico")),
        ("jpg", include_bytes!("formats/red.jpg")),
        ("png", include_bytes!("formats/red.png")),
        ("svg", include_bytes!("formats/red.svg")),
        ("webp", include_bytes!("formats/red.webp")),
    ] {
        assert!(decode(bytes.to_vec()).is_some(), "{name}");
    }
}

#[test]
fn a_change_to_the_account_reaches_the_server_and_comes_back() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench.service.follow(Attempt(1), token.clone());
    assert!(matches!(bench.any(), Answer::Own(own) if own.status == "online"));
    let change = Change::Status {
        status: "idle".into(),
        resets_at: None,
    };
    bench
        .service
        .change(Attempt(1), token.clone(), change.clone());
    let (mut told, mut seen) = (false, false);
    while !(told && seen) {
        match bench.any() {
            Answer::Changed(what, result) => told = what == change && result == Ok(()),
            Answer::Own(own) => seen = own.status == "idle",
            _ => {}
        }
    }
    let empty = json!({ "code": "INVALID_FORM_BODY" });
    bench.mock.refuse(Some((400, empty)));
    bench.service.change(Attempt(1), token, change);
    loop {
        if let Answer::Changed(_, result) = bench.any() {
            assert!(result.is_err());
            break;
        }
    }
}

#[test]
fn invite_delivery_creates_a_dm_and_reports_the_recipient() {
    let mut bench = Bench::new();
    let token = Secret::new(bench.mock.sign_in());
    bench
        .service
        .create_invite("1".into(), token.clone(), "102".into(), 42);
    let FileNews::InviteCreated {
        request: 42,
        result: Ok((url, Some(604800))),
        ..
    } = bench.files.recv_timeout(Duration::from_secs(5)).unwrap()
    else {
        panic!("expected an invite valid for seven days");
    };
    assert!(url.ends_with("/invite/fluxer-mock"));
    bench.service.send_invite(
        "1".into(),
        token,
        42,
        "2".into(),
        Draft {
            sticker: None,
            nonce: "123".into(),
            text: url,
            files: vec![],
            reply: None,
            reply_mention: true,
        },
    );
    let (done, quit) = channel();
    bench.service.shut_down(move || done.send(()).unwrap());
    quit.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        matches!(bench.files.try_recv().unwrap(),FileNews::InviteSent{request:42,recipient,ok:true,..} if recipient=="2")
    );
}

#[test]
fn inline_gif_retains_both_frames() {
    let bytes = include_bytes!("formats/motion.gif");
    let image = decode_motion(bytes.to_vec(), 4096 * 4096).unwrap();
    assert!(image.is_animated());
    assert_eq!(image.frame_count(), 2);
}

#[test]
fn an_asset_kept_on_disk_needs_no_download_and_goes_with_the_login() {
    let mut bench = Bench::new();
    let folder = std::env::temp_dir().join(format!("fluxer-red-assets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    bench.service.keep_assets_in(folder.clone());
    let kept = || std::fs::read_dir(&folder).map_or(0, Iterator::count);
    let icon = || Asset::Icon {
        community: "10".into(),
        hash: "ico-fluxer".into(),
    };
    let loads = || {
        bench.service.asset(icon());
        let news = bench.files.recv_timeout(Duration::from_secs(10));
        matches!(news, Ok(FileNews::Asset { image: Some(_), .. }))
    };
    assert!(loads());
    assert_eq!(kept(), 1);

    // A file that isn't an image any more is downloaded again.
    let path = std::fs::read_dir(&folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let downloaded = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"damaged").unwrap();
    assert!(loads());
    assert_eq!(std::fs::read(&path).unwrap(), downloaded);

    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("not signed in");
    };
    bench.service.sign_out(account.token);
    while folder.exists() {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_server_is_looked_for_again_only_after_a_failure() {
    let mut bench = Bench::new();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    let Answer::SignedIn(account) = bench.next() else {
        panic!("not signed in");
    };
    let answers = |bench: &mut Bench| {
        bench
            .service
            .favorite_channels(Attempt(1), account.token.clone(), None);
        matches!(bench.next(), Answer::FavoriteChannels(Ok(_)))
    };
    bench.mock.refuse_discovery(true);
    assert!(answers(&mut bench));
    bench.mock.refuse(Some((503, json!({}))));
    assert!(!answers(&mut bench));
    bench.mock.refuse(None);
    assert!(!answers(&mut bench));
    bench.mock.refuse_discovery(false);
    assert!(answers(&mut bench));
}
