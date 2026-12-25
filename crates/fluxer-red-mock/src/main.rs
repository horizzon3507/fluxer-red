//! Runs the local instance on a fixed port, to try the app without an account.

fn main() {
    let mock = fluxer_red_mock::Mock::on_port(4780);
    println!("FLUXER_RED_INSTANCE={}", mock.address());
    loop {
        std::thread::park();
    }
}
