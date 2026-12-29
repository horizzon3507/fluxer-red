use rune::{ClipboardContent, Env, KeyEvent, Mods, Runtime};

use super::*;
use crate::app;

fn start(scene: &str) -> Runtime<State> {
    start_sized(scene, (360., 480.))
}

fn start_sized(scene: &str, size: (f32, f32)) -> Runtime<State> {
    let spec = app::spec();
    let (_, set) = spec.scenes.iter().find(|(name, _)| *name == scene).unwrap();
    let mut state = State::new();
    set(&mut state);
    let mut rt = Runtime::new(state, spec.view, size, Env::new(true, 2.0));
    settle(&mut rt);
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

fn key(rt: &mut Runtime<State>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt);
}

fn write(rt: &mut Runtime<State>, words: &str) {
    press(rt, FIELD);
    rt.paste(words);
    settle(rt);
}

fn compose(rt: &Runtime<State>) -> &Compose {
    &rt.state.desk.channels["102"]
}

fn field(rt: &Runtime<State>) -> &str {
    &compose(rt).text.text
}

fn sent(rt: &Runtime<State>) -> Vec<&str> {
    let queue = compose(rt).queue.iter();
    queue.map(|out| out.draft.text.as_str()).collect()
}

fn finish(rt: &mut Runtime<State>, result: Result<(), NetError>) {
    let draft = compose(rt).queue[0].draft.clone();
    let transfer = compose(rt).sending.clone().unwrap();
    rt.update(move |s, _| s.on_written("102", &Write::Send(draft, transfer), result));
    settle(rt);
}

fn offline() -> NetError {
    NetError::Unreachable(String::new())
}

#[test]
fn return_sends_and_shift_return_starts_a_line() {
    let mut rt = start("chat");
    write(&mut rt, "Oi");
    key(&mut rt, Key::Enter, true);
    rt.paste("gente");
    key(&mut rt, Key::Enter, false);
    assert_eq!(sent(&rt), ["Oi\ngente"]);
    assert_eq!(field(&rt), "");
    // The field is still ready for the next one.
    rt.paste("  ");
    key(&mut rt, Key::Enter, false);
    assert_eq!(sent(&rt).len(), 1);
    finish(&mut rt, Ok(()));
    assert!(sent(&rt).is_empty());
}

#[test]
fn messages_go_one_at_a_time_and_a_retry_is_the_same_message() {
    let mut rt = start("chat");
    for words in ["Um", "Dois"] {
        write(&mut rt, words);
        key(&mut rt, Key::Enter, false);
    }
    assert_eq!(sent(&rt), ["Um", "Dois"]);
    let nonce = compose(&rt).queue[0].draft.nonce.clone();
    assert_ne!(compose(&rt).queue[1].draft.nonce, nonce);
    finish(&mut rt, Err(offline()));
    assert_eq!(compose(&rt).first, Phase::Failed(Refusal::Offline));
    press(&mut rt, "send-again");
    assert_eq!(compose(&rt).first, Phase::Busy);
    assert_eq!(compose(&rt).queue[0].draft.nonce, nonce);
    finish(&mut rt, Ok(()));
    assert_eq!(sent(&rt), ["Dois"]);
    assert_eq!(compose(&rt).first, Phase::Busy);
}

#[test]
fn a_message_that_failed_can_go_back_to_the_field() {
    let mut rt = start("chat-writing");
    press(&mut rt, "step-back");
    press(&mut rt, "take-back");
    assert_eq!(
        field(&rt),
        "Que horas começa?\nCombinado! Levo o bolo\ne o café."
    );
    assert_eq!(sent(&rt), ["Posso levar alguém?"]);
    assert_eq!(compose(&rt).first, Phase::Busy);
}

#[test]
fn thread_reads_and_replies() {
    let mut rt = start("chat-thread");
    assert_eq!(rt.state.chat.as_ref().unwrap().channel, "106");
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    rt.paste("Sim!");
    key(&mut rt, Key::Enter, false);
    let reply = &rt.state.desk.channels["106"].queue[0].draft;
    assert_eq!(reply.text, "Sim!");
    assert_eq!(reply.reply.as_deref(), Some("3"));
    assert!(rt.state.desk.channels["102"].queue.is_empty());
}

#[test]
fn an_answer_names_its_message() {
    let mut rt = start("chat");
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    rt.paste("Valeu");
    key(&mut rt, Key::Enter, false);
    assert_eq!(compose(&rt).queue[0].draft.reply.as_deref(), Some("3"));
    assert_eq!(compose(&rt).answer, None);
}

#[test]
fn an_edit_starts_with_the_source_and_gives_the_draft_back() {
    let mut rt = start("chat-mine");
    write(&mut rt, "Rascunho");
    press(&mut rt, "more-5");
    press(&mut rt, "edit");
    assert_eq!(field(&rt), "Minha **mensagem**");
    rt.paste("!");
    key(&mut rt, Key::Enter, false);
    let edit = |result| {
        move |s: &mut State, _: &mut Tx| {
            let write = Write::Edit {
                id: "5".into(),
                text: "Minha **mensagem**!".into(),
            };
            s.on_written("102", &write, result);
        }
    };
    rt.update(edit(Err(offline())));
    settle(&mut rt);
    assert_eq!(field(&rt), "Minha **mensagem**!");
    assert!(rt.find("problem").is_some());
    key(&mut rt, Key::Enter, false);
    rt.update(edit(Ok(())));
    settle(&mut rt);
    assert_eq!(field(&rt), "Rascunho");
}

#[test]
fn up_edits_the_last_message_and_escape_leaves_it() {
    let mut rt = start("chat-mine");
    press(&mut rt, FIELD);
    key(&mut rt, Key::Up, false);
    assert_eq!(field(&rt), "Minha **mensagem**");
    key(&mut rt, Key::Escape, false);
    assert_eq!(field(&rt), "");
    assert!(compose(&rt).edit.is_none());
}

#[test]
fn only_the_author_can_edit_or_delete_and_deleting_asks_first() {
    let mut rt = start("chat-mine");
    press(&mut rt, "more-3");
    assert!(rt.find("answer").is_some());
    assert!(rt.find("delete").is_none());
    key(&mut rt, Key::Escape, false);
    press(&mut rt, "more-5");
    press(&mut rt, "delete");
    press(&mut rt, "keep");
    assert!(rt.state.desk.deletion.is_none());
    press(&mut rt, "more-5");
    press(&mut rt, "delete");
    press(&mut rt, "delete-now");
    assert_eq!(rt.state.desk.deletion.as_ref().unwrap().phase, Phase::Busy);
    rt.update(|s, _| s.on_written("102", &Write::Delete { id: "5".into() }, Ok(())));
    assert!(rt.state.desk.deletion.is_none());
}

