//! Parcels over a real socket: text that grows past a request line when it is escaped arrives whole, and a client that
//! is not the owner gets nothing.
use super::*;

/// The test server's process and its folder, both gone at the end of the test.
struct Server {
    child: std::process::Child,
    directory: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn a_parcel_arrives_whole_and_only_the_owner_reads_it() {
    const CHILD_SOCKET: &str = "BOLTTY_PARCEL_TEST_SOCKET";
    const TEST_TOKEN: &str = "parcel-test-owner-capability";
    if let Some(socket) = std::env::var_os(CHILD_SOCKET) {
        // A separate server process, so this test's clients are owner-eligible.
        serve_owned(Engine::new(), Path::new(&socket), Arc::new(AtomicBool::new(false)), TEST_TOKEN.into()).unwrap();
        return;
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let directory = std::env::temp_dir().join(format!("boltty-parcel-{}-{nonce}", std::process::id()));
    let socket = directory.join("api.sock");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "parcel_tests::a_parcel_arrives_whole_and_only_the_owner_reads_it"])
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
    owner.exchange(3, "auth", &json!({"token": TEST_TOKEN})).unwrap();
    let hello = owner.exchange(3, "hello", &json!({})).unwrap();
    assert_eq!(hello["capabilities"], json!(["sessions", "owner", "handover", "tabs_move", "tab_place"]));

    // 512 KiB of a character that JSON writes with six bytes, then quotes and three-byte characters.
    let text = format!("{}{}", "\u{1}".repeat(512 * 1024), "\"\u{20ac}\n".repeat(200_000));
    let parcel = owner.parcel_put(&text).unwrap();
    let (id, back) = owner.parcel_get("parcel", &parcel).unwrap();
    assert_eq!(id, parcel);
    assert!(back == text, "the parcel changed on its way: {} bytes of {}", back.len(), text.len());
    // Every answer line stays under 1 MiB too.
    let first = owner.exchange(3, "parcel_get", &json!({"parcel": parcel, "at": 0})).unwrap();
    assert!(serde_json::to_vec(&first).unwrap().len() < MAX_LINE - 512);
    let empty = owner.parcel_put("").unwrap();
    assert_eq!(owner.parcel_get("parcel", &empty).unwrap().1, "");

    let other = Client::connect_agent(&socket).unwrap();
    for (op, args) in [
        ("tabs_move", json!({"tabs": ["t0"], "window": "new"})),
        ("tabs_drag_token", json!({"tabs": ["t0"]})),
        ("parcel_put", json!({"data": "x", "last": true})),
        ("parcel_get", json!({"parcel": parcel, "at": 0})),
        ("parcel_state", json!({"parcel": parcel})),
        ("parcel_done", json!({"parcel": parcel})),
    ] {
        assert_eq!(other.exchange(3, op, &args).unwrap_err().code, "permission_denied", "{op}");
    }
    assert_eq!(owner.exchange(3, "parcel_state", &json!({"parcel": parcel})).unwrap()["state"], "ready");
    owner.exchange(3, "parcel_done", &json!({"parcel": parcel})).unwrap();
    assert_eq!(owner.parcel_get("parcel", &parcel).unwrap_err().code, "not_found");
}
