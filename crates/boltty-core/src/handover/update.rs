//! The update itself: an owner asks (`update_server`), the server saves its state into anonymous memory, has the
//! installed build check that it can read it, answers, and replaces itself with that build in the same process.
//!
//! Which build: the file at the running server's own path, read from `/proc/self/exe` (" (deleted)" removed, as a
//! package upgrade leaves it). No request names a program.
//!
//! What crosses the `exec`: the state in a memfd (never a file) whose number follows `--take-over`, the PTY
//! masters, the listening socket and the instance lock. Each is made inheritable only for the `exec` and is closed-on-exec again in the new build, so
//! no shell or new pane inherits any of them. The command line is the old one plus `--take-over`; no secret is put
//! in it or in the environment (the owner token is read again from its file).

use super::{Reader, Result as StateResult, VERSION, error as state_error, input_door};
use crate::{CoreError, Engine, Handover};
use serde_json::{Value, json};
use std::{
    ffi::{CString, OsString},
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{ffi::OsStrExt, process::CommandExt},
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// This process image's id: different after every `exec`, also when the pid stays. An update keeps the pid, so a
/// client waiting for the new build to answer tells the old image, still shutting down, from the new one by this.
pub fn image_id() -> String {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        format!("{:x}-{nanos:x}", std::process::id())
    })
    .clone()
}

/// The fd `--check-state` reads the state from.
pub const STATE_FD: RawFd = 3;
/// How long the new build may take to check the state.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// An update between its answer and its `exec`.
enum Pending {
    /// The shells go on in the new build.
    Keep { engine: Engine, handover: Handover, state: OwnedFd, exe: PathBuf },
    /// The shells end: the new build starts afresh in this process, as a restart would, and brings the layout back
    /// if `restore_layout` is on.
    End { engine: Engine, exe: PathBuf },
}

static UPDATING: AtomicBool = AtomicBool::new(false);
/// `keep_shells_on_upgrade`, as the server last read it from its config.
static KEEP_SHELLS: AtomicBool = AtomicBool::new(true);

/// The `keep_shells_on_upgrade` setting, set by the server at start and on every config reload. Off, an update
/// that would keep the shells is refused unless the request asks to end them.
pub fn set_keep_shells(on: bool) {
    KEEP_SHELLS.store(on, Ordering::Release);
}
/// This build's version as `--version` prints it, set by the server program.
static BUILD: Mutex<Option<String>> = Mutex::new(None);

/// This build's version, as the program's `--version` prints it: the reply names both builds the same way.
pub fn set_build(version: &str) {
    *BUILD.lock().unwrap() = Some(version.to_owned());
}

/// The variable an update that ended the shells leaves for the build it starts, which takes it out again.
const SHELLS_ENDED: &str = "BOLTTY_SHELLS_ENDED";

/// Whether an update that ended the shells started this image.
static ENDED_SHELLS: AtomicBool = AtomicBool::new(false);

/// Notes whether an update that ended the shells started this image. Call it first, while the process has one thread:
/// it takes the variable out of the environment, so no pane inherits it.
pub fn note_ended_shells() {
    if std::env::var_os(SHELLS_ENDED).is_some() {
        ENDED_SHELLS.store(true, Ordering::Release);
        // SAFETY: the caller promises that no other thread runs yet.
        unsafe { std::env::remove_var(SHELLS_ENDED) };
    }
}

/// Whether this image came after the shells of the one before it were ended, so that no pane of that one is left.
pub fn shells_ended() -> bool {
    ENDED_SHELLS.load(Ordering::Acquire)
}

/// The update that has been answered and not started yet.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
/// The listening socket and the instance lock, which the new build takes over: registered by the server when it
/// binds and locks.
static KEPT: Mutex<(Option<RawFd>, Option<RawFd>)> = Mutex::new((None, None));

/// The server's listening socket, kept across an update.
pub fn keep_listener(fd: RawFd) {
    KEPT.lock().unwrap().0 = Some(fd);
}