#[test]
fn a_draft_waits_for_its_channel_but_not_for_another_account() {
    let mut rt = start("chat");
    write(&mut rt, "Depois eu termino");
    rt.update(|s, tx| s.go_to_channel("200", tx));
    settle(&mut rt);
    assert_eq!(rt.state.desk.channels["200"].text.text, "");
    rt.update(|s, tx| s.go_to_channel("102", tx));
    assert_eq!(field(&rt), "Depois eu termino");
    rt.update(|s, tx| s.on(crate::session::Event::SignOut, tx));
    assert!(rt.state.desk.channels.is_empty());
}

#[test]
fn the_server_says_how_long_to_wait() {
    let error = |code: &str, status, wait: Option<f32>| NetError::Api {
        status,
        code: code.into(),
        retry_after: wait.map(std::time::Duration::from_secs_f32),
    };
    let slow = error("SLOWMODE_RATE_LIMITED", 400, Some(2.4));
    assert_eq!(refusal(&slow), Refusal::Wait(3));
    let gone = error("UNKNOWN_MESSAGE", 404, None);
    assert_eq!(refusal(&gone), Refusal::Gone);
    assert_eq!(refusal(&error("", 403, None)), Refusal::Forbidden);
}

#[test]
fn the_first_line_keeps_its_indentation() {
    assert_eq!(tidy("\n \n  - um\n- dois \n\n"), "  - um\n- dois");
    assert_eq!(tidy(" \n "), "");
    let mut rt = start("chat");
    write(&mut rt, "  - um");
    key(&mut rt, Key::Enter, false);
    assert_eq!(sent(&rt), ["  - um"]);
}

#[test]
fn what_is_typed_while_an_edit_saves_stays() {
    let mut rt = start("chat-mine");
    press(&mut rt, FIELD);
    key(&mut rt, Key::Up, false);
    rt.paste("!");
    key(&mut rt, Key::Enter, false);
    rt.paste("!");
    settle(&mut rt);
    let write = Write::Edit {
        id: "5".into(),
        text: "Minha **mensagem**!".into(),
    };
    rt.update(move |s, _| s.on_written("102", &write, Ok(())));
    settle(&mut rt);
    assert_eq!(field(&rt), "Minha **mensagem**!!");
    assert_eq!(compose(&rt).edit.as_ref().unwrap().phase, Phase::Idle);
}

#[test]
fn a_message_that_failed_waits_for_the_edit_to_end() {
    let mut rt = start("chat-mine");
    write(&mut rt, "Oi");
    key(&mut rt, Key::Enter, false);
    finish(&mut rt, Err(offline()));
    key(&mut rt, Key::Up, false);
    rt.paste("!");
    settle(&mut rt);
    press(&mut rt, "take-back");
    assert_eq!(field(&rt), "Minha **mensagem**!");
    assert_eq!(sent(&rt), ["Oi"]);
    press(&mut rt, "step-back");
    press(&mut rt, "take-back");
    assert_eq!(field(&rt), "Oi");
}

#[test]
fn a_message_that_failed_does_not_join_the_answer_to_another() {
    let mut rt = start("chat-mine");
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    rt.paste("Valeu");
    key(&mut rt, Key::Enter, false);
    finish(&mut rt, Err(offline()));
    press(&mut rt, "more-5");
    press(&mut rt, "answer");
    rt.paste("Aliás");
    settle(&mut rt);
    press(&mut rt, "take-back");
    assert_eq!(field(&rt), "Aliás");
    press(&mut rt, "step-back");
    press(&mut rt, "take-back");
    assert_eq!(field(&rt), "Valeu\nAliás");
    assert_eq!(compose(&rt).answer.as_ref().unwrap().id, "3");
}

fn file(name: &str) -> Attachment {
    Attachment {
        name: name.into(),
        bytes: vec![1].into(),
    }
}

/// What the service says after reading these files.
fn read(rt: &mut Runtime<State>, files: &[&str], refused: Option<Trouble>) {
    let files = files.iter().map(|name| file(name)).collect();
    rt.update(move |s, _| {
        s.compose().unwrap().reading += 1;
        s.on_files_read("102", files, refused);
    });
    settle(rt);
}

fn names(files: &[Attachment]) -> Vec<&str> {
    files.iter().map(|file| file.name.as_str()).collect()
}

#[test]
fn a_file_goes_without_words_and_comes_back_when_it_fails() {
    let mut rt = start("chat");
    read(&mut rt, &["a.png", "b.txt"], None);
    rt.update(|s, _| s.prefs.now.show_send_button = true);
    settle(&mut rt);
    press(&mut rt, "send");
    assert_eq!(
        names(&compose(&rt).queue[0].draft.files),
        ["a.png", "b.txt"]
    );
    assert!(compose(&rt).files.is_empty());

    finish(&mut rt, Err(offline()));
    read(&mut rt, &["c.txt"], None);
    write(&mut rt, "Oi");
    press(&mut rt, "take-back");
    assert_eq!(names(&compose(&rt).files), ["a.png", "b.txt", "c.txt"]);
    assert_eq!(field(&rt), "Oi");
}

#[test]
fn a_message_waits_for_its_files() {
    let mut rt = start("chat");
    rt.update(|s, _| s.compose().unwrap().reading = 1);
    write(&mut rt, "Olha");
    key(&mut rt, Key::Enter, false);
    assert!(sent(&rt).is_empty());
    rt.update(|s, _| s.on_files_read("102", vec![file("a.png")], None));
    key(&mut rt, Key::Enter, false);
    assert_eq!(sent(&rt), ["Olha"]);
    assert_eq!(names(&compose(&rt).queue[0].draft.files), ["a.png"]);

    // Files nobody waits for, as after signing out, go nowhere.
    rt.update(|s, _| s.on_files_read("102", vec![file("b.png")], None));
    assert!(compose(&rt).files.is_empty());
}

