//! Talks to a Fluxer instance over HTTP and its gateway. Every call blocks, so call it off the UI thread.

mod account;
mod gateway;
mod handoff;
mod http;
mod instance;
mod secret;

pub use account::User;
pub use fluxo_core::{Channel, Community, CoreError, Directory, Person};
pub use gateway::{End, News, Pace};
pub use handoff::{Handoff, HandoffStatus};
pub use http::NetError;
pub use instance::Instance;
pub use secret::Secret;