/// The server's instance lock, kept across an update.
pub fn keep_lock(fd: RawFd) {
    KEPT.lock().unwrap().1 = Some(fd);
}

fn refused(message: impl Into<String>) -> CoreError {
    CoreError { code: "update_refused".into(), message: message.into() }
}

/// The running server's executable as installed now: `/proc/self/exe` with the " (deleted)" a replaced file leaves.
fn own_executable() -> io::Result<PathBuf> {
    let link = std::fs::read_link("/proc/self/exe")?;
    let bytes = link.as_os_str().as_bytes();
    let bytes = bytes.strip_suffix(b" (deleted)").unwrap_or(bytes);
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

fn memfd(bytes: &[u8]) -> io::Result<OwnedFd> {
    // SAFETY: the name is a valid C string; the returned fd is owned here.
    let fd = unsafe { libc::memfd_create(c"boltty-handover".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(bytes)?;
    Ok(OwnedFd::from(file))
}

/// Runs `<exe> --check-state` with the state on fd 3 and returns the version it read and the build it is (from its
/// `build VERSION` line on standard error, None from a build that does not say), or why it could not.
fn check(exe: &PathBuf, state: &OwnedFd) -> std::result::Result<(u32, Option<String>), String> {
    let fd = state.as_raw_fd();
    let mut command = Command::new(exe);
    command.arg("--check-state").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: dup2 and lseek are async-signal-safe; the child only rearranges its own fds before exec.
    unsafe {
        command.pre_exec(move || {
            crate::platform::restore_open_files_in_child();
            // dup2 onto itself would leave close-on-exec set, so an fd already at 3 only has the flag cleared.
            let moved = if fd == STATE_FD {
                libc::fcntl(fd, libc::F_SETFD, 0)
            } else {
                libc::dup2(fd, STATE_FD)
            };
            if moved < 0 || libc::lseek(STATE_FD, 0, libc::SEEK_SET) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|err| format!("it did not start ({err})"))?;
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            // A check takes a few milliseconds: a 10 ms step here would add most of one to every update.
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it did not finish the check in time".into());
            },
            Err(err) => return Err(err.to_string()),
        }
    };
    let mut out = String::new();
    let mut err = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut err);
    }
    if !status.success() {
        let line = err.lines().last().unwrap_or("").trim();
        let line = line.strip_prefix("boltty-server: ").unwrap_or(line);
        return Err(match status.code() {
            Some(code) if !line.is_empty() => format!("{line} (exit {code})"),
            Some(code) => format!("its check exited with {code}"),
            None => "its check crashed".into(),
        });
    }
    let version = out
        .trim()
        .strip_prefix("ok ")
        .and_then(|version| version.parse().ok())
        .ok_or_else(|| "its check gave no answer".to_owned())?;
    let build = err.lines().find_map(|line| line.strip_prefix("build ")).map(|build| build.trim().to_owned());
    Ok((version, build.filter(|build| !build.is_empty())))
}

/// The installed build's version line (`boltty-server 2.1.0-dev.3`), for the reply.
fn build_version(exe: &PathBuf) -> String {
    let mut command = Command::new(exe);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    crate::platform::restore_open_files(&mut command);
    command
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|line| line.split_whitespace().nth(1).map(str::to_owned))
        .unwrap_or_default()
}

/// The owner's `update_server`. On success the reply is returned and the update waits for [`exec_pending`],
/// which the transport calls once the reply is on its way.
pub fn request_update(engine: &Engine, args: &Value) -> std::result::Result<Value, CoreError> {
    let honour_path = crate::faults::planted("handover-honour-path");
    if let Some(obj) = args.as_object() {
        for key in obj.keys() {
            let allowed = matches!(key.as_str(), "v" | "id" | "op" | "end_shells") || (honour_path && key == "path");
            if key == "end_shells" && !obj[key].is_boolean() {
                return Err(CoreError { code: "invalid_request".into(), message: "end_shells must be a boolean".into() });
            }
            if !allowed {
                return Err(CoreError { code: "invalid_request".into(), message: format!("unknown field {key}") });
            }
        }
    }
    if UPDATING.swap(true, Ordering::AcqRel) {
        return Err(refused("An update is already running."));
    }
    let result = prepare(engine, args, honour_path);
    if result.is_err() {
        input_door::open();
        engine.release_runs();
        UPDATING.store(false, Ordering::Release);
    }
    result
}

