use fluxo_mock::Mock;
use fluxo_net::{Draft, Instance, NetError, Secret};
use serde_json::{Value, json};

fn open() -> (Mock, Instance, Secret) {
    let mock = Mock::start();
    let token = Secret::new(mock.sign_in());
    let instance = Instance::discover(mock.address()).unwrap();
    (mock, instance, token)
}

fn draft(nonce: &str, text: &str, reply: Option<&str>) -> Draft {
    Draft {
        nonce: nonce.into(),
        text: text.into(),
        reply: reply.map(str::to_owned),
    }
}

fn read(frame: &str) -> Value {
    serde_json::from_str(frame).unwrap()
}

#[test]
fn a_retry_with_the_same_nonce_sends_one_message() {
    let (_mock, instance, token) = open();
    let first = instance.send(&token, "103", &draft("a", "Oi 🌱", None));
    let first = first.unwrap();
    assert_eq!(read(&first)["d"]["content"], "Oi 🌱");
    let again = instance.send(&token, "103", &draft("a", "Oi 🌱", None));
    assert_eq!(again.unwrap(), first);
    let other = instance.send(&token, "103", &draft("b", "Oi 🌱", None));
    assert_ne!(other.unwrap(), first);
}

#[test]
fn an_answer_an_edit_and_a_deletion_come_back_as_events() {
    let (mock, instance, token) = open();
    let id = mock.say("103", "Vem?");
    let answer = instance.send(&token, "103", &draft("a", "Vou", Some(&id)));
    let answer = read(&answer.unwrap());
    assert_eq!(answer["t"], "MESSAGE_CREATE");
    assert_eq!(answer["d"]["referenced_message"]["id"], id);
    let mine = answer["d"]["id"].as_str().unwrap();

    let edited = read(&instance.edit(&token, "103", mine, "Não vou").unwrap());
    assert_eq!(edited["t"], "MESSAGE_UPDATE");
    assert_eq!(edited["d"]["content"], "Não vou");

    let gone = instance.delete(&token, "103", mine).unwrap();
    assert_eq!(read(&gone)["t"], "MESSAGE_DELETE");
    // It is as gone as if this request had deleted it.
    assert_eq!(instance.delete(&token, "103", mine).unwrap(), gone);
}

#[test]
fn a_refusal_says_why_and_for_how_long() {
    let (mock, instance, token) = open();
    mock.refuse(Some((
        400,
        json!({ "code": "SLOWMODE_RATE_LIMITED", "retry_after": 3 }),
    )));
    let error = instance.send(&token, "103", &draft("a", "Oi", None));
    assert!(matches!(
        error.unwrap_err(),
        NetError::Api { status: 400, code, retry_after: Some(wait) }
            if code == "SLOWMODE_RATE_LIMITED" && wait.as_secs() == 3
    ));
}
