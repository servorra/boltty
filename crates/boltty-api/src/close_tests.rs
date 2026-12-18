//! The client's close watch on a real socket: a hangup closes the client at once, without a request, and a closed
//! client fails every send at once.
use super::*;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixListener;
use std::time::{Duration, Instant};

/// A private folder with a listening socket in it, removed at the end.
struct Listener {
    directory: std::path::PathBuf,
    socket: std::path::PathBuf,
    listener: UnixListener,
}

impl Listener {
    fn new(name: &str) -> Self {
        let directory = std::env::temp_dir().join(format!("boltty-close-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
        let socket = directory.join("s.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        Self { directory, socket, listener }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn a_hangup_closes_the_client_without_a_request() {
    let listener = Listener::new("hangup");
    let client = Client::connect_agent(&listener.socket).unwrap();
    let (server_side, _) = listener.listener.accept().unwrap();
    // While the far end is there, the client stays open.
    assert!(!client.wait_closed(Duration::from_millis(50)));
    assert!(!client.is_closed());
    let hung_up = Instant::now();
    drop(server_side);
    assert!(client.wait_closed(Duration::from_secs(2)));
    assert!(hung_up.elapsed() < Duration::from_millis(500), "closed after {:?}", hung_up.elapsed());
    assert!(client.is_closed());
    let error = client.exchange(3, "hello", &json!({})).unwrap_err();
    assert_eq!((error.code.as_str(), error.message.as_str()), ("transport_error", "Connection closed"));
    assert!(client.is_closed());
}

#[test]
fn disconnect_wakes_a_waiter_and_a_dropped_client_ends_its_watch() {
    let listener = Listener::new("disconnect");
    let client = Client::connect_agent(&listener.socket).unwrap();
    let (_server_side, _) = listener.listener.accept().unwrap();
    let waiter = {
        let client = client.clone();
        thread::spawn(move || client.wait_closed(Duration::from_secs(5)))
    };
    thread::sleep(Duration::from_millis(50));
    client.disconnect();
    assert!(waiter.join().unwrap());
    assert!(client.is_closed());
    // Dropping the last handle joins the watch: this returns only because the watch ended.
    let second = Client::connect_agent(&listener.socket).unwrap();
    let (_other_side, _) = listener.listener.accept().unwrap();
    let dropped = Instant::now();
    drop(second);
    assert!(dropped.elapsed() < Duration::from_millis(500), "drop took {:?}", dropped.elapsed());
}