fn prepare(engine: &Engine, args: &Value, honour_path: bool) -> std::result::Result<Value, CoreError> {
    let exe = match args.get("path").and_then(Value::as_str) {
        Some(path) if honour_path => PathBuf::from(path),
        _ => own_executable().map_err(|err| refused(format!("The server cannot find its own program: {err}.")))?,
    };
    if !exe.is_file() {
        let name = exe.file_name().map_or_else(|| "boltty-server".into(), |name| name.to_string_lossy().into_owned());
        return Err(refused(format!("No {name} at {}. Nothing changed.", exe.display())));
    }
    let end_shells = args.get("end_shells").and_then(Value::as_bool).unwrap_or(false);
    // An update that ends the shells starts afresh and leaves the saved tabs alone. The planted fault
    // `update-drops-held-tabs` lets the other go ahead too.
    if !end_shells
        && let Some(why) = engine.tabs_held()
        && !crate::faults::planted("update-drops-held-tabs")
    {
        return Err(refused(format!("Saved tabs wait for their folder, and an update would lose them. Nothing changed. {why}")));
    }
    let keep = KEEP_SHELLS.load(Ordering::Acquire) || crate::faults::planted("handover-setting-ignored");
    if !keep && !end_shells {
        let (shells, busy) = engine.shell_counts();
        let shells = if shells == 1 { "1 shell".to_owned() } else { format!("{shells} shells") };
        return Err(refused(format!("This update ends {shells} ({busy} with a running command).")));
    }
    // From here on no command started by `run` is taken, started or recorded: the new build goes on with the one that
    // goes and with the queue. An update that ends the shells ends them too, as it was asked to.
    engine.hold_runs(end_shells)?;
    if end_shells {
        // The layout file keeps the tabs from here on: the new build restores them. The planted fault
        // `handover-no-layout-hold` leaves it unheld.
        if !crate::faults::planted("handover-no-layout-hold") {
            engine.hold_layout_saves(true);
        }
        let panes = engine.tab_ids().len();
        let to = build_version(&exe);
        *PENDING.lock().unwrap() = Some(Pending::End { engine: engine.clone(), exe });
        let from = BUILD.lock().unwrap().clone().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        return Ok(json!({"updating": true, "pid": std::process::id(), "panes": panes, "from": from, "to": to,
            "shells_ended": true}));
    }
    // What is typed from here on waits, since no pane can take it: see `input_door`.
    input_door::shut();
    let handover = engine.handover_save()?;
    // The fault's gap is a few milliseconds wide by itself, too narrow for a check to hit every time.
    if crate::faults::run_start_during_update() {
        std::thread::sleep(Duration::from_millis(300));
    }
    let (listener, lock) = *KEPT.lock().unwrap();
    let mut bytes = handover.state.clone();
    let mut trailer = super::Writer::new();
    trailer.option(listener, super::Writer::i32);
    trailer.option(lock, super::Writer::i32);
    bytes.extend(trailer.into_bytes());
    let undo = |handover: Handover, message: String| {
        handover.resume();
        refused(message)
    };
    let state = match memfd(&bytes) {
        Ok(state) => state,
        Err(err) => return Err(undo(handover, format!("The server could not hold its state: {err}. Nothing changed."))),
    };
    if crate::faults::planted("handover-state-file") {
        let dir = std::env::var_os("TMPDIR").unwrap_or_else(|| OsString::from("/tmp"));
        let _ = std::fs::write(PathBuf::from(dir).join("boltty-handover.state"), &bytes);
    }
    // The planted fault `run-env-on-disk` leaves the state in the home folder.
    if crate::faults::planted("run-env-on-disk")
        && let Some(home) = std::env::var_os("HOME")
    {
        let _ = std::fs::write(PathBuf::from(home).join("boltty-handover.state"), &bytes);
    }
    // The check names the new build, so the reply needs no second start of it (`--version`) unless it did not.
    let mut checked_build = None;
    if !crate::faults::planted("handover-skip-check") {
        match check(&exe, &state) {
            Ok((version, build)) if version == VERSION => checked_build = build,
            Ok((version, _)) => {
                return Err(undo(handover, format!(
                    "The new server reads state version {version}; this server wrote version {VERSION}. Nothing changed."
                )));
            },
            Err(reason) => {
                return Err(undo(handover, format!("The new server could not take over: {reason}. Nothing changed.")));
            },
        }
    }
    let panes = engine.tab_ids().len();
    let to = checked_build.unwrap_or_else(|| build_version(&exe));
    *PENDING.lock().unwrap() = Some(Pending::Keep { engine: engine.clone(), handover, state, exe });
    let from = BUILD.lock().unwrap().clone().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    Ok(json!({"updating": true, "pid": std::process::id(), "panes": panes, "from": from, "to": to}))
}

