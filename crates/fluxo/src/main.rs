mod app;
mod login;
mod service;
mod session;

use std::sync::Arc;

use rune::credentials::Credentials;

use crate::{service::Service, session::Event};

const INSTANCE: &str = "https://fluxer.com";

fn main() {
    rune::prewarm_gpu();
    let app = rune::App::new(app::spec());
    let handle = app.handle();
    // Headless runs skip `on_ready`, so they never reach the network or the keychain.
    app.on_ready(move |_| {
        let answers = handle.clone();
        handle.update(move |s, tx| {
            let address = std::env::var("FLUXO_INSTANCE").unwrap_or_else(|_| INSTANCE.into());
            let report = Arc::new(move |attempt, answer| {
                answers.update(move |s: &mut app::State, tx| {
                    s.on(Event::Answer(attempt, answer), tx);
                });
            });
            s.connect(Service::new(address, Credentials::system(), report), tx);
        });
    })
    .run();
}
