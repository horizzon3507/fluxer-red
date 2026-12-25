//! The gateway protocol. `blood/core/gateway.blood` has the rules; this owns its handle.

use std::time::Duration;

use serde::Deserialize;

use crate::{CoreError, ffi, whole};

/// Follows one session across connections. It does no I/O.
#[derive(Debug)]
pub struct Gateway(ffi::Handle);

/// What a frame asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Idle,
    /// Start heartbeats this far apart and send the hail.
    Hello(Duration),
    /// Send a heartbeat now.
    Beat,
    /// Open a new connection.
    Reconnect,
    /// The session is gone. Send the hail again on this connection.
    Lost,
    /// A new session started, with this frame as its state.
    Ready,
    /// The old session goes on, with nothing missed.
    Resumed,
    Event,
    /// A community, a channel or a direct message changed.
    Directory,
    /// A community came whole again. Its messages may have been missed until now.
    Synced,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Community {
    pub id: String,
    /// Empty when the server never said it, as for one that is down since the start.
    pub name: String,
    /// False while the server can't reach it.
    pub available: bool,
    /// Categories come right before their channels.
    pub channels: Vec<Channel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Channel {
    pub id: String,
    pub kind: u64,
    /// Empty when the server never named it. A direct message is named by its people.
    pub name: String,
    /// The category it is in, or empty.
    pub parent: String,
    /// Where a link channel goes, or empty.
    pub url: String,
    /// The other people in a direct message.
    pub people: Vec<Person>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Every place the account can open, in the order to show it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Directory {
    pub communities: Vec<Community>,
    pub direct: Vec<Channel>,
}

/// What to do after a connection closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    Retry,
    /// The token is no good.
    SignedOut,
    /// This version of the app can't talk to the server.
    Outdated,
}

impl Gateway {
    pub fn new() -> Result<Self, CoreError> {
        ffi::Handle::new().map(Self)
    }

    pub fn receive(&mut self, frame: &[u8]) -> Result<Step, CoreError> {
        let mut interval = [0];
        Ok(match self.0.receive(frame, &mut interval)? {
            0 => Step::Idle,
            1 => Step::Hello(Duration::from_millis(interval[0])),
            2 => Step::Beat,
            3 => Step::Reconnect,
            4 => Step::Lost,
            5 => Step::Ready,
            6 => Step::Resumed,
            7 => Step::Event,
            8 => Step::Directory,
            9 => Step::Synced,
            -1 => return Err(CoreError::NotUtf8),
            _ => return Err(CoreError::BadEnvelope),
        })
    }

    /// The first message on a connection: Resume if there is a session, or Identify.
    /// It has the token, so it must never reach a log.
    pub fn hail(&mut self, token: &str, os: &str) -> Result<String, CoreError> {
        whole(512, |out| self.0.hail(token, os, out))
    }

    /// The message for when the open community goes from `last` to `open`, if there is one to send.
    pub fn subscribe(last: Option<&str>, open: Option<&str>) -> Result<Option<String>, CoreError> {
        let (last, open) = (last.unwrap_or_default(), open.unwrap_or_default());
        let message = whole(256, |out| ffi::subscribe(last, open, out))?;
        Ok((!message.is_empty()).then_some(message))
    }

    pub fn directory(&mut self) -> Result<Directory, CoreError> {
        let directory = whole(4096, |out| self.0.directory(out))?;
        serde_json::from_str(&directory).map_err(|_| CoreError::BadEnvelope)
    }

    /// A heartbeat, or `None` if the last one was never answered and the connection is dead.
    /// `asked` is for a heartbeat the server asked for, which doesn't wait for that answer.
    pub fn beat(&mut self, asked: bool) -> Result<Option<String>, CoreError> {
        let mut out = [0; 64];
        let len = usize::try_from(self.0.beat(asked, &mut out)?).unwrap_or(0);
        let text = out.get(..len).ok_or(CoreError::BadEnvelope)?;
        let text = std::str::from_utf8(text).map_err(|_| CoreError::NotUtf8)?;
        Ok((!text.is_empty()).then(|| text.to_owned()))
    }

    /// Call it when a connection closes. `None` is a drop without a close code.
    pub fn close(&mut self, code: Option<u16>) -> Result<Close, CoreError> {
        Ok(match self.0.close(code.unwrap_or(1006).into())? {
            0 => Close::Retry,
            1 => Close::SignedOut,
            _ => Close::Outdated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &[u8] = br#"{"op":10,"d":{"heartbeat_interval":41250}}"#;
    const READY: &[u8] = br#"{"op":0,"s":1,"t":"READY","d":{"session_id":"abc","guilds":[]}}"#;

    #[test]
    fn a_session_survives_a_drop_and_moves_between_threads() {
        let mut gateway = Gateway::new().unwrap();
        let hello = Step::Hello(Duration::from_millis(41250));
        assert_eq!(gateway.receive(HELLO), Ok(hello));
        assert!(gateway.hail("t", "Linux").unwrap().contains(r#""op":2"#));
        assert_eq!(gateway.receive(READY), Ok(Step::Ready));
        assert_eq!(gateway.close(None), Ok(Close::Retry));
        std::thread::spawn(move || {
            assert_eq!(
                gateway.hail("t", "Linux").unwrap(),
                r#"{"op":6,"d":{"token":"t","session_id":"abc","seq":1}}"#
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_heartbeat_without_an_answer_means_a_dead_connection() {
        let mut gateway = Gateway::new().unwrap();
        assert_eq!(
            gateway.beat(false).unwrap().unwrap(),
            r#"{"op":1,"d":null}"#
        );
        assert_eq!(gateway.beat(false), Ok(None));
        assert!(gateway.beat(true).unwrap().is_some());
        gateway.receive(br#"{"op":11}"#).unwrap();
        assert!(gateway.beat(false).unwrap().is_some());
    }

    #[test]
    fn a_long_token_and_bad_frames_are_handled() {
        let mut gateway = Gateway::new().unwrap();
        let token = "x".repeat(2000);
        assert!(gateway.hail(&token, "Linux").unwrap().contains(&token));
        assert_eq!(gateway.receive(b"\xff"), Err(CoreError::NotUtf8));
        assert_eq!(gateway.receive(b""), Err(CoreError::BadEnvelope));
        assert_eq!(gateway.receive(b"[]"), Err(CoreError::BadEnvelope));
        assert!(gateway.receive(HELLO).is_ok());
    }

    #[test]
    fn a_change_of_community_is_told_once() {
        assert_eq!(Gateway::subscribe(None, None), Ok(None));
        let first = Gateway::subscribe(None, Some("1")).unwrap().unwrap();
        assert!(first.contains(r#""1":{"active":true"#));
        let long = "9".repeat(300);
        let moved = Gateway::subscribe(Some("1"), Some(&long)).unwrap().unwrap();
        assert!(moved.contains(&long) && moved.contains(r#""1":{"active":false"#));
    }

    #[test]
    fn a_long_list_of_communities_comes_whole() {
        let mut gateway = Gateway::new().unwrap();
        assert_eq!(gateway.directory(), Ok(Directory::default()));
        let guilds: Vec<String> = (0..500)
            .map(|i| format!(r#"{{"id":"{i}","properties":{{"name":"Olá \"{i}\" 🌱"}}}}"#))
            .collect();
        let ready = format!(
            r#"{{"op":0,"s":1,"t":"READY","d":{{"session_id":"abc","guilds":[{}]}}}}"#,
            guilds.join(",")
        );
        assert_eq!(gateway.receive(ready.as_bytes()), Ok(Step::Ready));
        let communities = gateway.directory().unwrap().communities;
        assert_eq!(communities.len(), 500);
        assert_eq!(communities[499].name, "Olá \"499\" 🌱");
    }

    #[test]
    fn many_gateways_come_and_go() {
        for _ in 0..10_000 {
            Gateway::new().unwrap().receive(READY).unwrap();
        }
    }
}
