//! Connecting to the session server, starting one when none runs, and the stdio bridge.
use boltty_api::Client;
use boltty_core::platform;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn connect_start_with(socket: &Path, owner: bool) -> io::Result<(Client, bool)> {
    connect_start_configured(socket, owner, None, false)
}
pub fn connect_start_configured(socket: &Path, owner: bool, config: Option<&Path>, post_ai: bool) -> io::Result<(Client, bool)> {
    let connect: fn(&Path) -> io::Result<Client> = if owner {
        Client::connect_owner
    } else {
        Client::connect_agent
    };
    match connect(socket) {
        Ok(client) => return Ok((client, false)),
        Err(error) => {
            // NotFound may mean a missing credential, not a missing socket. A server is started only when nothing
            // is at the path, or a stale socket is (one of ours that refuses connections, in a private folder of
            // ours), which the new server replaces under its instance lock. Anything else is refused as it is.
            let absent = error.kind() == io::ErrorKind::NotFound
                && matches!(std::fs::symlink_metadata(socket), Err(e) if e.kind() == io::ErrorKind::NotFound);
            let stale = !boltty_core::faults::stale_socket_refused() && platform::socket_is_stale(socket);
            if !absent && !stale {
                return Err(error);
            }
        }
    }
    // An enabled user unit starts the server, unless the caller asks for settings only a server of its own takes.
    if config.is_none() && !post_ai
        && let Some(started) = crate::lifecycle::start_unit(socket)
    {
        started.map_err(io::Error::other)?;
        return wait_for_unit_server(socket, owner);
    }
    let exe = crate::programs::server()?;
    // The server's stderr goes to a file only this launcher can read (unlinked as soon as the server has it), so a
    // server that fails before its socket appears can say why instead of the launcher reporting a timeout.
    let (mut reasons, stderr) = platform::startup_reasons()?;
    let mut child = platform::spawn_server_configured(&exe, socket, config, post_ai, stderr)?;
    let spawned_pid = child.id();
    // A competing launcher may lose the instance flock and exit. Both
    // launchers connect to the winner, and every launcher child is reaped.
    let (exited, exit) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = exited.send(child.wait());
    });
    let mut deadline = Instant::now() + Duration::from_secs(10);
    let mut failure: Option<String> = None;
    loop {
        if failure.is_none()
            && let Ok(Ok(status)) = exit.try_recv()
                && !status.success() {
                    // A server that lost the instance lock to another launcher exits too, and the winner's socket
                    // appears soon after: wait a little longer for it before giving this server's reason.
                    failure = Some(startup_failure(&mut reasons, status));
                    deadline = deadline.min(Instant::now() + Duration::from_secs(2));
                }
        match connect(socket) {
            Ok(client) => {
                if !owner {
                    return Ok((client, false));
                }
                let hello = client.exchange(3, "hello", &json!({}))
                    .map_err(|e| io::Error::other(e.message))?;
                // The spawned process is the server, or the reaper a server without a unit of its own starts above
                // itself (platform::start_reaper).
                let server = hello["server_pid"].as_u64().and_then(|pid| u32::try_from(pid).ok());
                let ours = server.is_some_and(|pid| {
                    pid == spawned_pid || platform::parent_of(pid) == Some(spawned_pid)
                });
                return Ok((client, ours));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(match failure {
                        Some(reason) => io::Error::other(reason),
                        None => io::Error::new(io::ErrorKind::TimedOut, "server startup timed out"),
                    });
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Waits for the socket of the server `systemctl start` brought up. It is a new server for this caller (restore the
/// layout), whoever asked systemd for it.
fn wait_for_unit_server(socket: &Path, owner: bool) -> io::Result<(Client, bool)> {
    let connect: fn(&Path) -> io::Result<Client> = if owner { Client::connect_owner } else { Client::connect_agent };
    let deadline = Instant::now() + crate::lifecycle::UNIT_WAIT;
    loop {
        match connect(socket) {
            Ok(client) => return Ok((client, true)),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!(
                            "{} did not open the session socket",
                            crate::lifecycle::unit_for(socket).unwrap_or_else(crate::lifecycle::configured_unit)
                        ),
                    ));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    }
}

/// What a server that exited before its socket appeared said, at most its last 2 KiB, with its exit status. The
/// server has exited, so moving the file's shared offset to read it disturbs nothing.
fn startup_failure(reasons: &mut std::fs::File, status: std::process::ExitStatus) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let length = reasons.metadata().map_or(0, |m| m.len());
    let mut said = Vec::new();
    if reasons.seek(SeekFrom::Start(length.saturating_sub(2048))).is_ok() {
        let _ = reasons.take(2048).read_to_end(&mut said);
    }
    let text = String::from_utf8_lossy(&said);
    let text = text.trim();
    if text.is_empty() {
        format!("the session server stopped before it was ready ({status})")
    } else {
        format!("the session server stopped before it was ready: {text}")
    }
}

fn connect_start(socket: &Path) -> io::Result<(Client, bool)> {
    connect_start_with(socket, true)
}

/// Agent-only startup: no owner token is read or authentication attempted.
pub fn connect_agent_or_start(socket: &Path) -> Result<Client, String> {
    let (client, _) = connect_start_with(socket, false)
        .map_err(|_| "cannot connect agent session".to_string())?;
    let hello = client.exchange(4, "hello", &json!({})).map_err(|error| {
        if error.message == boltty_core::POST_AI_REASON { error.message }
        else { "cannot connect agent session".to_owned() }
    })?;
    // A Light server offers agents nothing: its refusal of an agent request says why (the planted fault
    // `light-mcp-allowed` goes on as if it were Full).
    if hello["profile"] == "light" && !crate::faults::Faults::from_environment().is("light-mcp-allowed") {
        let refusal = client.exchange(1, "list_tabs", &json!({})).err().map(|error| error.message);
        return Err(refusal.unwrap_or_else(|| "this session server offers agents nothing".to_owned()));
    }
    Ok(client)
}

pub fn connect_or_start(socket: &Path) -> Result<Client, String> {
    connect_or_start_with_status(socket).map(|(client, _)| client)
}

pub fn connect_or_start_with_status(socket: &Path) -> Result<(Client, bool), String> {
    connect_start(socket).map_err(|error| format!("cannot connect to session server {}: {error}", socket.display()))
}

/// Shared startup path for graphical and offscreen windows.
pub fn prepare_window(socket: &Path, layout: Option<&Path>) -> Result<Client, String> {
    prepare_window_configured(socket, layout, None, crate::config::StartupOverrides::default())
}
pub fn prepare_window_configured(socket: &Path, layout: Option<&Path>, config: Option<&Path>, flags: crate::config::StartupOverrides) -> Result<Client, String> {
    let guard = platform::StartupLock::acquire(socket).map_err(|e| format!("cannot lock window startup: {e}"))?;
    let (client, fresh) = connect_start_configured(socket, true, config, flags.post_ai)
        .map_err(|e| format!("cannot connect to session server {}: {e}", socket.display()))?;
    let mut policy = crate::config::Config::load(config)?;
    flags.apply(&mut policy);
    // Enforce before restoring any shells, not only once the window is ready.
    client.exchange(4, "post_ai", &json!({"enabled":policy.post_ai,"force":flags.post_ai})).map_err(|e| e.message)?;
    if let Some(path) = layout { crate::layout_store::restore(&client, path, fresh)?; }
    drop(guard);
    Ok(client)
}

/// A window attached to a session server that runs another file than the installed `boltty-server` (an older
/// build kept alive by its shells) gets that server's fixes and bugs, not the installed ones.
/// Returns a status line for the window, or None when the server runs the installed file.
pub fn server_build_notice(client: &Client) -> Option<String> {
    server_build(client).flatten()
}

/// As [`server_build_notice`], with None when the two files could not be compared, for a window that already shows the
/// line and takes it back only when the server is known to run the installed file.
pub fn server_build(client: &Client) -> Option<Option<String>> {
    let hello = client.exchange(3, "hello", &json!({})).ok()?;
    // The planted fault compares with this program's own file, which no server runs.
    let ours = if crate::faults::Faults::from_environment().is("notice-own-file") {
        platform::executable_identity()?
    } else {
        platform::file_identity(&crate::programs::server().ok()?)?
    };
    let build = &hello["build"];
    if build["executable"].as_str() == Some(ours.as_str()) { return Some(None); }
    let version = build["version"].as_str();
    let named = version.map_or_else(|| "an older build".to_owned(), |v| format!("another v{v} build"));
    // A server of 2.1 or later hands its shells over to the installed build when it restarts; an older one cannot,
    // and its restart is refused, so it is reset, which ends its shells.
    Some(Some(if version.is_some_and(keeps_shells_on_restart) {
        format!(
            "Session server is {named}. Restart it to update (boltty-cli server restart or the palette); its shells \
             keep running."
        )
    } else {
        format!("Session server is {named}. Reset it to update (boltty-cli server reset or the palette); that ends its shells.")
    }))
}

/// Whether a server of `version` (`MAJOR.MINOR.PATCH`, maybe with `-dev.N`) can keep its shells across a restart:
/// 2.1 and later.
fn keeps_shells_on_restart(version: &str) -> bool {
    let mut parts = version.split(['.', '-']).map(str::parse::<u64>);
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= (2, 1),
        _ => false,
    }
}

pub fn connect_pipe(socket: &Path) -> Result<Client, String> {
    let exe = crate::programs::server().map_err(|e| e.to_string())?;
    let args = [
        OsString::from("--stdio"),
        OsString::from("--socket"),
        socket.as_os_str().to_os_string(),
    ];
    let child = platform::spawn_pipe(exe.as_os_str(), &args)
        .map_err(|e| format!("cannot launch stdio bridge: {e}"))?;
    Client::from_child(child).map_err(|e| format!("cannot connect stdio bridge: {e}"))
}

fn invalid(id: Value) -> Value {
    json!({"id":id,"ok":false,"error":{"code":"invalid_request","message":"Invalid bridge request"}})
}

// Incremental bounded framing, including malicious input with no newline.
fn read_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::other("incomplete stdio request"))
            };
        }
        let n = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i + 1);
        if line.len() + n > 1024 * 1024 {
            return Err(io::Error::other("stdio request exceeds 1 MiB"));
        }
        let complete = bytes[n - 1] == b'\n';
        line.extend_from_slice(&bytes[..n]);
        reader.consume(n);
        if complete {
            return Ok(Some(line));
        }
    }
}

