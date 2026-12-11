use super::*;

/// A listener as an app binds one: Rust's standard library sets `SO_REUSEADDR` on every listener it binds.
fn an_app_listening_at(address: std::net::SocketAddr) -> std::io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind(address)
}

#[test]
fn nothing_else_takes_a_control_planes_port_while_it_is_down() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build().unwrap();
    runtime.block_on(async {
        let listener = listener();
        let address = listener.local_addr().unwrap();
        let held = hold(address);
        drop(listener);
        assert!(
            an_app_listening_at(address).is_err(),
            "an app took {address} while the control plane was down"
        );
        assert!(tokio::net::TcpStream::connect(address).await.is_err(), "something answers at {address}");
        let back = held.listen(16).expect("the control plane listens on its port again");
        assert_eq!(back.local_addr().unwrap(), address);
    });
}
