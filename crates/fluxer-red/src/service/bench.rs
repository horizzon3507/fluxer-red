//! How long a launch takes on a network with latency. Run it with:
//! `cargo test --release -p fluxer-red benchmark -- --ignored --nocapture --test-threads=1`

use std::{
    io::{Read, Write as _},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use fluxer_red_net::{Asset, RoomNews};
use rune::machine::Attempt;

use super::{FileNews, tests::Bench};
use crate::session::Answer;

const RTT: Duration = Duration::from_millis(60);
const COMMUNITIES: usize = 90;
/// Requests for icons at the same time, as the app does.
const LINES: usize = 6;
const RUNS: usize = 5;

/// A TCP proxy that makes each way take half of `RTT`, and a new connection two more of them,
/// as TCP and TLS 1.3 handshakes do. Returns its port and how many connections it took.
fn proxy(target: &str) -> (u16, Arc<AtomicUsize>) {
    let target = target.split("://").nth(1).unwrap().to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(AtomicUsize::new(0));
    let taken = count.clone();
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            taken.fetch_add(1, Ordering::SeqCst);
            let target = target.clone();
            thread::spawn(move || {
                let server = TcpStream::connect(target).unwrap();
                let ready = Instant::now() + RTT * 2;
                pipe(
                    client.try_clone().unwrap(),
                    server.try_clone().unwrap(),
                    ready,
                );
                pipe(server, client, ready);
            });
        }
    });
    (port, count)
}

fn pipe(mut from: TcpStream, mut to: TcpStream, ready: Instant) {
    let (send, receive) = mpsc::channel::<(Instant, Vec<u8>)>();
    thread::spawn(move || {
        for (at, bytes) in receive {
            thread::sleep(at.saturating_duration_since(Instant::now()));
            if to.write_all(&bytes).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Write);
    });
    thread::spawn(move || {
        let mut buffer = [0; 16 * 1024];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            let at = Instant::now().max(ready) + RTT / 2;
            if send.send((at, buffer[..read].to_vec())).is_err() {
                break;
            }
        }
    });
}

struct Times {
    conversation: Duration,
    images: Duration,
    connections: usize,
}

/// The mock's HTTP server can leave a new connection waiting behind one that stays open, when
/// several arrive together. With idle threads already there, none does.
fn warm(mock: &str) {
    let target = mock.split("://").nth(1).unwrap();
    let held: Vec<_> = (0..64)
        .map(|_| TcpStream::connect(target).unwrap())
        .collect();
    thread::sleep(Duration::from_millis(100));
    drop(held);
    thread::sleep(Duration::from_millis(100));
}

/// From a saved login to the conversation on the screen, and then to every community icon.
fn launch(bench: &mut Bench, connections: &AtomicUsize) -> Times {
    warm(bench.mock.address());
    let before = connections.load(Ordering::SeqCst);
    let start = Instant::now();
    bench.service.restore(Attempt(2));
    let Answer::SignedIn(account) = bench.next() else {
        panic!("no saved login");
    };
    bench.service.follow(Attempt(2), account.token.clone());
    while !matches!(bench.next(), Answer::Live(_)) {}
    bench.service.open_room(
        Attempt(3),
        "102".into(),
        account.token.clone(),
        account.user.id.clone(),
    );
    while !matches!(bench.room().1, RoomNews::Page(_)) {}
    let conversation = start.elapsed();
    let mut wanted = (0..COMMUNITIES).map(|i| Asset::Icon {
        community: (5000 + i).to_string(),
        hash: "ico-bench".into(),
    });
    let mut busy = 0;
    for asset in wanted.by_ref().take(LINES) {
        bench.service.asset(asset);
        busy += 1;
    }
    while busy > 0 {
        if let FileNews::Asset { image, .. } = bench
            .files
            .recv_timeout(Duration::from_secs(30))
            .expect("an icon")
        {
            assert!(image.is_some());
            busy -= 1;
            if let Some(asset) = wanted.next() {
                bench.service.asset(asset);
                busy += 1;
            }
        }
    }
    Times {
        conversation,
        images: start.elapsed(),
        connections: connections.load(Ordering::SeqCst) - before,
    }
}

fn median(mut all: Vec<Duration>) -> u128 {
    all.sort();
    all[all.len() / 2].as_millis()
}

fn report(name: &str, runs: Vec<Times>) {
    let connections = runs.iter().map(|t| t.connections).max().unwrap_or(0);
    println!(
        "{name}: conversation {} ms, {COMMUNITIES} icons {} ms, {connections} connections (median of {})",
        median(runs.iter().map(|t| t.conversation).collect()),
        median(runs.iter().map(|t| t.images).collect()),
        runs.len(),
    );
}

fn signed_in() -> (Bench, Arc<AtomicUsize>, String) {
    let mut bench = Bench::new();
    bench.mock.populate(COMMUNITIES);
    let (http, connections) = proxy(bench.mock.address());
    let (gateway, _) = proxy(&bench.mock.gateway_address());
    let address = format!("http://127.0.0.1:{http}");
    bench
        .mock
        .announce(&address, &format!("ws://127.0.0.1:{gateway}"));
    bench.service.work.address = address.clone();
    bench.login_until_code();
    bench.mock.settle_login("completed");
    assert!(matches!(bench.next(), Answer::SignedIn(_)));
    (bench, connections, address)
}

/// The same saved login in a service that has nothing yet, as after opening the app.
fn reopened(bench: &mut Bench) {
    let address = bench.service.work.address.clone();
    let vault = bench.service.work.vault.clone();
    bench.restart(address, vault);
}

#[test]
#[ignore = "a benchmark"]
fn launch_benchmark() {
    let (mut bench, connections, _) = signed_in();
    let folder = std::env::temp_dir().join(format!("fluxer-red-bench-{}", std::process::id()));
    let mut launches = |name, keep: bool| {
        let runs = (0..RUNS)
            .map(|_| {
                reopened(&mut bench);
                if keep {
                    bench.service.keep_assets_in(folder.clone());
                }
                launch(&mut bench, &connections)
            })
            .collect();
        report(name, runs);
    };
    launches("launch, nothing on disk", false);
    // The first one fills the folder.
    launches("launch, assets on disk", true);
    let _ = std::fs::remove_dir_all(folder);
}