pub fn stdio(socket: &Path) -> Result<(), String> {
    stdio_configured(socket, None, crate::config::StartupOverrides::default())
}
pub fn stdio_configured(socket: &Path, config_path: Option<&Path>, flags: crate::config::StartupOverrides) -> Result<(), String> {
    let mut config = crate::config::Config::load(config_path)?;
    flags.apply(&mut config);
    let client = match connect_start_configured(socket, true, config_path, flags.post_ai) {
        Ok((client, _)) => {
            if config.post_ai {
                client.exchange(4, "post_ai", &json!({"enabled":true,"force":flags.post_ai})).map_err(|e| e.message)?;
            }
            client
        },
        // Inside a terminal, owner denial is expected. Preserve that role and
        // keep forwarding, including explicit auth requests carrying a token.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            if config.post_ai { return Err(boltty_core::POST_AI_REASON.into()); }
            Client::connect_agent(socket).map_err(|_| "cannot connect agent bridge".to_string())?
        }
        Err(error) => return Err(format!("cannot connect stdio bridge: {error}")),
    };
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut previous_id = None;
    while let Some(line) = read_line(&mut reader).map_err(|e| e.to_string())? {
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(mut request) => {
                let id = request.get("id").cloned().unwrap_or(Value::Null);
                let sequence = id
                    .as_str()
                    .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|s| s.parse::<u64>().ok());
                let version = request.get("v").and_then(Value::as_u64);
                let op = request.get("op").and_then(Value::as_str).map(str::to_owned);
                if let (Some(sequence), Some(version), Some(op)) = (sequence, version, op) {
                    if previous_id.is_some_and(|old| sequence <= old) {
                        invalid(id)
                    } else {
                        previous_id = Some(sequence);
                        // Client assigns backend IDs. Never pass pipe IDs or
                        // internal handshake IDs into the backend connection.
                        let args = request.as_object_mut().unwrap();
                        args.remove("id");
                        args.remove("v");
                        args.remove("op");
                        match client.exchange(version, &op, &request) {
                            Ok(result) => json!({"id":id,"ok":true,"result":result}),
                            // Do not echo backend messages: in particular an
                            // invalid auth request must never expose its token.
                            Err(error) => {
                                json!({"id":id,"ok":false,"error":{"code":error.code,"message":"Request failed"}})
                            }
                        }
                    }
                } else {
                    invalid(id)
                }
            }
            Err(_) => invalid(Value::Null),
        };
        serde_json::to_writer(&mut writer, &response)
            .map_err(|_| "cannot write bridge reply".to_string())?;
        writer
            .write_all(b"\n")
            .and_then(|_| writer.flush())
            .map_err(|_| "cannot write bridge reply".to_string())?;
    }
    Ok(())
}
