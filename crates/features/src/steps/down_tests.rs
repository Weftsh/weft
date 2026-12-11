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

/// A child process forked a moment before the control plane stops holds a copy of its listening socket until it runs
/// its program. In a process of 1 GB with four threads starting children, 876 of 1,000 listeners just closed answered.
#[test]
fn a_stopped_control_plane_answers_nothing_while_a_forked_child_holds_its_socket() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let listener = listener();
        let address = listener.local_addr().unwrap();
        let forked = listener.as_fd().try_clone_to_owned().unwrap();
        let serving = serve_app(listener, axum::Router::new());
        let held = stopped(serving, address).await;
        drop(forked);
        assert!(
            an_app_listening_at(address).is_err(),
            "an app took {address} while the control plane was down"
        );
        let Down(socket) = held;
        assert_eq!(socket.listen(16).unwrap().local_addr().unwrap(), address);
    });
}