#[test]
fn a_message_has_at_most_ten_files() {
    let mut rt = start("chat");
    read(&mut rt, &["x"; 8], None);
    read(&mut rt, &["a", "b", "c"], None);
    assert_eq!(compose(&rt).files.len(), 10);
    assert_eq!(compose(&rt).trouble, Some(Trouble::TooMany));

    rt.update(|s, _| s.prefs.now.show_send_button = true);
    settle(&mut rt);
    press(&mut rt, "send");
    finish(&mut rt, Err(offline()));
    read(&mut rt, &["d"], None);
    press(&mut rt, "take-back");
    assert_eq!(names(&compose(&rt).files), ["d"]);
}

#[test]
fn an_image_is_pasted_and_an_edit_takes_no_files() {
    let image = rune::ClipboardImage::from_rgba(1, 1, &[255, 0, 0, 255]).unwrap();
    let paste = |words: &str| ClipboardContent::new(words).with_image(image.clone());
    let mut rt = start("chat-mine");
    let (alone, with_words) = (paste(""), paste("tabela"));
    rt.update(move |s, _| {
        assert!(s.paste(&alone));
        assert!(!s.paste(&with_words));
    });
    assert_eq!(names(&compose(&rt).files), ["imagem.png"]);

    write(&mut rt, "");
    key(&mut rt, Key::Up, false);
    assert!(compose(&rt).edit.is_some());
    let alone = paste("");
    rt.update(move |s, _| assert!(s.paste(&alone)));
    assert_eq!(compose(&rt).trouble, Some(Trouble::Editing));
    key(&mut rt, Key::Escape, false);
    assert_eq!(compose(&rt).trouble, None);
    assert_eq!(names(&compose(&rt).files), ["imagem.png"]);
}

#[test]
fn a_cancelled_message_goes_back_to_the_field_and_the_next_one_goes() {
    let mut rt = start("chat");
    write(&mut rt, "Sem anexo");
    key(&mut rt, Key::Enter, false);
    assert!(rt.find("cancel-sending").is_none());
    finish(&mut rt, Ok(()));

    read(&mut rt, &["a.png"], None);
    write(&mut rt, "Olha");
    key(&mut rt, Key::Enter, false);
    write(&mut rt, "Viu?");
    key(&mut rt, Key::Enter, false);
    let draft = compose(&rt).queue[0].draft.clone();
    let transfer = compose(&rt).sending.clone().unwrap();
    press(&mut rt, "cancel-sending");
    assert_eq!(field(&rt), "Olha");
    assert_eq!(names(&compose(&rt).files), ["a.png"]);
    assert_eq!(sent(&rt), ["Viu?"]);

    // What is left of it doesn't touch the next one.
    let late = Write::Send(draft, transfer);
    rt.update(move |s, _| s.on_written("102", &late, Err(offline())));
    assert_eq!(compose(&rt).first, Phase::Busy);
}

#[test]
fn a_message_cancelled_during_an_edit_waits_for_it() {
    let mut rt = start("chat-mine");
    read(&mut rt, &["a.png"], None);
    rt.update(|s, _| s.prefs.now.show_send_button = true);
    settle(&mut rt);
    press(&mut rt, "send");
    press(&mut rt, FIELD);
    key(&mut rt, Key::Up, false);
    let edited = field(&rt).to_owned();
    press(&mut rt, "cancel-sending");
    assert_eq!(compose(&rt).first, Phase::Failed(Refusal::Cancelled));
    assert_eq!(field(&rt), edited);
    key(&mut rt, Key::Escape, false);
    press(&mut rt, "take-back");
    assert_eq!(names(&compose(&rt).files), ["a.png"]);
}

fn reacted(rt: &mut Runtime<State>, name: &str, result: Result<(), NetError>) {
    let write = Write::React {
        me: "1".into(),
        id: "3".into(),
        emoji: fluxer_red_net::Emoji {
            name: name.into(),
            id: String::new(),
        },
        on: true,
    };
    rt.update(move |s, _| s.on_written("102", &write, result));
    settle(rt);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    let elements = rt.elements();
    let found = elements.iter().find(|e| e.focused)?;
    found.key.as_ref().map(ToString::to_string)
}

#[test]
fn a_reaction_is_chosen_with_the_keyboard() {
    let mut rt = start("chat");
    rt.set_viewport((360., 720.), 2.);
    settle(&mut rt);
    rt.update(|s, _| {
        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(dir),
            ..
        } = &mut s.session
        {
            for guild in &mut dir.communities {
                guild.emojis.clear();
            }
        }
    });
    press(&mut rt, "more-3");
    press(&mut rt, "react");
    assert!(rt.state.desk.reactions.choosing("3"));
    key(&mut rt, Key::Down, false);
    assert_eq!(focused(&rt).as_deref(), Some("react-0"));
    key(&mut rt, Key::Right, false);
    assert_eq!(focused(&rt).as_deref(), Some("react-1"));
    key(&mut rt, Key::Enter, false);
    assert!(rt.state.desk.reactions.is_busy("3", "😃"));
    assert!(!rt.state.desk.reactions.choosing("3"));

    press(&mut rt, "more-2");
    press(&mut rt, "react");
    key(&mut rt, Key::Enter, false);
    assert!(!rt.state.desk.reactions.choosing("2"));
    assert!(rt.state.desk.reactions.is_busy("2", "😃"));
    press(&mut rt, "more-3");
    press(&mut rt, "react");
    key(&mut rt, Key::Escape, false);
    assert!(!rt.state.desk.reactions.choosing("3"));
}

#[test]
fn a_refused_reaction_says_why_until_the_next_one() {
    let mut rt = start("chat");
    press(&mut rt, "reaction-3-❤️");
    assert!(rt.state.desk.reactions.is_busy("3", "❤️"));
    let refused = NetError::Api {
        status: 400,
        code: "MAX_REACTIONS".into(),
        retry_after: None,
    };
    reacted(&mut rt, "❤️", Err(refused));
    assert!(!rt.state.desk.reactions.is_busy("3", "❤️"));
    assert!(rt.find("problem").is_some());
    press(&mut rt, "reaction-3-🎉");
    assert!(rt.find("problem").is_none());
}

