//! A window that ends during a long wait leaves the server at once, so its window group's grace starts then: the
//! group is closed within the grace (10 s), not only after the wait (up to 30 s) has run out as well.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

/// Sends one request line and reads its answer's `result`.
fn ask(stream: &mut UnixStream, reader: &mut BufReader<UnixStream>, request: &Value) -> Value {
    let mut line = serde_json::to_vec(request).unwrap();
    line.push(b'\n');
    stream.write_all(&line).unwrap();
    let mut answer = String::new();
    reader.read_line(&mut answer).unwrap();
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["ok"], true, "{request} was answered {answer}");
    answer["result"].clone()
}

#[test]
fn window_gone_during_a_wait_closes_its_group_within_the_grace() {
    const CHILD_SOCKET: &str = "BOLTTY_GRACE_TEST_SOCKET";
    const TEST_TOKEN: &str = "grace-test-owner-capability";
    if let Some(socket) = std::env::var_os(CHILD_SOCKET) {
        // A separate server process, so this test's clients are owner-eligible.
        serve_owned(Engine::new(), Path::new(&socket), Arc::new(AtomicBool::new(false)), TEST_TOKEN.into()).unwrap();
        return;
    }
    struct Server {
        child: std::process::Child,
        directory: std::path::PathBuf,
    }
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let directory = std::env::temp_dir().join(format!("boltty-grace-{}-{nonce}", std::process::id()));
    let socket = directory.join("api.sock");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "grace_tests::window_gone_during_a_wait_closes_its_group_within_the_grace"])
        .env(CHILD_SOCKET, &socket)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut server = Server { child, directory };
    let deadline = Instant::now() + Duration::from_secs(10);
    let owner = loop {
        if let Ok(client) = Client::connect_agent(&socket) {
            break client;
        }
        assert!(server.child.try_wait().unwrap().is_none(), "test server exited");
        assert!(Instant::now() < deadline, "test server did not accept connections");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(owner.exchange(3, "auth", &json!({"token": TEST_TOKEN})).unwrap()["authenticated"], true);
    // A terminal keeps the owned server running.
    owner.exchange(1, "open_tab", &json!({})).unwrap();

    // The window: a named client that claims a new group and then waits for a workspace change, as a window does.
    let mut window = UnixStream::connect(&socket).unwrap();
    let mut reader = BufReader::new(window.try_clone().unwrap());
    ask(&mut window, &mut reader, &json!({"v": 3, "op": "auth", "id": "1", "token": TEST_TOKEN}));
    let hello = ask(&mut window, &mut reader, &json!({"v": 3, "op": "hello", "id": "2", "client": "window-grace-test", "window": "new"}));
    let group = hello["window"].as_str().unwrap().to_owned();
    let revision = ask(&mut window, &mut reader, &json!({"v": 3, "op": "workspace_get", "id": "3"}))["revision"].clone();
    let mut line = serde_json::to_vec(&json!({"v": 3, "op": "workspace_wait", "id": "4", "after": revision, "timeout_ms": 30000})).unwrap();
    line.push(b'\n');
    window.write_all(&line).unwrap();
    thread::sleep(Duration::from_millis(300));
    let state = |owner: &Client| {
        let list = owner.exchange(3, "windows_list", &json!({})).unwrap();
        list["windows"].as_array().unwrap().iter().find(|w| w["id"] == group.as_str()).map(|w| w["state"].clone())
    };
    assert_eq!(state(&owner), Some(json!("open")));

    // The window ends in the middle of its wait.
    let gone = Instant::now();
    drop(reader);
    drop(window);
    let deadline = gone + Duration::from_secs(13);
    loop {
        if state(&owner) == Some(json!("closed")) {
            break;
        }
        assert!(Instant::now() < deadline, "the group of a window gone during a wait was still open after 13 s");
        thread::sleep(Duration::from_millis(100));
    }
    let closed = gone.elapsed();
    assert!(closed >= Duration::from_secs(9), "the group closed before its grace: {closed:?}");
}
