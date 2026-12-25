//! Runs the local instance on a fixed port, to try the app without an account.

fn main() {
    let mock = fluxo_mock::Mock::on_port(4780);
    println!("FLUXO_INSTANCE={}", mock.address());
    loop {
        std::thread::park();
    }
}