pub(crate) fn inheritable(fd: RawFd, on: bool) {
    // SAFETY: F_GETFD and F_SETFD only change this fd's close-on-exec flag.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags >= 0 {
            let flags = if on { flags & !libc::FD_CLOEXEC } else { flags | libc::FD_CLOEXEC };
            libc::fcntl(fd, libc::F_SETFD, flags);
        }
    }
}

/// Replaces this process with the checked build, if an update was answered. Returns only when there was none or
/// the `exec` failed, in which case every terminal is given back and the server goes on.
pub fn exec_pending() {
    let pending = PENDING.lock().unwrap().take();
    let (engine, handover, state, exe) = match pending {
        None => return,
        Some(Pending::End { engine, exe }) => return exec_fresh(&engine, &exe),
        Some(Pending::Keep { engine, handover, state, exe }) => (engine, handover, state, exe),
    };
    let (listener, lock) = *KEPT.lock().unwrap();
    let kept: Vec<RawFd> =
        handover.fds.iter().copied().chain(listener).chain(lock).chain([state.as_raw_fd()]).collect();
    for fd in &kept {
        inheritable(*fd, true);
    }
    // The old command line without an earlier `--take-over N`, then this update's.
    let args = old_args();
    let program = CString::new(exe.as_os_str().as_bytes()).unwrap_or_default();
    let mut argv = vec![program.clone()];
    argv.extend(args);
    argv.push(c"--take-over".to_owned());
    argv.push(CString::new(state.as_raw_fd().to_string()).unwrap_or_default());
    if crate::faults::planted("handover-token-in-env")
        && let Some(socket) = std::env::var_os("BOLTTY_SOCKET")
        && let Ok(token) = crate::platform::owner_token(std::path::Path::new(&socket), false)
    {
        // SAFETY: the process is about to be replaced; no other thread reads the environment meanwhile.
        unsafe { std::env::set_var("BOLTTY_OWNER_TOKEN", token.trim()) };
    }
    let mut pointers: Vec<*const libc::c_char> = argv.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());
    // SAFETY: execv gets NUL-terminated strings and a null-ended array that live until it returns.
    let failed = unsafe {
        libc::execv(program.as_ptr(), pointers.as_ptr());
        io::Error::last_os_error()
    };
    eprintln!("boltty: the update could not start {}: {failed}; the server goes on", exe.display());
    for fd in &kept {
        inheritable(*fd, false);
    }
    handover.resume();
    input_door::open();
    engine.release_runs();
    UPDATING.store(false, Ordering::Release);
}

/// The command line this process was started with, without an earlier `--take-over N`.
fn old_args() -> Vec<CString> {
    let cmdline = std::fs::read("/proc/self/cmdline").unwrap_or_default();
    let mut old: Vec<&[u8]> = cmdline.split(|byte| *byte == 0).skip(1).filter(|arg| !arg.is_empty()).collect();
    if let Some(at) = old.iter().position(|arg| *arg == b"--take-over") {
        old.drain(at..(at + 2).min(old.len()));
    }
    old.into_iter().filter_map(|arg| CString::new(arg).ok()).collect()
}

