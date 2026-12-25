use std::time::Duration;

use fluxer_red_mock::Mock;
use fluxer_red_net::{Handoff, HandoffStatus, Instance, NetError, Secret};
use serde_json::json;

fn start() -> (Mock, Instance, Handoff) {
    let mock = Mock::start();
    let instance = Instance::discover(mock.address()).unwrap();
    let handoff = Handoff::start(&instance).unwrap();
    (mock, instance, handoff)
}

#[test]
fn an_approved_login_gives_a_working_token_once() {
    let (mock, instance, handoff) = start();
    assert_eq!(handoff.code(), "MOCKAB-000001");
    assert_eq!(
        handoff.approval_page(),
        format!(
            "{}/login?desktop_handoff=1&code=MOCKAB-000001",
            mock.address()
        )
    );
    assert_eq!(handoff.status(), Ok(HandoffStatus::Pending));

    mock.settle_login("completed");
    let Ok(HandoffStatus::Completed { token, user }) = handoff.status() else {
        panic!("the login should be complete");
    };
    assert_eq!(instance.me(&token).unwrap(), user.unwrap());
    assert_eq!(handoff.status(), Ok(HandoffStatus::Expired));

    instance.sign_out(&token).unwrap();
    assert!(instance.me(&token).unwrap_err().is_signed_out());
}

#[test]
fn a_denied_login_ends() {
    let (mock, _, handoff) = start();
    mock.settle_login("denied");
    assert_eq!(handoff.status(), Ok(HandoffStatus::Denied));
}

#[test]
fn cancelling_withdraws_the_code() {
    let (mock, _, handoff) = start();
    handoff.cancel().unwrap();
    assert_eq!(mock.open_logins(), 0);
}

#[test]
fn cancelling_just_after_the_approval_leaves_no_session_behind() {
    let (mock, _, handoff) = start();
    mock.settle_login("completed");
    handoff.cancel().unwrap();
    assert_eq!(mock.sessions(), 0);
}

#[test]
fn cancelling_an_approved_login_waits_out_a_rate_limit() {
    let (mock, _, handoff) = start();
    mock.settle_login("completed");
    mock.refuse(Some((
        429,
        json!({ "code": "RATE_LIMITED", "retry_after": 0.3 }),
    )));
    std::thread::scope(|scope| {
        let cancel = scope.spawn(|| handoff.cancel());
        std::thread::sleep(Duration::from_millis(100));
        mock.refuse(None);
        cancel.join().unwrap().unwrap();
    });
    // The token was handed over, and its session ended.
    assert_eq!(mock.sessions_made(), 1);
    assert_eq!(mock.sessions(), 0);
}

#[test]
fn a_refusal_keeps_its_code_and_wait() {
    let (mock, _, handoff) = start();
    mock.refuse(Some((
        429,
        json!({ "code": "RATE_LIMITED", "retry_after": 1.5 }),
    )));
    assert_eq!(
        handoff.status(),
        Err(NetError::Api {
            status: 429,
            code: "RATE_LIMITED".into(),
            retry_after: Some(Duration::from_millis(1500)),
        })
    );
}

#[test]
fn an_unexpected_answer_is_an_error_that_quotes_nothing() {
    let (mock, instance, _) = start();
    mock.refuse(Some((200, json!({ "token": "do-not-log" }))));
    let error = instance.me(&Secret::new("a-token")).unwrap_err();
    assert!(matches!(error, NetError::BadAnswer(_)));
    assert!(!format!("{error:?} {error}").contains("do-not-log"));
}

#[test]
fn a_secret_stays_out_of_logs() {
    let (_mock, _, handoff) = start();
    assert!(!format!("{handoff:?}").contains("mock-poll-secret"));
}

#[test]
fn nobody_answering_is_unreachable() {
    let address = Mock::start().address().to_owned();
    assert!(matches!(
        Instance::discover(&address),
        Err(NetError::Unreachable(_))
    ));
}
