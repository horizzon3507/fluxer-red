//! Reads one channel: pages from the API, and changes from the live connection.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    time::{Duration, Instant},
};

use fluxer_red_core::{CoreError, Page, Person, Room};

use crate::{Instance, NetError, Secret};

/// The API takes up to 100.
const PAGE: u64 = 50;
/// How many times to wait when the server says there were too many requests.
const PATIENCE: usize = 3;
/// For when it doesn't say how long.
const BREATHER: Duration = Duration::from_secs(2);

/// What to do with the open channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Get the messages from before the oldest one. Every `Older` gets one answer.
    Older,
    /// Get the newest messages again, after a failure or a gap in the live connection.
    Refresh,
    /// A frame of the live connection.
    Frame(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoomNews {
    /// The messages as they are now.
    Page(Page),
    /// The same, with the answer to an `Older` in them.
    Older(Page),
    /// Someone else is writing. The name can be empty.
    Typing(Person),
    /// The newest messages didn't come. What is on the screen can be old.
    Failed(NetError),
    /// The answer to an `Older` that didn't work.
    OlderFailed(NetError),
}

impl Instance {
    /// Keeps the messages of a channel, for the account with the ID `me`, and reports to `tell`, until the other end of `asks` is
    /// dropped. It blocks, so give it a thread. If the API moves, `moved` gets the server as found again.
    pub fn read_channel(
        &self,
        token: &Secret,
        me: &str,
        channel: &str,
        asks: &Receiver<Ask>,
        tell: &mut dyn FnMut(RoomNews),
        moved: &mut dyn FnMut(&Instance),
    ) -> Result<(), CoreError> {
        let mut reader = Reader {
            instance: self.clone(),
            token,
            channel,
            asks,
            moved,
            waiting: Vec::new(),
        };
        let mut room = Room::new(channel, me)?;
        let mut next = Some(Ask::Refresh);
        while let Some(ask) = next {
            match ask {
                Ask::Refresh => match reader.page(None) {
                    None => return Ok(()),
                    Some(Err(error)) => tell(RoomNews::Failed(error)),
                    Some(Ok(page)) => match room.put_newest(&page, PAGE) {
                        Ok(()) => tell(RoomNews::Page(room.read()?)),
                        Err(error) => tell(RoomNews::Failed(bad(error)?)),
                    },
                },
                Ask::Older => {
                    let page = room.read()?;
                    let first = page.messages.first().map(|m| m.id.clone());
                    if first.is_none() && !page.more {
                        tell(RoomNews::Older(page));
                        next = reader.next();
                        continue;
                    }
                    match reader.page(first.as_deref()) {
                        None => return Ok(()),
                        Some(Err(error)) => tell(RoomNews::OlderFailed(error)),
                        Some(Ok(page)) => {
                            // With every message deleted, the ones from before are now the newest.
                            let put = match first {
                                Some(_) => room.put_older(&page, PAGE),
                                None => room.put_newest(&page, PAGE),
                            };
                            match put {
                                Ok(()) => tell(RoomNews::Older(room.read()?)),
                                Err(error) => tell(RoomNews::OlderFailed(bad(error)?)),
                            }
                        }
                    }
                }
                Ask::Frame(frame) => match room.receive(&frame) {
                    Ok(true) => tell(RoomNews::Page(room.read()?)),
                    Ok(false) => {
                        if let Some(typist) = room.typist()? {
                            tell(RoomNews::Typing(typist));
                        }
                    }
                    Err(error) => eprintln!("fluxer-red: skipped a message event: {}", bad(error)?),
                },
            }
            next = reader.next();
        }
        Ok(())
    }
}

/// Only a bug in the core has to stop the reader.
fn bad(error: CoreError) -> Result<NetError, CoreError> {
    match error {
        trap @ CoreError::Trap { .. } => Err(trap),
        other => Ok(NetError::BadAnswer(other.to_string())),
    }
}

struct Reader<'a> {
    instance: Instance,
    token: &'a Secret,
    channel: &'a str,
    asks: &'a Receiver<Ask>,
    moved: &'a mut dyn FnMut(&Instance),
    /// What was asked during a wait, in order.
    waiting: Vec<Ask>,
}

impl Reader<'_> {
    /// Returns `None` when the channel closes.
    fn next(&mut self) -> Option<Ask> {
        if self.waiting.is_empty() {
            self.asks.recv().ok()
        } else {
            Some(self.waiting.remove(0))
        }
    }

    /// Returns `None` if the channel closed meanwhile.
    fn page(&mut self, before: Option<&str>) -> Option<Result<String, NetError>> {
        let mut tries = 0;
        let mut followed = false;
        loop {
            let answer = self
                .instance
                .messages(self.token, self.channel, PAGE, before);
            let mut wait = match &answer {
                Err(NetError::Api {
                    status: 429,
                    retry_after,
                    ..
                }) if tries < PATIENCE => retry_after.unwrap_or(BREATHER),
                _ => Duration::ZERO,
            };
            if wait.is_zero() {
                let closed = loop {
                    match self.asks.try_recv() {
                        Ok(ask) => self.waiting.push(ask),
                        Err(error) => break error == TryRecvError::Disconnected,
                    }
                };
                if closed {
                    return None;
                }
                // Once, so that addresses that keep changing don't keep it asking.
                if answer.is_err()
                    && !followed
                    && let Ok(now) = self.instance.rediscover()
                    && now.api != self.instance.api
                {
                    followed = true;
                    (self.moved)(&now);
                    self.instance = now;
                    continue;
                }
                return Some(answer);
            }
            tries += 1;
            let until = Instant::now() + wait;
            while !wait.is_zero() {
                match self.asks.recv_timeout(wait) {
                    Ok(ask) => self.waiting.push(ask),
                    Err(RecvTimeoutError::Disconnected) => return None,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                wait = until.saturating_duration_since(Instant::now());
            }
        }
    }
}