#[test]
fn others_are_told_only_while_something_new_is_written() {
    let mut rt = start("chat");
    let told = |rt: &mut Runtime<State>, clock| rt.state.started_writing(clock).is_some();
    assert!(!told(&mut rt, 0.0));
    rt.state.compose().unwrap().text = TextEdit::new("O");
    assert!(told(&mut rt, 100.0));
    rt.state.compose().unwrap().text = TextEdit::new("Oi");
    assert!(!told(&mut rt, 101.0));
    // Standing still for longer isn't writing.
    assert!(!told(&mut rt, 120.0));
    rt.state.compose().unwrap().text = TextEdit::new("Oi!");
    assert!(told(&mut rt, 121.0));
    rt.state.compose().unwrap().text.clear();
    assert!(!told(&mut rt, 140.0));
}

#[test]
fn someone_writing_shows_until_their_message_or_ten_seconds() {
    let mut rt = start("chat");
    let bia = fluxer_red_net::Person {
        id: "2".into(),
        name: String::new(),
        avatar: String::new(),
        mention: 0,
    };
    let one = bia.clone();
    rt.update(|s, tx| s.on_typing(one, tx));
    settle(&mut rt);
    let shown = rt.elements();
    assert!(
        shown
            .iter()
            .any(|e| format!("{e:?}").contains("Bia está digitando…"))
    );
    assert!(!rt.state.poll_typing(5.0));
    assert!(rt.state.poll_typing(60.0));

    rt.update(|s, tx| s.on_typing(bia, tx));
    rt.state.desk.typing.sent("2");
    assert!(!rt.state.poll_typing(120.0));
}

#[test]
fn a_draft_that_comes_back_after_an_edit_is_not_new() {
    let mut rt = start("chat-mine");
    write(&mut rt, "Rascunho");
    rt.state.started_writing(0.0);
    press(&mut rt, "more-5");
    press(&mut rt, "edit");
    assert_eq!(rt.state.started_writing(20.0), None);
    key(&mut rt, Key::Escape, false);
    assert_eq!(field(&rt), "Rascunho");
    assert_eq!(rt.state.started_writing(40.0), None);
    rt.state.compose().unwrap().text = TextEdit::new("Rascunho!");
    assert!(rt.state.started_writing(60.0).is_some());
}

#[test]
fn a_published_message_does_not_stay_as_sending_while_confirmation_waits() {
    let mut rt = start("chat");
    for words in ["Um", "Dois"] {
        write(&mut rt, words);
        key(&mut rt, Key::Enter, false);
    }
    let first = compose(&rt).queue[0].draft.clone();
    let transfer = compose(&rt).sending.clone().unwrap();
    let second_nonce = compose(&rt).queue[1].draft.nonce.clone();

    // The gateway delivers the published message before the HTTP confirmation returns.
    let mut page = rt.state.chat.as_ref().unwrap().page().unwrap().clone();
    let mut published = crate::chat::sample_of("1", "Marina", "5", "Um");
    published.nonce = first.nonce.clone();
    page.messages.push(published);
    let attempt = rt.state.chat.as_ref().unwrap().attempt;
    rt.update(move |s, tx| s.on_room(attempt, fluxer_red_net::RoomNews::Page(page), tx));
    settle(&mut rt);

    // Only the published message is shown; its "Enviando…" copy is gone and the next one goes.
    assert!(rt.find(&format!("out-{}", first.nonce)).is_none());
    assert!(rt.find(&format!("out-{second_nonce}")).is_some());
    assert_eq!(sent(&rt), ["Dois"]);
    assert_eq!(compose(&rt).first, Phase::Busy);

    // A late HTTP answer (success or timeout) for the first one does not disturb the second.
    let late = Write::Send(first, transfer);
    rt.update(move |s, _| s.on_written("102", &late, Err(offline())));
    settle(&mut rt);
    assert_eq!(sent(&rt), ["Dois"]);
    assert_eq!(compose(&rt).first, Phase::Busy);
}

#[test]
fn a_readonly_channel_hides_the_compose_field_and_blocks_writing() {
    let mut rt = start("chat-readonly");
    assert!(rt.find(FIELD).is_none());
    assert!(rt.find("send").is_none());
    assert!(rt.find("attach").is_none());
    assert!(rt.find("read-only").is_some());
    press(&mut rt, "more-3");
    assert!(rt.find("answer").is_none());
    assert!(rt.find("edit").is_none());
    assert!(rt.find("delete").is_none());
    assert!(rt.find("react").is_some());
}

#[test]
fn a_moderator_can_delete_other_peoples_messages_without_editing_them() {
    let mut rt = start("chat-moderator");
    // Menu is open on message "3" (authored by Caio, not Marina).
    assert!(rt.find("edit").is_none());
    assert!(rt.find("delete").is_some());
    press(&mut rt, "delete");
    press(&mut rt, "delete-now");
    assert_eq!(rt.state.desk.deletion.as_ref().unwrap().phase, Phase::Busy);
    rt.update(|s, _| s.on_written("102", &Write::Delete { id: "3".into() }, Ok(())));
    assert!(rt.state.desk.deletion.is_none());
}

#[test]
fn a_moderator_in_a_readonly_channel_cannot_write_but_can_delete() {
    let mut rt = start("chat-readonly");
    rt.update(|s, _| {
        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(dir),
            ..
        } = &mut s.session
        {
            dir.communities[0].channels[0].can_delete = true;
        }
    });
    assert!(rt.find(FIELD).is_none());
    assert!(rt.find("read-only").is_some());
    press(&mut rt, "more-3");
    assert!(rt.find("answer").is_none());
    assert!(rt.find("edit").is_none());
    assert!(rt.find("delete").is_some());
    press(&mut rt, "delete");
    assert!(rt.state.desk.deletion.is_some());
}

#[test]
fn the_author_can_still_edit_their_own_message_in_a_readonly_channel() {
    let mut rt = start("chat-mine");
    rt.update(|s, _| {
        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(dir),
            ..
        } = &mut s.session
        {
            dir.communities[0].channels[2].can_write = false;
        }
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.find(FIELD).is_none());
    assert!(rt.find("read-only").is_some());
    press(&mut rt, "more-5");
    assert!(rt.find("answer").is_none());
    assert!(rt.find("edit").is_some());
    press(&mut rt, "edit");
    assert!(rt.find(FIELD).is_some());
    assert!(rt.find("attach").is_none());
    press(&mut rt, "insert-emoji");
    press(&mut rt, "react-0");
    assert!(field(&rt).contains("😀"));
    press(&mut rt, "step-back");
    assert!(rt.find(FIELD).is_none());
    assert!(rt.find("read-only").is_some());
}