/// An update that ends the shells: every pane is stopped (running commands are saved to history as interrupted),
/// then the new build starts afresh in this same process. Its listener and lock close with the `exec`, and the
/// new build takes them again as any server starting does.
fn exec_fresh(engine: &Engine, exe: &std::path::Path) {
    engine.finish_history();
    engine.shutdown();
    engine.flush_logs();
    // The planted fault `handover-no-layout-hold`: the layout is saved once more after the shells ended, as an unheld
    // save would, so the file loses the tabs the new build should restore.
    if crate::faults::planted("handover-no-layout-hold")
        && let Some(save) = LAYOUT_SAVER.lock().unwrap().as_ref()
    {
        save(engine);
    }
    // SAFETY: the process is about to be replaced; no other thread reads the environment meanwhile.
    unsafe { std::env::set_var(SHELLS_ENDED, "1") };
    let program = CString::new(exe.as_os_str().as_bytes()).unwrap_or_default();
    let mut argv = vec![program.clone()];
    argv.extend(old_args());
    let mut pointers: Vec<*const libc::c_char> = argv.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());
    // SAFETY: execv gets NUL-terminated strings and a null-ended array that live until it returns.
    let failed = unsafe {
        libc::execv(program.as_ptr(), pointers.as_ptr());
        io::Error::last_os_error()
    };
    // The panes are gone; without the new build this server has nothing left to serve.
    eprintln!("boltty: the update could not start {}: {failed}", exe.display());
    std::process::exit(1);
}

/// How the server saves its layout file, for the planted fault `handover-no-layout-hold` (see `exec_fresh`).
type LayoutSaver = Box<dyn Fn(&Engine) + Send>;
static LAYOUT_SAVER: Mutex<Option<LayoutSaver>> = Mutex::new(None);

/// Registers the server's layout save, which only the planted fault `handover-no-layout-hold` calls from here.
pub fn set_layout_saver(save: impl Fn(&Engine) + Send + 'static) {
    *LAYOUT_SAVER.lock().unwrap() = Some(Box::new(save));
}

/// What the new build takes over: the engine, the listener and the instance lock.
pub struct TakeOver {
    pub engine: Engine,
    pub listener: Option<RawFd>,
    pub lock: Option<RawFd>,
}

/// The fds this process holds above stderr: the candidates for what the old build handed over.
fn open_fds() -> Vec<RawFd> {
    std::fs::read_dir("/proc/self/fd")
        .map(|dir| {
            dir.flatten()
                .filter_map(|entry| entry.file_name().to_str().and_then(|name| name.parse().ok()))
                .filter(|fd| *fd > 2)
                .collect()
        })
        .unwrap_or_default()
}

/// Reads the state from `fd` and closes it.
fn read_state(fd: RawFd) -> io::Result<Vec<u8>> {
    // Only an fd this process has open is taken, so a wrong number cannot close something twice.
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the fd was handed over for this read and is closed by the File when it is dropped.
    let mut file = unsafe { File::from_raw_fd(fd) };
    let mut bytes = Vec::new();
    std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(0))?;
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// `--check-state`: reads the state on fd 3 the way a take-over would, without adopting anything, and prints
/// `ok N` with N the version the state was written in, never this build's own: the running server goes on only when
/// N is the version it wrote, so an older server can hand over to a build that writes a newer format. Errors are one
/// line for the caller to show.
pub fn check_state() -> StateResult<u32> {
    let bytes = read_state(STATE_FD).map_err(|err| state_error(format!("state unreadable: {err}")))?;
    let mut r = Reader::new(&bytes);
    let version = Engine::handover_check(&mut r).map_err(|err| {
        if err.0.starts_with("state version ") { err } else { state_error(format!("state unreadable: {}", err.0)) }
    })?;
    read_trailer(&mut r).map_err(|err| state_error(format!("state unreadable: {}", err.0)))?;
    r.finish().map_err(|err| state_error(format!("state unreadable: {}", err.0)))?;
    // The planted fault `check-reports-newest` answers this build's own version, as before.
    Ok(if crate::faults::planted("check-reports-newest") { VERSION } else { version })
}

