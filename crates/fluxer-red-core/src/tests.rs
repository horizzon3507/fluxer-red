use super::*;

fn dispatch(event: &str) -> String {
    format!(r#"{{"op":0,"s":7,"t":"{event}","d":{{"content":"olá 👋"}}}}"#)
}

#[test]
fn reads_a_dispatch() {
    let envelope = read_envelope(dispatch("MESSAGE_CREATE").as_bytes()).unwrap();
    assert_eq!(
        envelope,
        Envelope {
            op: 0,
            seq: Some(7),
            event: Some("MESSAGE_CREATE".into())
        }
    );
}

#[test]
fn reads_a_frame_without_sequence_or_event() {
    let envelope = read_envelope(br#"{"op":11}"#).unwrap();
    assert_eq!(
        envelope,
        Envelope {
            op: 11,
            seq: None,
            event: None
        }
    );
}

#[test]
fn keeps_an_event_name_longer_than_the_first_buffer() {
    let event = "LONG_".repeat(100);
    assert_eq!(
        read_envelope(dispatch(&event).as_bytes()).unwrap().event,
        Some(event)
    );
}

#[test]
fn refuses_bad_frames() {
    for frame in [
        "",
        "{",
        "[]",
        "null",
        r#"{"s":1}"#,
        r#"{"op":-1}"#,
        r#"{"op":"0"}"#,
    ] {
        assert_eq!(
            read_envelope(frame.as_bytes()),
            Err(CoreError::BadEnvelope),
            "{frame:?}"
        );
    }
    assert_eq!(
        read_envelope(b"{\"op\":0,\"t\":\"\xff\"}"),
        Err(CoreError::NotUtf8)
    );
}

#[test]
fn a_trap_is_an_error_and_the_next_call_works() {
    let trap = ffi::read_envelope(br#"{"op":1}"#, &mut [], &mut []);
    assert!(
        matches!(trap, Err(CoreError::Trap { code: 1.., .. })),
        "{trap:?}"
    );
    assert_eq!(read_envelope(br#"{"op":1}"#).unwrap().op, 1);
}

#[test]
fn threads_can_read_frames_at_once() {
    std::thread::scope(|scope| {
        for thread in 0..8 {
            scope.spawn(move || {
                let event = format!("EVENT_{thread}");
                let frame = dispatch(&event);
                for _ in 0..500 {
                    assert_eq!(
                        read_envelope(frame.as_bytes()).unwrap().event.as_deref(),
                        Some(&*event)
                    );
                }
            });
        }
    });
}