#[test]
fn a_reaction_shows_immediately_and_rolls_back_on_refusal() {
    let mut rt = start("chat");
    let reaction = |rt: &Runtime<State>, name: &str| {
        rt.state
            .message("3")
            .unwrap()
            .reactions
            .iter()
            .find(|r| r.name == name)
            .map(|r| (r.count, r.mine))
    };

    // Adding to an existing reaction updates immediately and rolls back on refusal.
    assert_eq!(reaction(&rt, "❤️"), Some((1, false)));
    press(&mut rt, "reaction-3-❤️");
    assert_eq!(reaction(&rt, "❤️"), Some((2, true)));
    reacted(&mut rt, "❤️", Err(offline()));
    assert_eq!(reaction(&rt, "❤️"), Some((1, false)));
    assert!(rt.find("problem").is_some());

    // Adding a new reaction via picker appears immediately and disappears on refusal.
    assert_eq!(reaction(&rt, "😀"), None);
    press(&mut rt, "more-3");
    press(&mut rt, "react");
    rt.paste("grinning face");
    settle(&mut rt);
    key(&mut rt, Key::Enter, false);
    assert_eq!(reaction(&rt, "😀"), Some((1, true)));
    reacted(&mut rt, "😀", Err(offline()));
    assert_eq!(reaction(&rt, "😀"), None);

    // Removing own reaction decrements immediately and restores on refusal.
    assert_eq!(reaction(&rt, "🎉"), Some((12, true)));
    press(&mut rt, "reaction-3-🎉");
    assert_eq!(reaction(&rt, "🎉"), Some((11, false)));
    reacted(&mut rt, "🎉", Err(offline()));
    assert_eq!(reaction(&rt, "🎉"), Some((12, true)));
}

#[test]
fn an_edit_shows_immediately_and_rolls_back_on_refusal() {
    let mut rt = start("chat-mine");
    let before = rt.state.message("5").unwrap().clone();
    press(&mut rt, "more-5");
    press(&mut rt, "edit");
    rt.paste("!");
    key(&mut rt, Key::Enter, false);

    // Visible immediately before the server answers.
    let updated = rt.state.message("5").unwrap();
    assert_eq!(updated.source, "Minha **mensagem**!");
    assert!(updated.edited);

    // Server refusal restores the previous message and keeps the draft for retry.
    let edit = |result| {
        move |s: &mut State, _: &mut Tx| {
            let write = Write::Edit {
                id: "5".into(),
                text: "Minha **mensagem**!".into(),
            };
            s.on_written("102", &write, result);
        }
    };
    rt.update(edit(Err(offline())));
    settle(&mut rt);
    let reverted = rt.state.message("5").unwrap();
    assert_eq!(reverted.source, before.source);
    assert_eq!(reverted.blocks, before.blocks);
    assert_eq!(reverted.edited, before.edited);
    assert!(rt.find("problem").is_some());

    // Retrying applies immediately again and commits on Ok.
    key(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.message("5").unwrap().source, "Minha **mensagem**!");
    rt.update(edit(Ok(())));
    settle(&mut rt);
    assert_eq!(rt.state.message("5").unwrap().source, "Minha **mensagem**!");
}

#[test]
fn a_deletion_hides_immediately_and_rolls_back_on_refusal() {
    let mut rt = start("chat-mine");
    assert!(rt.state.message("5").is_some());
    press(&mut rt, "more-5");
    press(&mut rt, "delete");
    press(&mut rt, "delete-now");

    // Gone from the list and dialog closed immediately before the server answers.
    assert!(rt.state.message("5").is_none());
    assert!(rt.find("delete-now").is_none());

    // Refusal brings the message back and shows the error in the dialog.
    rt.update(|s, _| s.on_written("102", &Write::Delete { id: "5".into() }, Err(offline())));
    settle(&mut rt);
    assert!(rt.state.message("5").is_some());
    assert!(rt.find("delete-now").is_some());
    assert!(rt.find("problem").is_some());
}

#[test]
fn cancelling_edit_while_saving_still_rolls_back_on_refusal() {
    let mut rt = start("chat-mine");
    let before = rt.state.message("5").unwrap().clone();
    press(&mut rt, "more-5");
    press(&mut rt, "edit");
    rt.paste("!");
    key(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.message("5").unwrap().source, "Minha **mensagem**!");

    // User cancels the editor while the save is still in flight.
    key(&mut rt, Key::Escape, false);
    assert!(compose(&rt).edit.is_none());

    // Server refuses: the message still rolls back to its original content.
    rt.update(|s, _| {
        let write = Write::Edit {
            id: "5".into(),
            text: "Minha **mensagem**!".into(),
        };
        s.on_written("102", &write, Err(offline()));
    });
    settle(&mut rt);
    let reverted = rt.state.message("5").unwrap();
    assert_eq!(reverted.source, before.source);
    assert_eq!(reverted.blocks, before.blocks);
    assert_eq!(reverted.edited, before.edited);
}

#[test]
fn custom_server_emojis_render_as_images_in_messages_and_reactions() {
    let mut rt = start("chat");
    assert!(rt.find("emoji-3-9-1").is_some());
    assert!(rt.find("reaction-emoji-3-9").is_some());

    assert!(rt.find("reaction-emoji-3-🎉").is_some());

    // When the image is not cached yet, both fall back gracefully to text.
    rt.update(|s, _| s.avatars.forget());
    settle(&mut rt);
    assert!(rt.find("emoji-3-9-1").is_none());
    assert!(rt.find("reaction-emoji-3-9").is_none());
    assert!(rt.find("reaction-3-fluxer9").is_some());

    // Loading the asset brings both images back.
    rt.update(|s, _| {
        s.avatars.put(
            fluxer_red_net::Asset::Emoji {
                id: "9".into(),
                animated: false,
            },
            crate::avatars::sample_image([0xE5, 0xC0, 0x7B], [0xD1, 0x9A, 0x66]),
        );
    });
    settle(&mut rt);
    assert!(rt.find("emoji-3-9-1").is_some());
    assert!(rt.find("reaction-emoji-3-9").is_some());
}

