//! Talks to a Fluxer instance over HTTP. Every call blocks, so call it off the UI thread.

mod account;
mod handoff;
mod http;
mod instance;
mod secret;

pub use account::User;
pub use handoff::{Handoff, HandoffStatus};
pub use http::NetError;
pub use instance::Instance;
pub use secret::Secret;
