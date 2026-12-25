mod app;
mod chat;
mod home;
mod login;
mod message;
mod service;
mod session;

use std::{sync::Arc, time::Duration};

use rune::credentials::Credentials;

use crate::{service::Service, session::Event};

const INSTANCE: &str = "https://fluxer.com";
/// How long a logout can hold the app after its windows close.
const QUIT_LIMIT: Duration = Duration::from_secs(5);

fn main() {
    rune::prewarm_gpu();
    let app = rune::App::new(app::spec());
    let handle = app.handle();
    // Headless runs skip `on_ready`, so they never reach the network or the keychain.
    app.on_ready(move |_| {
        let (answers, handle, app) = (handle.clone(), handle.clone(), handle.clone());
        app.update(move |s, tx| {
            let address = std::env::var("FLUXO_INSTANCE").unwrap_or_else(|_| INSTANCE.into());
            let report = Arc::new(move |attempt, answer| {
                answers.update(move |s: &mut app::State, tx| {
                    s.on(Event::Answer(attempt, answer), tx);
                });
            });
            let rooms = Arc::new(move |attempt, news| {
                handle.update(move |s: &mut app::State, tx| s.on_room(attempt, news, tx));
            });
            let service = Service::new(address, Credentials::system(), report, rooms);
            s.connect(service, tx);
        });
    })
    .on_quit_cleanup(QUIT_LIMIT, |s, cleanup, _| s.quit(cleanup))
    .run();
}