#[test]
fn picker_searches_standard_and_server_emojis_and_accepts_any_unicode() {
    let mut rt = start("chat");
    press(&mut rt, "more-3");
    press(&mut rt, "react");
    assert!(rt.find("reaction-search").is_some());
    assert!(rt.find("react-server-9").is_some());
    assert!(rt.find("react-server-10").is_some());

    // Searching filters both server and standard emojis.
    rt.update(|s, _| super::reactions::open_picker_with_query(s, "3", "bolo"));
    settle(&mut rt);
    assert!(rt.find("react-server-10").is_some());
    assert!(rt.find("react-server-9").is_none());
    assert!(rt.find("react-0").is_none());

    // Selecting a server emoji adds it optimistically with its custom ID.
    press(&mut rt, "react-server-10");
    assert!(rt.state.desk.reactions.is_busy("3", "bolo"));
    let msg = rt.state.message("3").unwrap();
    assert!(
        msg.reactions
            .iter()
            .any(|r| r.name == "bolo" && r.id == "10" && r.mine)
    );

    // Any Unicode emoji typed in the search field can be used directly.
    rt.update(|s, _| super::reactions::open_picker_with_query(s, "3", "🦖🦖"));
    settle(&mut rt);
    assert!(rt.find("react-custom-unicode").is_some());
    press(&mut rt, "react-custom-unicode");
    assert!(rt.state.desk.reactions.is_busy("3", "🦖🦖"));
    let msg = rt.state.message("3").unwrap();
    assert!(
        msg.reactions
            .iter()
            .any(|r| r.name == "🦖🦖" && r.id.is_empty() && r.mine)
    );
}

#[test]
fn reactors_dialog_shows_who_reacted_and_gates_removal_by_moderator_permission() {
    let people = || {
        vec![
            fluxer_red_net::Person {
                id: "1".into(),
                name: "Marina".into(),
                avatar: "ava-marina".into(),
                mention: 0,
            },
            fluxer_red_net::Person {
                id: "2".into(),
                name: "Bia".into(),
                avatar: "ava-bia".into(),
                mention: 0,
            },
        ]
    };
    let party = fluxer_red_net::Emoji {
        name: "🎉".into(),
        id: String::new(),
    };

    // Regular member: sees who reacted and can remove only their own reaction.
    let mut rt = start("chat");
    press(&mut rt, "more-3");
    press(&mut rt, "reactors");
    assert!(rt.state.desk.reactions.is_inspecting("3"));
    rt.update(|s, _| s.on_reactors("102", "3", &party, None, Ok(people())));
    settle(&mut rt);
    assert!(rt.find("reactor-1").is_some());
    assert!(rt.find("reactor-2").is_some());
    assert!(rt.find("remove-reaction-1").is_some());
    assert!(rt.find("remove-reaction-2").is_none());

    // Removing own reaction updates count and removes self from the dialog immediately.
    press(&mut rt, "remove-reaction-1");
    assert!(rt.find("reactor-1").is_none());
    let msg = rt.state.message("3").unwrap();
    let r = msg.reactions.iter().find(|r| r.name == "🎉").unwrap();
    assert_eq!(r.count, 11);
    assert!(!r.mine);

    // Moderator: can remove both own and another user's reaction, rolling back on refusal.
    let mut rt = start("chat-moderator");
    // Close the pre-opened action menu first, then open "Quem reagiu".
    rt.update(|s, _| s.desk.menu = None);
    settle(&mut rt);
    press(&mut rt, "more-3");
    press(&mut rt, "reactors");
    rt.update(|s, _| s.on_reactors("102", "3", &party, None, Ok(people())));
    settle(&mut rt);
    assert!(rt.find("remove-reaction-1").is_some());
    assert!(rt.find("remove-reaction-2").is_some());

    press(&mut rt, "remove-reaction-2");
    assert!(rt.find("reactor-2").is_none());
    let msg = rt.state.message("3").unwrap();
    assert_eq!(
        msg.reactions.iter().find(|r| r.name == "🎉").unwrap().count,
        11
    );

    // Refusal rolls back both the reaction count and Bia's entry.
    let write = Write::RemoveReaction {
        id: "3".into(),
        emoji: party.clone(),
        user: "2".into(),
    };
    let forbidden = NetError::Api {
        status: 403,
        code: "MISSING_PERMISSIONS".into(),
        retry_after: None,
    };
    rt.update(|s, _| s.on_written("102", &write, Err(forbidden)));
    settle(&mut rt);
    assert!(rt.find("reactor-2").is_some());
    let msg = rt.state.message("3").unwrap();
    assert_eq!(
        msg.reactions.iter().find(|r| r.name == "🎉").unwrap().count,
        12
    );
}

#[test]
fn removing_a_card_keeps_the_next_preview_with_its_file() {
    let mut rt = start("chat-attaching");
    assert!(compose(&rt).previews[0].is_some());
    press(&mut rt, "remove");
    assert_eq!(
        names(&compose(&rt).files),
        ["notas da reunião de planejamento do mês.txt"]
    );
    assert!(matches!(compose(&rt).previews.as_slice(), [None]));
    assert!(compose(&rt).trouble.is_none());
}

#[test]
fn narrow_picker_wraps_before_the_window_edge() {
    let rt = start("chat-reacting");
    let (x, y) = rt.find("react-0").unwrap();
    let (last, _) = rt.find("react-4").unwrap();
    let (next, row) = rt.find("react-5").unwrap();
    assert!(last > x && last + 24. <= 360.);
    assert_eq!(next, x);
    assert!(row > y);
}

#[test]
fn the_message_menu_opens_the_reaction_filters_and_escape_dismisses_them() {
    let mut rt = start("chat");
    press(&mut rt, "more-3");
    press(&mut rt, "reactors");
    assert!(rt.find("reaction-filters").is_some());
    assert!(rt.state.desk.reactions.is_inspecting("3"));
    key(&mut rt, Key::Escape, false);
    assert!(rt.find("reaction-filters").is_none());
}

#[test]
fn composer_emoji_inserts_into_the_draft() {
    let mut rt = start("chat");
    press(&mut rt, "insert-emoji");
    assert!(rt.find("twemoji-react-0").is_some());
    press(&mut rt, "react-0");
    assert_eq!(field(&rt), "😀");
    assert!(rt.find("send").is_none());
    rt.set_touch_controls(true);
    settle(&mut rt);
    assert!(rt.find("send").is_some());
}

