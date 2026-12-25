use fluxo_mock::Mock;
use fluxo_net::{Attachment, Draft, Instance, NetError, Secret};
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
        files: vec![],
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

#[test]
fn a_file_is_sent_and_read_back_without_showing_the_token_to_its_server() {
    let (mock, instance, token) = open();
    let picture = include_bytes!("../../fluxo-mock/assets/tela.png");
    let file = |name: &str, bytes: &[u8]| Attachment {
        name: name.into(),
        bytes: bytes.into(),
    };
    let files = vec![file("foto \"1\".png", picture), file("nada.txt", b"")];
    let draft = Draft {
        files,
        ..draft("a", "", None)
    };
    let sent = read(&instance.send(&token, "103", &draft).unwrap());
    let got = &sent["d"]["attachments"];
    assert_eq!(got[0]["filename"], "foto \"1\".png");
    assert_eq!(
        (&got[0]["width"], &got[1]["size"]),
        (&json!(960), &json!(0))
    );

    // The mock refuses a file request that has the token.
    let url = got[0]["url"].as_str().unwrap();
    assert_eq!(instance.image(&token, url, 100).unwrap(), picture);
    // Files on the API itself need it.
    let id = got[0]["id"].as_str().unwrap();
    let own = format!(
        "{}/api/v1/channels/103/attachments/{id}/a.png",
        mock.address()
    );
    assert_eq!(instance.image(&token, &own, 100).unwrap(), picture);
    assert_eq!(
        instance.link(&token, &own).unwrap(),
        format!("{own}?mt=pass")
    );
    let plain = own.replace("/api/v1/", "/api/");
    assert_eq!(instance.image(&token, &plain, 100).unwrap(), picture);
    assert_eq!(
        instance.link(&token, &plain).unwrap(),
        format!("{plain}?mt=pass")
    );

    assert_eq!(instance.link(&token, url).unwrap(), url);
    let old = url.replace("ex=ffffffff", "ex=1");
    assert_eq!(instance.link(&token, &old).unwrap(), url);
    assert_eq!(instance.image(&token, &old, 100).unwrap(), picture);
    assert!(
        instance
            .image(&token, "http://a.example/a.png", 100)
            .is_err()
    );
}