fn read_trailer(r: &mut Reader<'_>) -> StateResult<(Option<RawFd>, Option<RawFd>)> {
    Ok((r.option(Reader::i32)?, r.option(Reader::i32)?))
}

/// `--take-over FD`: reads the state from `fd` and goes on with the engine, the terminals, the listener and the lock the
/// old build kept open. Every kept fd is closed-on-exec again, so no program started from here inherits one.
pub fn take_over(fd: RawFd) -> StateResult<TakeOver> {
    let bytes = read_state(fd).map_err(|err| state_error(format!("cannot read the handed-over state: {err}")))?;
    let mut fds = open_fds();
    let mut r = Reader::new(&bytes);
    let engine = Engine::handover_restore(&mut r, &mut fds)?;
    let (listener, lock) = read_trailer(&mut r)?;
    r.finish()?;
    let leak = crate::faults::planted("handover-leak-fd");
    for fd in listener.into_iter().chain(lock) {
        inheritable(fd, leak);
    }
    if leak {
        // A stray inheritable fd, as a forgotten state fd would be.
        unsafe { libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY) };
    }
    Ok(TakeOver { engine, listener, lock })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The saved state this release's format reads, as `--check-state` reads it: the engine's part, then the
    /// listener and lock fd numbers (none here). Each release keeps such a sample; the next one must read it.
    /// Version 1 (2.1.0), kept for as long as [`super::super::OLDEST`] is 1.
    const SAMPLE_V1: &[u8] = include_bytes!("../../tests/handover/v1.state");
    /// Version 2: as version 1, with one `started_from` pair.
    const SAMPLE_V2: &[u8] = include_bytes!("../../tests/handover/v2.state");
    /// Version 3: as version 2, without each terminal's second escape parser.
    const SAMPLE_V3: &[u8] = include_bytes!("../../tests/handover/v3.state");
    /// Version 4: as version 3, without each pane's masked mirror terminal.
    const SAMPLE_V4: &[u8] = include_bytes!("../../tests/handover/v4.state");
    /// Version 5: as version 4, with the instance's name (`main`) after the header.
    const SAMPLE_V5: &[u8] = include_bytes!("../../tests/handover/v5.state");
    /// Version 6: as version 5, with no logs' folders and no runner sessions (two empty strings) after the name.
    const SAMPLE_V6: &[u8] = include_bytes!("../../tests/handover/v6.state");
    /// Version 7: as version 6, with the window groups (none here) after the pane door.
    const SAMPLE_V7: &[u8] = include_bytes!("../../tests/handover/v7.state");
    /// Version 8: as version 7, with the sessions' values (one here) after the window groups.
    const SAMPLE_V8: &[u8] = include_bytes!("../../tests/handover/v8.state");
    /// Version 9: as version 8, with a runner session's runs and queue and a run's key at the end.
    const SAMPLE_V9: &[u8] = include_bytes!("../../tests/handover/v9.state");

    /// Version 10: as version 9, with a made-up token and one resume report in the pane.
    const SAMPLE_V10: &[u8] = include_bytes!("../../tests/handover/v10.state");

    fn check(bytes: &[u8]) -> StateResult<u32> {
        let mut r = Reader::new(bytes);
        let version = Engine::handover_check(&mut r)?;
        read_trailer(&mut r)?;
        r.finish()?;
        Ok(version)
    }

    #[test]
    fn every_kept_sample_is_read_in_its_own_version() {
        // Each sample answers the version it was written in, which is what an older server checks for.
        assert_eq!(check(SAMPLE_V1), Ok(1));
        assert_eq!(&SAMPLE_V1[8..12], &1u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V2), Ok(2));
        assert_eq!(&SAMPLE_V2[8..12], &2u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V3), Ok(3));
        assert_eq!(&SAMPLE_V3[8..12], &3u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V4), Ok(4));
        assert_eq!(&SAMPLE_V4[8..12], &4u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V5), Ok(5));
        assert_eq!(&SAMPLE_V5[8..12], &5u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V6), Ok(6));
        assert_eq!(&SAMPLE_V6[8..12], &6u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V7), Ok(7));
        assert_eq!(&SAMPLE_V7[8..12], &7u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V8), Ok(8));
        assert_eq!(&SAMPLE_V8[8..12], &8u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V9), Ok(9));
        assert_eq!(&SAMPLE_V9[8..12], &9u32.to_le_bytes());
        assert_eq!(check(SAMPLE_V10), Ok(10));
        assert_eq!(&SAMPLE_V10[8..12], &10u32.to_le_bytes());
        assert!(SAMPLE_V10.windows(19).any(|part| part == b"sample-conversation"));
        assert!(SAMPLE_V9.windows(10).any(|part| part == b"sample run"));
        // The one value in it: its key and text stand in the state as they were given.
        for text in ["sample-key", "sample value"] {
            assert!(SAMPLE_V8.windows(text.len()).any(|part| part == text.as_bytes()), "{text}");
        }
    }

    #[test]
    fn started_from_is_carried_from_version_2_on() {
        use crate::engine::started_from_round_trip;
        // The pane door's piece on its own: saved, read back and saved again, byte for byte.
        let pairs = [("t7", "t0"), ("t9", "t3")];
        let (saved, back, again) = started_from_round_trip(&pairs, 2);
        assert_eq!(back, vec![("t7".to_owned(), "t0".to_owned()), ("t9".to_owned(), "t3".to_owned())]);
        assert_eq!(again, saved);
        // A version 1 state has none, and reads no bytes for it.
        assert!(started_from_round_trip(&pairs, 1).1.is_empty());
    }

    /// Writes the sample: `cargo test -p boltty-core write_handover_sample -- --ignored`. A pane that ran one
    /// command and holds its output, so terminals, blocks and commands are all in it. Nothing in it names this
    /// machine: the command prints a fixed text and runs in `/`.
    #[test]
    #[ignore]
    fn write_handover_sample() {
        let engine = Engine::new();
        let tab = engine.request("open_tab", &json!({"rows": 8, "cols": 40}), true).unwrap()["tab_id"]
            .as_str().unwrap().to_owned();
        let argv = ["sh", "-c", "printf 'handover sample\\n'; read line"];
        let command = engine.request("run", &json!({"tab_id": tab, "argv": argv, "cwd": "/"}), true).unwrap()
            ["command_id"].as_str().unwrap().to_owned();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while engine.request("get_output", &json!({"tab_id": tab, "command_id": command, "offset": 0, "limit": 64,
            "encoding": "utf8"}), true).unwrap()["data"] != "handover sample\r\n"
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
        // From version 2 on, a session this pane's command started (a made-up pane id; nothing names the machine).
        engine.handover_sample_started_from(&tab, "t0");
        // From version 8 on, a value on the session.
        engine.handover_sample_value(&tab, "sample-key", "sample value");
        // From version 9 on, a runner session's runs.
        engine.handover_sample_runs(&tab);
        // From version 10 on, a resume report.
        engine.handover_sample_report(&tab);
        let handover = engine.handover_save().unwrap();
        let mut bytes = handover.state.clone();
        let mut trailer = super::super::Writer::new();
        trailer.option(None::<RawFd>, super::super::Writer::i32);
        trailer.option(None::<RawFd>, super::super::Writer::i32);
        bytes.extend(trailer.into_bytes());
        check(&bytes).unwrap();
        // One file per format, so writing a new one never overwrites an older sample.
        let path = format!("{}/tests/handover/v{}.state", env!("CARGO_MANIFEST_DIR"), super::super::VERSION);
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        handover.resume();
        engine.shutdown();
    }
}