#[test]
fn suggestions_share_space_with_attached_cards_at_minimum_height() {
    let mut rt = start("chat-attaching");
    write(&mut rt, " :a");
    rt.set_touch_controls(true);
    settle(&mut rt);
    assert!(rt.find("autocomplete").is_some());
    assert!(rt.find("chips").is_some());
    assert!(rt.find("remove").is_some());
    for control in [FIELD, "send"] {
        assert!((0.0..480.).contains(&rt.find(control).unwrap().1));
    }
    press(&mut rt, "remove");
    assert_eq!(compose(&rt).files.len(), 1);
    key(&mut rt, Key::Escape, false);
    assert!(rt.find("chips").is_some());
}

#[test]
fn plus_opens_a_single_file_action_until_escape() {
    let mut rt = start("chat");
    press(&mut rt, "attach");
    assert!(rt.find("upload-file").is_some() && rt.find("upload-image").is_none());
    key(&mut rt, Key::Escape, false);
    assert!(rt.find("upload-file").is_none());
}

#[test]
fn the_reaction_row_opens_the_same_picker_as_the_menu() {
    let mut rt = start("chat");
    press(&mut rt, "add-reaction-3");
    assert!(rt.find("reaction-search").is_some());
}

#[test]
fn official_catalog_includes_aliases_tones_and_each_category() {
    let choices = &*emoji::CHOICES;
    assert_eq!(choices.iter().filter(|e| !e.tone).count(), 1940);
    assert_eq!(choices[0].glyph, "😀");
    for choice in choices {
        assert!(
            crate::twemoji::lookup(choice.glyph).is_some(),
            "{}",
            choice.glyph
        );
    }
    for &(key, _, _) in &emoji::GROUPS[1..] {
        assert!(choices.iter().any(|e| e.group == key));
    }
    assert!(
        choices
            .iter()
            .any(|e| e.glyph == "👍" && e.aliases.contains(":+1:"))
    );
    assert!(choices.iter().any(|e| e.glyph == "👍🏻" && e.tone));
}

#[test]
fn twemoji_tracks_the_visible_category_without_losing_focus_targets() {
    let mut rt = start_sized("chat-reacting", (1440., 900.));
    let flag = emoji::CHOICES
        .iter()
        .position(|e| e.group == "flags")
        .unwrap();
    let image = format!("twemoji-react-{flag}");
    assert!(rt.find("twemoji-react-0").is_some());
    assert!(rt.find(&image).is_none());
    press(&mut rt, "jump-flags");
    assert!(
        rt.find(&image).is_some(),
        "offset {:?} flag {:?} scroll {:?}",
        rt.scroll_offset_f64("emoji-scroll"),
        rt.find(&format!("react-{flag}")),
        rt.find("emoji-scroll")
    );
    assert!(rt.find("twemoji-react-0").is_none());
    press(&mut rt, "jump-people");
    assert!(rt.find("twemoji-react-0").is_some());
}

#[test]
fn broadcast_mentions_require_channel_permission() {
    let mut rt = start("chat");
    write(&mut rt, "@every");
    assert!(rt.find("autocomplete").is_none());
    rt.update(|s, _| {
        if let crate::session::Session::SignedIn {
            link: crate::session::Link::Live(dir),
            ..
        } = &mut s.session
        {
            dir.communities[0].channels[2].can_mention_everyone = true;
        }
    });
    settle(&mut rt);
    press(&mut rt, "ac-0");
    assert_eq!(field(&rt), "@everyone ");
}

#[test]
fn sticker_search_preserves_the_draft_and_sends_only_the_selection() {
    let mut rt = start("chat-stickers");
    key(&mut rt, Key::Escape, false);
    write(&mut rt, "meu texto");
    press(&mut rt, "insert-sticker");
    press(&mut rt, "expression-search");
    rt.paste("fogo");
    settle(&mut rt);
    assert!(rt.find("sticker-1f44b").is_none());
    press(&mut rt, "sticker-1f525");
    assert_eq!(field(&rt), "meu texto");
    let draft = &compose(&rt).queue[0].draft;
    assert_eq!(draft.sticker.as_ref().unwrap().id, "1f525");
    assert!(draft.text.is_empty());
    assert!(rt.find("expression-search").is_none());
}

#[test]
fn switching_pickers_and_escape_do_not_send() {
    let mut rt = start("chat");
    write(&mut rt, "rascunho");
    press(&mut rt, "insert-emoji");
    assert!(rt.find("reaction-search").is_some());
    press(&mut rt, "insert-sticker");
    assert!(rt.find("reaction-search").is_none());
    assert_eq!(field(&rt), "rascunho");
    press(&mut rt, "tab-GIFs");
    press(&mut rt, "tab-Figurinhas");
    assert!(rt.find("expression-search").is_some());
    key(&mut rt, Key::Escape, false);
    assert!(rt.find("expression-search").is_none());
    assert!(sent(&rt).is_empty());
}

#[test]
fn gif_search_ignores_old_results_and_queues_the_share_link() {
    use fluxer_red_net::{Gif, GifAction};
    let mut rt = start("chat");
    write(&mut rt, "guardado");
    press(&mut rt, "insert-gif");
    let old = rt.state.desk.expressions.request();
    press(&mut rt, "expression-search");
    rt.paste("gato");
    settle(&mut rt);
    let current = rt.state.desk.expressions.request();
    let result = |url: &str| {
        Some(vec![Gif {
            title: "Gato".into(),
            preview: String::new(),
            action: GifAction::Share(url.into()),
        }])
    };
    rt.update(move |s, _| {
        s.receive_gifs(current, result("https://klipy.com/gifs/cat"));
        s.receive_gifs(old, result("https://klipy.com/gifs/dog"));
    });
    settle(&mut rt);
    press(&mut rt, "gif-0");
    assert_eq!(sent(&rt), ["https://klipy.com/gifs/cat"]);
    assert_eq!(field(&rt), "guardado");
}

#[test]
#[ignore = "run alone with --release --ignored --nocapture to measure opening the picker"]
fn picker_open_time() {
    let mut rt = start_sized("chat", (1440., 900.));
    for _ in 0..11 {
        let start = std::time::Instant::now();
        rt.update(|s, _| super::reactions::open_picker_with_query(s, "3", ""));
        rt.frame(1. / 60.);
        let elapsed = start.elapsed();
        assert!(rt.find("react-0").is_some());
        println!("open_us {}", elapsed.as_micros());
        rt.update(|s, _| s.close_picker());
        settle(&mut rt);
    }
}

#[test]
fn search_cannot_submit_a_collapsed_result() {
    let mut rt = start("chat");
    rt.update(|s, _| super::reactions::open_picker_with_query(s, "3", "grinning face"));
    settle(&mut rt);
    assert!(rt.find("react-0").is_some());
    press(&mut rt, "emoji-section-people");
    assert!(rt.find("react-0").is_none());
    press(&mut rt, "reaction-search");
    key(&mut rt, Key::Enter, false);
    assert!(!rt.state.desk.reactions.is_busy("3", "😀"));
}

#[test]
fn author_tag_matches_without_members_sidebar() {
    let mut rt = start("chat");
    rt.update(|s, _| {
        let mut msg = crate::chat::sample("3", "Olá");
        msg.author_tag = "beatriz#3141".into();
        s.chat = Some(crate::app::sample_chat(vec![msg]));
    });
    write(&mut rt, "@beatriz#31");
    let (_, candidates) = crate::autocomplete::candidates(&rt.state).unwrap();
    assert_eq!(candidates[0].label, "Bia");
}

#[test]
fn a_refused_sticker_does_not_hold_later_messages() {
    let mut rt = start("chat-stickers");
    press(&mut rt, "sticker-1f525");
    write(&mut rt, "próxima");
    key(&mut rt, Key::Enter, false);
    assert_eq!(sent(&rt), ["", "próxima"]);
    finish(
        &mut rt,
        Err(NetError::Api {
            status: 403,
            code: "MISSING_PERMISSIONS".into(),
            retry_after: None,
        }),
    );
    assert!(rt.find("sticker-refused").is_some());
    assert_eq!(sent(&rt), ["próxima"]);
    finish(&mut rt, Ok(()));
    assert!(sent(&rt).is_empty());
    press(&mut rt, "dismiss-sticker-error");
    assert!(rt.find("sticker-refused").is_none());
}

#[test]
fn direct_messages_do_not_offer_community_stickers() {
    let mut rt = start("chat-stickers");
    assert!(rt.find("sticker-1f525").is_some());
    rt.update(|s, _| s.home.go_to(None));
    settle(&mut rt);
    assert!(rt.find("sticker-1f525").is_none());
}

#[test]
fn slowmode_keeps_the_sticker_for_manual_retry_without_holding_the_queue() {
    let mut rt = start("chat-stickers");
    press(&mut rt, "sticker-1f525");
    let nonce = compose(&rt).queue[0].draft.nonce.clone();
    write(&mut rt, "seguinte");
    key(&mut rt, Key::Enter, false);
    finish(
        &mut rt,
        Err(NetError::Api {
            status: 400,
            code: "SLOWMODE_RATE_LIMITED".into(),
            retry_after: Some(std::time::Duration::from_secs(3)),
        }),
    );
    assert_eq!(compose(&rt).rejected_stickers[0].1, Refusal::Wait(3));
    assert_eq!(sent(&rt), ["seguinte"]);
    finish(&mut rt, Err(offline()));
    press(&mut rt, "retry-sticker");
    assert!(rt.find("sticker-refused").is_some());
    assert_eq!(sent(&rt), ["seguinte"]);
    press(&mut rt, "send-again");
    finish(&mut rt, Ok(()));
    press(&mut rt, "retry-sticker");
    assert_eq!(compose(&rt).queue[0].draft.nonce, nonce);
    assert_eq!(compose(&rt).first, Phase::Busy);
}

#[test]
fn an_answer_mentions_by_default_and_the_toggle_turns_it_off() {
    let mut rt = start_sized("chat", (1080., 720.));
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    assert_eq!(compose(&rt).answer.as_ref().unwrap().mention, Some(true));
    assert!(rt.find("answer-mention").is_some());
    press(&mut rt, "answer-mention");
    assert_eq!(compose(&rt).answer.as_ref().unwrap().mention, Some(false));
    rt.paste("Valeu");
    key(&mut rt, Key::Enter, false);
    assert!(!compose(&rt).queue[0].draft.reply_mention);
}

#[test]
fn the_answered_persons_preference_sets_the_default() {
    let mut rt = start_sized("chat", (1080., 720.));
    rt.update(|s, _| {
        let chat = s.chat.as_mut().unwrap();
        if let crate::chat::Loaded::Ready { page, .. } = &mut chat.page {
            page.messages
                .iter_mut()
                .find(|m| m.id == "3")
                .unwrap()
                .author
                .mention = 2;
        }
    });
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    assert_eq!(compose(&rt).answer.as_ref().unwrap().mention, Some(false));
    rt.paste("Valeu");
    key(&mut rt, Key::Enter, false);
    assert!(!compose(&rt).queue[0].draft.reply_mention);
}

#[test]
fn a_own_message_answer_has_no_mention_toggle() {
    let mut rt = start_sized("chat", (1080., 720.));
    rt.update(|s, _| {
        let chat = s.chat.as_mut().unwrap();
        if let crate::chat::Loaded::Ready { page, .. } = &mut chat.page {
            page.messages
                .iter_mut()
                .find(|m| m.id == "3")
                .unwrap()
                .author
                .id = "1".into();
        }
    });
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    assert_eq!(compose(&rt).answer.as_ref().unwrap().mention, None);
    assert!(rt.find("answer-mention").is_none());
}

#[test]
fn a_sticker_answer_mentions_only_with_the_toggle_on() {
    let mut rt = start_sized("chat", (1080., 720.));
    rt.update(|s, _| crate::compose::expressions::sample(s, true));
    settle(&mut rt);
    key(&mut rt, Key::Escape, false);
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    press(&mut rt, "insert-sticker");
    press(&mut rt, "sticker-1f525");
    let draft = &compose(&rt).queue[0].draft;
    assert_eq!(draft.reply.as_deref(), Some("3"));
    assert!(draft.reply_mention, "on by default");

    let mut rt = start_sized("chat", (1080., 720.));
    rt.update(|s, _| crate::compose::expressions::sample(s, true));
    settle(&mut rt);
    key(&mut rt, Key::Escape, false);
    press(&mut rt, "more-3");
    press(&mut rt, "answer");
    press(&mut rt, "answer-mention");
    press(&mut rt, "insert-sticker");
    press(&mut rt, "sticker-1f525");
    assert!(
        !compose(&rt).queue[0].draft.reply_mention,
        "off after the toggle"
    );
}
