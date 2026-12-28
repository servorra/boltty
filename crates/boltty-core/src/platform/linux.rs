use boltty_vt::{
    event::{OnResize, WindowSize},
    tty::{self, ChildEvent, EventedPty, EventedReadWrite},
};
use std::{
    ffi::{CString, OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Seek, Write},
    net::Shutdown,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
            process::{CommandExt, ExitStatusExt},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command as HelperCommand, Stdio},
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

/// Owns the foreground Linux clipboard helper until replacement or shutdown.
#[derive(Default)]
pub struct Clipboard {
    child: Option<Child>,
}

impl Clipboard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Copies at most 1 MiB without writing into a potentially blocked pipe.
    /// Success means the helper was spawned, not that the display accepted it.
    pub fn copy(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.copy_to(bytes, false)
    }

    /// Like copy, into the PRIMARY selection (middle-click paste) when `primary`.
    pub fn copy_to(&mut self, bytes: &[u8], primary: bool) -> io::Result<()> {
        if bytes.len() > 1024 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "clipboard input exceeds 1 MiB",
            ));
        }
        let mut command = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            let mut command = HelperCommand::new("wl-copy");
            command.args(["--foreground", "--type", "text/plain;charset=utf-8"]);
            if primary { command.arg("--primary"); }
            command
        } else {
            let mut command = HelperCommand::new("xclip");
            command.args(["-selection", if primary { "primary" } else { "clipboard" }, "-in", "-quiet"]);
            command
        };

        // Anonymous RAM-backed input: no clipboard bytes touch a named disk file.
        use std::os::fd::FromRawFd;
        let name = c"boltty-clipboard";
        let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 { return Err(io::Error::other("could not create clipboard memory input")); }
        let mut input = unsafe { File::from_raw_fd(fd) };
        input.write_all(bytes)?;
        input.rewind()?;

        self.stop()?;
        restore_open_files(&mut command);
        self.child = Some(
            command
                .stdin(Stdio::from(input))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        "clipboard helper unavailable",
                    )
                })?,
        );
        Ok(())
    }

    fn stop(&mut self) -> io::Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait()?.is_none() {
                child.kill()?;
                child.wait()?;
            }
            self.child = None;
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Read only the clipboard selection with a bounded capture and helper lifetime.
/// Helpers' stderr and clipboard bytes are never used in diagnostics.
pub fn clipboard_read() -> io::Result<Vec<u8>> {
    selection_read(false)
}

/// clipboard_read for the PRIMARY selection when `primary`.
pub fn selection_read(primary: bool) -> io::Result<Vec<u8>> {
    const LIMIT: usize = 64 * 1024;
    let mut command = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let mut command = HelperCommand::new("wl-paste");
        command.args(["--no-newline", "--type", "text/plain;charset=utf-8"]);
        if primary { command.arg("--primary"); }
        command
    } else {
        let mut command = HelperCommand::new("xclip");
        command.args(["-selection", if primary { "primary" } else { "clipboard" }, "-out"]);
        command
    };
    restore_open_files(&mut command);
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped())
        .stderr(Stdio::null()).spawn().map_err(|_| io::Error::other("clipboard read helper unavailable"))?;
    let result = (|| {
        let mut output = child.stdout.take().ok_or_else(|| io::Error::other("clipboard capture unavailable"))?;
        let fd = output.as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::other("clipboard capture unavailable"));
        }
        let deadline = Instant::now() + Duration::from_millis(750);
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut eof = false;
        loop {
            if Instant::now() >= deadline { return Err(io::Error::new(io::ErrorKind::TimedOut, "clipboard read timed out")); }
            if !eof {
                // At the bound probe one byte, but never retain an oversized capture.
                let count = (LIMIT - bytes.len()).clamp(1, buffer.len());
                match output.read(&mut buffer[..count]) {
                    Ok(0) => eof = true,
                    Ok(n) => {
                        if bytes.len() + n > LIMIT { return Err(io::Error::other("clipboard read exceeds 64 KiB")); }
                        bytes.extend_from_slice(&buffer[..n]);
                        continue;
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
                    Err(_) => return Err(io::Error::other("clipboard capture failed")),
                }
            }
            if eof
                && let Some(status) = child.try_wait().map_err(|_| io::Error::other("clipboard helper status unavailable"))?
            {
                return if status.success() { Ok(bytes) } else { Err(io::Error::other("clipboard read helper failed")) };
            }
            thread::sleep(Duration::from_millis(5));
        }
    })();
    // Only this owned PID is stopped/reaped, including capture failures/timeouts.
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

static NOTIFICATION_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct NotificationSlot;
impl Drop for NotificationSlot {
    fn drop(&mut self) {
        NOTIFICATION_WORKERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Best-effort desktop notification for a command that ran long. Never includes command text or output.
pub fn send_command_finished_notification(exit_code: Option<i32>) {
    let code = exit_code.map_or_else(|| "unknown".into(), |code| code.to_string());
    desktop_notice("Boltty".into(), format!("Command finished (exit {code})"));
}

/// Best-effort desktop notification a program in a pane asked for (OSC 9 or OSC 777). The caller passes text the
/// server has already cleaned of control characters and masked; an empty title becomes "Boltty".
pub fn send_program_notification(title: &str, body: &str) {
    let title = if title.is_empty() { "Boltty" } else { title };
    desktop_notice(title.to_owned(), body.to_owned());
}

/// The desktop notification for an agent card (needs you, done, stopped), sent by the window while it is not
/// focused. The caller passes masked text with its markup already escaped; the notification has no actions, answers
/// are given in the window (the planted fault `desktop-actions` adds one).
pub fn send_agent_notification(summary: &str, body: &str, with_action: bool) {
    let action = with_action.then(|| "--action=open=Open".to_owned());
    desktop_notice_with(summary.to_owned(), body.to_owned(), action);
}

/// Runs `notify-send`. At most eight helpers run concurrently; excess notifications are dropped. Spawning and
/// waiting happen off the caller's thread. Helpers get two seconds before being killed and reaped; missing
/// helpers/session buses are nonfatal. "--" ends the options, so a text starting with "-" is never one.
fn desktop_notice(summary: String, body: String) {
    desktop_notice_with(summary, body, None);
}

/// `desktop_notice`, with an extra option before "--" when one is given.
fn desktop_notice_with(summary: String, body: String, option: Option<String>) {
    if NOTIFICATION_WORKERS
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < 8).then_some(n + 1)
        })
        .is_err()
    {
        return;
    }
    let slot = NotificationSlot;
    let _ = thread::Builder::new()
        .name("boltty-notification".into())
        .spawn(move || {
            let _slot = slot;
            let mut command = HelperCommand::new("notify-send");
            command
                .arg("--app-name=Boltty")
                .args(option)
                .arg("--")
                .arg(summary)
                .arg(body)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            restore_open_files(&mut command);
            let Ok(mut child) = command.spawn() else {
                return;
            };
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => return,
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                }
            }
        });
}

static SHUTDOWN: AtomicBool = AtomicBool::new(false);
extern "C" fn signal_shutdown(_: libc::c_int) {
    SHUTDOWN.store(true, Ordering::Relaxed);
}
pub fn install_shutdown_signals() -> io::Result<()> {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = signal_shutdown as *const () as usize;
        libc::sigemptyset(&mut action.sa_mask);
        for sig in [libc::SIGINT, libc::SIGTERM] {
            if libc::sigaction(sig, &action, std::ptr::null_mut()) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}
pub fn shutdown_requested() -> bool {
    SHUTDOWN.load(Ordering::Relaxed)
}
fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
pub struct LocalListener {
    inner: UnixListener,
    path: PathBuf,
    dev: u64,
    ino: u64,
}
pub struct LocalStream(UnixStream, Option<ProcessIdentity>);
impl LocalListener {
    pub fn bind(path: &Path) -> io::Result<Self> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| io::Error::other("socket requires private parent directory"))?;
        match fs::symlink_metadata(parent) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut b = fs::DirBuilder::new();
                b.mode(0o700);
                b.create(parent)?;
            }
            Err(e) => return Err(e),
            _ => (),
        }
        let meta = fs::symlink_metadata(parent)?;
        if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "socket parent must be owned and private",
            ));
        }
        // Never removes anything at the path: only `bind_locked`, under the instance lock, replaces a stale socket.
        let inner = UnixListener::bind(path)?;
        let meta = fs::symlink_metadata(path)?;
        let listener = Self {
            inner,
            path: path.into(),
            dev: meta.dev(),
            ino: meta.ino(),
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        listener.inner.set_nonblocking(true)?;
        Ok(listener)
    }
    /// Binds the session server's socket while `_lock` (the instance lock for this socket) is held. A socket that an
    /// ended server left behind is replaced, and only that: a real socket, owned by this user, in a private folder of
    /// this user's (mode 0700, no link), whose connect is refused, so nothing listens on it. Anything else at the path
    /// is refused with its full path and how to fix it, and never deleted: a link (even to a socket), a file, a FIFO,
    /// a folder, another user's socket, a socket in a shared or linked folder, a socket something listens on.
    pub fn bind_locked(path: &Path, _lock: &ServerLock) -> io::Result<Self> {
        use std::os::unix::fs::FileTypeExt;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| io::Error::other("socket requires private parent directory"))?;
        if matches!(fs::symlink_metadata(parent), Err(e) if e.kind() == io::ErrorKind::NotFound) {
            fs::DirBuilder::new().mode(0o700).create(parent)?;
        }
        if let Some(problem) = socket_folder_problem(parent) {
            return Err(problem);
        }
        if crate::faults::stale_socket_unlink_any() {
            // The planted fault: whatever stands at the path goes, unexamined (a folder excepted).
            if fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_dir()) {
                let _ = fs::remove_file(path);
            }
            return Self::bind(path);
        }
        if let Some(problem) = socket_problem(path) {
            return Err(problem);
        }
        if let Ok(found) = fs::symlink_metadata(path) {
            match UnixStream::connect(path) {
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        format!(
                            "{} is in use: something already listens on it; Boltty never replaces it: stop what \
                             listens there, or start Boltty with another --socket",
                            path.display()
                        ),
                    ));
                }
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    // Stale: nothing listens. The folder is this user's alone, so only this user could have
                    // swapped the file since it was looked at; remove it only if it is still the same socket.
                    if !crate::faults::stale_socket_refused()
                        && let Ok(now) = fs::symlink_metadata(path)
                        && now.dev() == found.dev()
                        && now.ino() == found.ino()
                        && now.file_type().is_socket()
                    {
                        fs::remove_file(path)?;
                    }
                }
                Err(error) => {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("{}: cannot tell whether a server listens on it: {error}", path.display()),
                    ));
                }
            }
        }
        Self::bind(path).map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
    }
    /// The path the socket is bound to.
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// The listening socket's fd, for a server update to keep open across its `exec`.
    pub fn raw_fd(&self) -> RawFd {
        self.inner.as_raw_fd()
    }
    /// Takes over the listening socket an earlier build of this process kept open across an update. It must be a
    /// listening Unix socket bound to `path`, as the socket file there still is.
    pub fn take_over(fd: RawFd, path: &Path) -> io::Result<Self> {
        // SAFETY: the fd was handed over for this listener alone and is owned by it from here on.
        let inner = unsafe { UnixListener::from_raw_fd(fd) };
        let bound = inner.local_addr()?;
        if bound.as_pathname() != Some(path) {
            return Err(io::Error::other(format!("the kept socket is not bound to {}", path.display())));
        }
        let meta = fs::symlink_metadata(path)?;
        inner.set_nonblocking(true)?;
        Ok(Self { inner, path: path.into(), dev: meta.dev(), ino: meta.ino() })
    }
    /// Waits until a connection is waiting to be accepted or `timeout` has passed, whichever comes first, so a
    /// connection is taken the moment it arrives rather than at the next look.
    pub fn wait_for_connection(&self, timeout: Duration) {
        let mut fd = libc::pollfd { fd: self.inner.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let millis = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: `fd` outlives the call and the count is 1. An interrupted or failed poll only ends the wait early.
        unsafe { libc::poll(&mut fd, 1, millis) };
    }
    pub fn accept(&self) -> io::Result<LocalStream> {
        let (stream, _) = self.inner.accept()?;
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut _ as *mut _,
                &mut len,
            )
        };
        if result < 0 {
            return Err(io::Error::last_os_error());
        }
        // A pid of 0 is a peer outside this server's pid namespace: the kernel cannot name it here, so the server
        // cannot tell whether it comes from a pane, and shuts it out.
        // The caller drops this connection and goes on serving: a peer that cannot be named is never a reason to stop.
        let unseen_trusted = cred.pid == 0 && crate::faults::pidns_unseen_peer_trusted();
        if len as usize != std::mem::size_of_val(&cred)
            || cred.uid != uid()
            || (cred.pid < 1 && !unseen_trusted)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "peer UID differs",
            ));
        }
        // Pin the kernel peer's lifetime before any authentication. A reused
        // PID must not turn an inherited connection into an owner connection.
        let peer = process_identity(cred.pid).ok();
        Ok(LocalStream(stream, peer))
    }
}
impl Drop for LocalListener {
    fn drop(&mut self) {
        if let Ok(m) = fs::symlink_metadata(&self.path)
            && m.dev() == self.dev && m.ino() == self.ino && m.uid() == uid()
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
impl LocalStream {
    pub fn connect(path: &Path) -> io::Result<Self> {
        use std::os::unix::fs::FileTypeExt;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| io::Error::other("socket requires private parent directory"))?;
        if let Some(problem) = socket_folder_problem(parent).or_else(|| socket_problem(path)) {
            return Err(problem);
        }
        private_directory(parent, false)?;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.file_type().is_socket() || metadata.uid() != uid() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "unsafe server socket",
            ));
        }
        let stream = UnixStream::connect(path)?;
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
        if unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                &mut cred as *mut _ as *mut _,
                &mut len,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        if len as usize != std::mem::size_of_val(&cred) || cred.uid != uid() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "server UID differs",
            ));
        }
        Ok(Self(stream, process_identity(cred.pid).ok()))
    }
    /// The first line the peer sends, its line end included, left in the stream for the next reader. None when no
    /// whole line of at most `most` bytes came within `limit`, or the peer hung up first.
    pub fn peek_line(&self, most: usize, limit: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + limit;
        let mut line = vec![0u8; most];
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let mut fds = [libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
            // SAFETY: `fds` is a valid array of one pollfd entry whose fd stays open for the call.
            unsafe { libc::poll(fds.as_mut_ptr(), 1, left.as_millis() as i32 + 1) };
            // SAFETY: recv writes at most `line.len()` bytes into `line`.
            let got = unsafe {
                libc::recv(self.0.as_raw_fd(), line.as_mut_ptr().cast(), most, libc::MSG_PEEK | libc::MSG_DONTWAIT)
            };
            match usize::try_from(got) {
                Ok(0) => return None,
                Ok(got) => {
                    if let Some(end) = line[..got].iter().position(|byte| *byte == b'\n') {
                        line.truncate(end + 1);
                        return Some(line);
                    }
                    if got == most {
                        return None;
                    }
                    // Part of a line: the poll would return at once for it.
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => match io::Error::last_os_error().kind() {
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => (),
                    _ => return None,
                },
            }
        }
    }
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(|stream| Self(stream, self.1))
    }
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_read_timeout(timeout)
    }
    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_write_timeout(timeout)
    }
    pub fn shutdown(&self) -> io::Result<()> {
        self.0.shutdown(Shutdown::Both)
    }
    /// Blocks until the other end hangs up or the stream fails (true), or until `wake` is woken (false). It asks
    /// only for hangups, never for bytes, so it takes nothing from the stream's reader.
    pub fn wait_hangup(&self, wake: &HangupWake) -> bool {
        let hangup = libc::POLLRDHUP | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL;
        let mut fds = [
            libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLRDHUP, revents: 0 },
            libc::pollfd { fd: wake.0.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        loop {
            // SAFETY: `fds` is a valid array of two pollfd entries whose fds stay open for the call.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return true;
            }
            if fds[0].revents & hangup != 0 {
                return true;
            }
            if fds[1].revents != 0 {
                return false;
            }
        }
    }
}
/// How much later than its time limit a write must end to show that the process was frozen meanwhile.
const FROZEN_LATE: Duration = Duration::from_millis(100);
/// Wakes a thread blocked in [`LocalStream::wait_hangup`]: an eventfd, so a wake before the wait is not lost.
pub struct HangupWake(OwnedFd);
impl HangupWake {
    pub fn new() -> io::Result<Self> {
        // SAFETY: eventfd takes no pointers; a negative result is an error, anything else a new fd we own.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened and is owned by nothing else.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }
    /// Wakes the waiter, now or at its next wait.
    pub fn wake(&self) {
        let one: u64 = 1;
        // SAFETY: writes 8 bytes from a live u64 to an eventfd we own. A full counter only means it is woken already.
        let _ = unsafe { libc::write(self.0.as_raw_fd(), (&raw const one).cast(), 8) };
    }
}
impl Read for LocalStream {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b)
    }
}
impl Write for LocalStream {
    /// A write whose time ran out while the process was frozen (the computer slept) is tried again: the other end had
    /// no time to read either.
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        loop {
            let begun = Instant::now();
            match self.0.write(b) {
                Err(error)
                    if error.kind() == io::ErrorKind::WouldBlock
                        && matches!(self.0.write_timeout(), Ok(Some(limit)) if begun.elapsed() > limit + FROZEN_LATE) => {}
                done => return done,
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

pub(crate) enum Control {
    Input(Vec<u8>),
    Resize(usize, usize),
    /// Hand the terminal back for a server update ([`Process::release`]).
    Release(SyncSender<Released>),
}
/// What has a terminal: its foreground group, and what was read about it.
#[derive(Clone, Debug)]
pub struct Front {
    group: i32,
    /// The group's leader, as [`Process::foreground_leader`] gives it.
    pub leader: Option<(u32, u64)>,
    /// The program the terminal was opened for, when that is no shell and has the terminal itself.
    pub own: Option<Foreground>,
}

/// How long [`Process::front`] gives an answer again while the same group has the terminal.
const FRONT_KEPT: Duration = Duration::from_secs(5);

/// The program that has a terminal, by the names an agent list can match, and its first arguments.
#[derive(Clone, Debug)]
pub(crate) struct ForegroundCommand {
    pub names: Vec<String>,
    pub argv: Vec<String>,
}

/// How long a look at a terminal is told again what the last one found: that the shell itself has it, and the folder.
const LOOK_KEPT: Duration = Duration::from_secs(1);

pub(crate) struct Process {
    pub tx: SyncSender<Control>,
    wake: UnixStream,
    pid: u32,
    identity: Option<ProcessIdentity>,
    master: File,
    slave_device: Option<u64>,
    queued: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    join: Mutex<Option<thread::JoinHandle<()>>>,
    /// Who had the terminal when it was last looked up: see [`Process::front`].
    front: Mutex<Option<(Instant, Front)>>,
    /// When the shell itself was last found to have the terminal: see [`Process::foreground_command`].
    shell_seen: Mutex<Option<Instant>>,
    /// The folder last found, when, and for which foreground group: see [`Process::looked_cwd`].
    folder: Mutex<Option<(Instant, i32, Option<String>)>>,
}
impl Process {
    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }

    /// The program waiting for this terminal's input, for the window's command input: how it waits, its name
    /// (`/proc/<pid>/comm` of the process whose task is blocked on the slave, so a `sudo` run from inside python is
    /// `sudo`), whether it was started with a script or code to run (any argument that is not an option: `node
    /// agent.js`, `python3 -c ...`), and the terminal's line discipline (ICANON, ECHO) from the master. The planted
    /// fault `repl-reader-unchecked` names the foreground group's leader instead of the blocked process.
    /// `hint` (the process found waiting last time) is looked at before the pane's other processes. Also returns how
    /// it waits and its process ID, the hint for the next call.
    pub(crate) fn line_reader_after(&self, hint: Option<i32>) -> (Option<LineReader>, Option<(InputWait, i32)>) {
        let Some((wait, pid)) = self.waiting_reader(hint) else { return (None, None); };
        (self.describe_reader(wait, pid), Some((wait, pid)))
    }

    /// The reader's name, whether it runs a script, and the terminal's line discipline as it is now.
    pub(crate) fn describe_reader(&self, wait: InputWait, pid: i32) -> Option<LineReader> {
        let mut termios: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: tcgetattr writes only into the termios we own; on a pty master Linux reports the slave's settings.
        if unsafe { libc::tcgetattr(self.master.as_raw_fd(), &mut termios) } != 0 {
            return None;
        }
        let pid = if crate::faults::planted("repl-reader-unchecked") {
            // SAFETY: tcgetpgrp only reads the terminal's foreground group.
            unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) }
        } else {
            pid
        };
        let comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim_end().to_owned();
        let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        // The value of an option that takes one (bash's --rcfile, python's -W, node's -r) is no script.
        const TAKES_VALUE: &[&[u8]] = &[b"--rcfile", b"--init-file", b"-W", b"-X", b"-r", b"--require"];
        let mut value_next = false;
        let script = cmdline.split(|byte| *byte == 0).skip(1).any(|arg| {
            let is_value = std::mem::replace(&mut value_next, TAKES_VALUE.contains(&arg));
            !is_value && !arg.is_empty() && !arg.starts_with(b"-")
        });
        Some(LineReader {
            wait,
            program: comm,
            script,
            canonical: termios.c_lflag & libc::ICANON != 0,
            echo: termios.c_lflag & libc::ECHO != 0,
        })
    }

    /// Whether the pane's own shell edits a command line now: it has the terminal, it is a shell that runs no script,
    /// and the terminal is not in line mode. A shell sets that while its prompt shows and takes it back for each
    /// command, its own built-in ones too, so a prompt mark that a program printed does not pass for the shell's.
    pub(crate) fn shell_edits_line(&self) -> bool {
        let Some(shell) = self.identity else { return false };
        self.foreground_group() == shell.pid
            && process_identity(shell.pid).ok() == Some(shell)
            && self.describe_reader(InputWait::Read, shell.pid).is_some_and(|reader| {
                matches!(reader.program.as_str(), "bash" | "zsh" | "fish") && !reader.script && !reader.canonical
            })
    }

    /// The terminal's foreground process group, or 0 when the terminal cannot say (one ioctl, no /proc reads).
    pub(crate) fn foreground_group(&self) -> i32 {
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) }.max(0)
    }

    /// How the program waiting for input waits, and its process ID. Evidence only: the caller also applies its
    /// output-quiet interval. A sleeping read, or an event-loop wait watching for input, must target this PTY's
    /// slave, in its foreground group and original session. Missing procfs access is not input evidence.
    fn waiting_reader(&self, hint: Option<i32>) -> Option<(InputWait, i32)> {
        let root = self.identity?;
        let device = self.slave_device?;
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        let foreground = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if foreground < 1 {
            return None;
        }
        let blocked = |identity:ProcessIdentity| {
            if identity.session!=root.pid || identity.group!=foreground {return None;}
            let Ok(tasks)=fs::read_dir(format!("/proc/{}/task",identity.pid)) else{return None;};
            for task in tasks.take(4096).flatten(){
                if let Some(wait)=blocked_on_slave(&task.path(),device)
                    && process_identity(identity.pid).ok()==Some(identity)
                    && unsafe{libc::tcgetpgrp(self.master.as_raw_fd())}==foreground {return Some((wait, identity.pid));}
            }
            None
        };
        // The foreground group leader is the common shell/read case. Validate
        // the same identity, slave and foreground evidence as the full scan.
        if let Some(wait)=process_identity(foreground).ok().and_then(&blocked){return Some(wait);}
        // The process found waiting last time, which usually still is (a program run from a REPL in its group).
        if let Some(pid)=hint.filter(|pid|*pid!=foreground && !crate::faults::proc_walk())
            && let Some(wait)=process_identity(pid).ok().and_then(&blocked){return Some(wait);}
        // Only the pane's own processes can be in its session: the session leader's descendants. Walking them reads a
        // few files per process in the pane instead of every process on the machine. A kernel without the children
        // lists falls back to the scan below.
        if !crate::faults::proc_walk() && let Some(pids) = descendants(root.pid) {
            for pid in pids {
                if pid == foreground { continue; }
                let Ok(identity) = process_identity(pid) else { continue; };
                if let Some(wait)=blocked(identity){return Some(wait);}
            }
            return None;
        }
        let entries = fs::read_dir("/proc").ok()?;
        for entry in entries.take(65_536).flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<i32>().ok())
            else {
                continue;
            };
            let Ok(identity) = process_identity(pid) else {
                continue;
            };
            if let Some(wait)=blocked(identity){return Some(wait);}
        }
        None
    }

    /// Read live kernel state, never the directory supplied at spawn time.
    pub fn cwd(&self) -> Option<String> {
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        let shell = self.identity?;
        {
            let tty = &self.master;
            let group = unsafe { libc::tcgetpgrp(tty.as_raw_fd()) };
            if group > 1
                && let Ok(identity) = process_identity(group)
                && identity.group == group && identity.session == shell.session
                && identity.start >= shell.start
                && let Some(cwd) = identity_cwd(identity)
                && unsafe { libc::tcgetpgrp(tty.as_raw_fd()) } == group
                && process_identity(group).ok() == Some(identity)
            {
                return Some(cwd);
            }
        }
        identity_cwd(shell)
    }

    /// Current shell directory, not the foreground program's directory.
    /// Fail closed if spawn-time identity was unavailable or the PID changed.
    pub fn current_cwd(&self) -> io::Result<PathBuf> {
        let shell = self.identity
            .ok_or_else(|| io::Error::other("shell identity unavailable"))?;
        let verify = || -> io::Result<()> {
            let current = process_identity(shell.pid)?;
            if current.start != shell.start {
                return Err(io::Error::other("shell process identity changed"));
            }
            Ok(())
        };
        verify()?;
        let cwd = fs::read_link(format!("/proc/{}/cwd", shell.pid))?;
        verify()?;
        Ok(cwd)
    }

    /// The innermost process of the terminal's foreground group: from the group leader down through its youngest
    /// child in the same group and session, so `sh -c 'a; b'` gives `a` while it runs and then `b`. Its pid and start
    /// time tell one run of a program from the next; its names are what an agent list can match (a script run
    /// through an interpreter is named by its own file). None while no group of this terminal's session has it.
    pub fn foreground(&self) -> Option<Foreground> {
        let root = self.identity?;
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if group <= 1 {
            return None;
        }
        let mut current = process_identity(group).ok()?;
        if current.group != group || current.session != root.session || current.start < root.start {
            return None;
        }
        for _ in 0..64 {
            let children = fs::read_to_string(format!("/proc/{0}/task/{0}/children", current.pid)).unwrap_or_default();
            // Only a child whose input is this terminal counts: a helper the program runs with its input elsewhere
            // (a hook, a pipe) is not what the terminal shows.
            let on_terminal = |pid: i32| {
                use std::os::unix::fs::MetadataExt;
                self.slave_device.is_some_and(|device| {
                    fs::metadata(format!("/proc/{pid}/fd/0")).is_ok_and(|input| input.rdev() == device)
                })
            };
            let youngest = children
                .split_whitespace()
                .filter_map(|pid| pid.parse::<i32>().ok())
                .filter_map(|pid| process_identity(pid).ok())
                .filter(|child| child.group == group && child.session == root.session && on_terminal(child.pid))
                .max_by_key(|child| child.start);
            match youngest {
                Some(child) => current = child,
                None => break,
            }
        }
        let comm = fs::read_to_string(format!("/proc/{}/comm", current.pid)).ok()?.trim_end().to_owned();
        let cmdline = fs::read(format!("/proc/{}/cmdline", current.pid)).unwrap_or_default();
        let base = |arg: &[u8]| {
            let text = String::from_utf8_lossy(arg);
            Path::new(text.as_ref()).file_name().map(|name| name.to_string_lossy().into_owned())
        };
        let mut args = cmdline.split(|byte| *byte == 0).filter(|arg| !arg.is_empty());
        let mut names = vec![comm];
        names.extend(args.next().and_then(base));
        names.extend(args.find(|arg| !arg.starts_with(b"-")).and_then(base));
        names.retain(|name| !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control));
        names.dedup();
        // The group must still have the terminal: a program that ended meanwhile names nobody.
        // SAFETY: as above.
        (process_identity(current.pid).ok() == Some(current) && unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) } == group)
            .then_some(Foreground { pid: current.pid, start: current.start, names })
    }

    /// The innermost process of the terminal's foreground group, then its parents up to the group's leader, as pids and
    /// start times. Empty when the group changed meanwhile.
    pub fn foreground_chain(&self) -> Vec<(u32, u64)> {
        let found = self.foreground().and_then(|found| process_identity(found.pid).ok());
        found.map(|found| up_to_leader(found, &|pid| process_identity(pid).ok())).unwrap_or_default()
    }

    /// The program the terminal was opened for, when that is no shell and has the terminal itself: its pid, start time
    /// and names (as [`Process::foreground`] gives them).
    pub fn own_program(&self) -> Option<Foreground> {
        const SHELLS: [&str; 12] =
            ["sh", "bash", "dash", "ash", "zsh", "fish", "ksh", "mksh", "csh", "tcsh", "nu", "elvish"];
        let root = self.identity?;
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        if unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) } != root.pid {
            return None;
        }
        let found = self.foreground().filter(|found| found.pid == root.pid)?;
        let users = std::env::var("SHELL").unwrap_or_default();
        let users = users.rsplit('/').next().unwrap_or_default();
        let is_shell = |name: &String| {
            let name = name.trim_start_matches('-');
            SHELLS.contains(&name) || name == users
        };
        (!found.names.iter().any(is_shell)).then_some(found)
    }

    /// Process `pid` when it is one of this terminal's session and of this user.
    pub fn member(&self, pid: u32) -> Option<crate::program_resume::Process> {
        let found = process_identity(i32::try_from(pid).ok()?).ok()?;
        (found.session == self.identity?.session && process_is_ours(pid))
            .then(|| crate::program_resume::Process { start: found.start, folder: identity_cwd(found) })
    }

    /// Who has the terminal. Looked up anew when another group has it, every few seconds, and with `fresh`; otherwise
    /// the last answer, which costs no file, since every pane is looked at a few times a second. It can name a leader
    /// that has just ended while the rest of its pipeline goes on, so a save asks for a fresh one.
    pub fn front(&self, fresh: bool) -> Front {
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        let mut last = self.front.lock().unwrap();
        if let Some((at, front)) = last.as_ref()
            && !fresh
            && front.group == group
            && at.elapsed() < FRONT_KEPT
        {
            return front.clone();
        }
        let front = Front { group, leader: self.foreground_leader(), own: self.own_program() };
        *last = Some((Instant::now(), front.clone()));
        front
    }

    /// The leader of the terminal's foreground group, as its pid and start time: one for the whole run of a script,
    /// whatever step it is at. None while the shell itself has it, or no group of this terminal's session.
    pub fn foreground_leader(&self) -> Option<(u32, u64)> {
        let root = self.identity?;
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if group == root.pid {
            return None;
        }
        let leader = process_identity(group).ok()?;
        (leader.group == group && leader.session == root.session && leader.start >= root.start)
            .then_some((u32::try_from(leader.pid).ok()?, leader.start))
    }

    /// Invocation name of the foreground group leader, not the resolved binary
    /// symlink (for example, sh may execute the bash binary).
    pub fn foreground_program(&self) -> io::Result<String> {
        let root=self.identity.ok_or_else(||io::Error::other("process identity unavailable"))?;
        let group=unsafe{libc::tcgetpgrp(self.master.as_raw_fd())};
        if group<=1{return Err(io::Error::other("foreground process unavailable"));}
        let identity=process_identity(group)?;
        if identity.group!=group || identity.session!=root.session || identity.start<root.start{return Err(io::Error::other("foreground process changed"));}
        let file=File::open(format!("/proc/{group}/cmdline"))?;
        let mut first=Vec::new();
        std::io::BufRead::read_until(&mut std::io::BufReader::new(file.take(4096)),0,&mut first)?;
        if first.pop()!=Some(0){return Err(io::Error::other("foreground program unavailable"));}
        let argument=std::str::from_utf8(&first).map_err(|_|io::Error::other("foreground program is not UTF-8"))?;
        let name=Path::new(argument).file_name().and_then(OsStr::to_str).unwrap_or("").trim_start_matches('-');
        if name.is_empty() || name.len()>256 || name.chars().any(char::is_control){return Err(io::Error::other("foreground program unavailable"));}
        if process_identity(group)?!=identity || unsafe{libc::tcgetpgrp(self.master.as_raw_fd())}!=group{return Err(io::Error::other("foreground process changed"));}
        Ok(name.into())
    }

    /// Whether the pane was started with process `pid` that started at `start`.
    pub(crate) fn started_with(&self, pid: i32, start: u64) -> bool {
        self.identity.is_some_and(|program| (program.pid, program.start) == (pid, start))
    }

    /// Every process in this terminal's session besides its shell, read live from /proc: what the window must
    /// weigh before it closes the pane. A process is listed with the name the kernel gives it (`comm`, the file it
    /// was started from, not the argv[0] it was told), its arguments, its state, whether it is in the terminal's
    /// foreground group and how long it has run. Zombies are left out. A process that left the session (`setsid`)
    /// is not the pane's any more and is not listed.
    pub fn session_members(&self) -> io::Result<Vec<SessionMember>> {
        let shell = self.identity.ok_or_else(|| io::Error::other("shell identity unavailable"))?;
        let verify = || -> io::Result<()> {
            if process_identity(shell.pid)?.start != shell.start {
                return Err(io::Error::other("shell process identity changed"));
            }
            Ok(())
        };
        verify()?;
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        let foreground = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        // SAFETY: sysconf has no preconditions.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        let uptime = fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|text| text.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()))
            .unwrap_or(0.0);
        let mut members = Vec::new();
        for pid in session_candidates(shell)? {
            if pid == shell.pid {
                continue;
            }
            let Ok(text) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
                continue;
            };
            let Some((_, tail)) = text.rsplit_once(')') else {
                continue;
            };
            let fields: Vec<&str> = tail.split_whitespace().collect();
            // state, ppid, pgrp, session, tty_nr, tpgid, ..., starttime is field 22 of the whole line.
            let (Some(state), Some(group), Some(session), Some(start)) = (
                fields.first().and_then(|s| s.chars().next()),
                fields.get(2).and_then(|n| n.parse::<i32>().ok()),
                fields.get(3).and_then(|n| n.parse::<i32>().ok()),
                fields.get(19).and_then(|n| n.parse::<f64>().ok()),
            ) else {
                continue;
            };
            if session != shell.session || matches!(state, 'Z' | 'X') {
                continue;
            }
            let name = fs::read_to_string(format!("/proc/{pid}/comm")).map(|n| n.trim_end().to_owned()).unwrap_or_default();
            members.push(SessionMember {
                pid,
                name,
                argv: shown_arguments(pid),
                state,
                foreground: group == foreground,
                seconds: (uptime - start / ticks).max(0.0) as u64,
            });
        }
        verify()?;
        members.sort_by_key(|member| member.pid);
        Ok(members)
    }

    /// The program of the terminal's foreground group ([`Process::foreground`]), with its arguments as
    /// [`Process::session_members`] gives them; None when it is the shell itself. It reads a few files, where the
    /// session's members take some for every thread of this server. The restore asks for each pane several times a
    /// second, so "the shell itself" is said again for a moment while the shell's group has the terminal, except with
    /// `fresh`. A program is always looked up: it can end while the rest of its pipeline goes on in the same group, and
    /// one that ended must not be named.
    pub(crate) fn foreground_command(&self, fresh: bool) -> Option<ForegroundCommand> {
        if crate::faults::planted("restore-walks-sessions") {
            let foreground = self.foreground()?;
            let member = self.session_members().ok()?.into_iter().find(|member| member.pid == foreground.pid)?;
            return Some(ForegroundCommand { names: foreground.names, argv: member.argv });
        }
        let shell = self.identity?.pid;
        let shells = self.foreground_group() == shell;
        let mut seen = self.shell_seen.lock().unwrap();
        if shells && !fresh && seen.is_some_and(|at| at.elapsed() < LOOK_KEPT) {
            return None;
        }
        let command = self
            .foreground()
            .filter(|foreground| foreground.pid != shell)
            .map(|foreground| ForegroundCommand { argv: shown_arguments(foreground.pid), names: foreground.names });
        *seen = (shells && command.is_none()).then(Instant::now);
        command
    }

    /// The folder as [`Process::cwd`] finds it, given again for a moment while the same group has the terminal, except
    /// with `fresh`.
    pub(crate) fn looked_cwd(&self, fresh: bool) -> Option<String> {
        let group = self.foreground_group();
        let mut last = self.folder.lock().unwrap();
        if let Some((at, of, folder)) = last.as_ref()
            && !fresh
            && *of == group
            && at.elapsed() < LOOK_KEPT
        {
            return folder.clone();
        }
        let folder = self.cwd();
        *last = Some((Instant::now(), group, folder.clone()));
        folder
    }

    pub fn current_exe(&self) -> io::Result<PathBuf> {
        let shell = self.identity.ok_or_else(|| io::Error::other("shell identity unavailable"))?;
        let verify = || -> io::Result<()> {
            if process_identity(shell.pid)?.start != shell.start { return Err(io::Error::other("shell process identity changed")); }
            Ok(())
        };
        verify()?;
        let exe = fs::read_link(format!("/proc/{}/exe", shell.pid))?;
        verify()?;
        Ok(exe)
    }

    pub fn input(&self, bytes: Vec<u8>) -> io::Result<()> {
        let n = bytes.len();
        self.queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, |q| {
                q.checked_add(n).filter(|v| *v <= 1024 * 1024)
            })
            .map_err(|_| io::Error::other("PTY input exceeds 1 MiB queued"))?;
        if self.tx.try_send(Control::Input(bytes)).is_err() {
            self.queued.fetch_sub(n, Ordering::AcqRel);
            return Err(io::Error::other("PTY input queue unavailable"));
        }
        self.wake_control();
        Ok(())
    }
    /// Asks the pane's thread to hand its terminal back for a server update and waits for it. None when the thread
    /// had already finished (the program ended and its output was read to the end): there is nothing to carry.
    pub(crate) fn release(self) -> Option<Released> {
        let (reply, answer) = mpsc::sync_channel(1);
        let mut request = Control::Release(reply);
        // Input queued before the update goes first; the thread drains the queue on every turn.
        loop {
            match self.tx.try_send(request) {
                Ok(()) => break,
                Err(mpsc::TrySendError::Full(back)) => {
                    request = back;
                    self.wake_control();
                    thread::sleep(Duration::from_millis(1));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => return None,
            }
        }
        self.wake_control();
        let released = answer.recv().ok();
        if let Some(join) = self.join.lock().unwrap().take() {
            let _ = join.join();
        }
        released
    }

    pub fn wake_control(&self) {
        loop {
            match (&self.wake).write(&[1]) {
                Err(error) if error.kind()==io::ErrorKind::Interrupted=>continue,
                // WouldBlock means a previous wake byte is still pending.
                _=>break,
            }
        }
    }
    /// Asks the pane's thread to end its program, without waiting for it: a shutdown asks every pane first and then
    /// waits for them all, so the server takes as long as its slowest pane, not the sum of them.
    pub fn begin_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.wake_control();
    }
    pub fn stop(&self) {
        self.begin_stop();
        if let Some(j) = self.join.lock().unwrap().take() {
            let _ = j.join();
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}
fn size(rows: usize, cols: usize) -> WindowSize {
    WindowSize {
        num_lines: rows as u16,
        num_cols: cols as u16,
        cell_width: 16,
        cell_height: 32,
    }
}
/// The planted fault `stop-kills-detached`: every child of the server outside its own session gets SIGKILL, the
/// processes the server adopted (it is a child subreaper) after the user detached them from a pane included. A real
/// stop leaves those alone: the user started them in a session of their own.
pub(crate) fn kill_detached_children() {
    let Ok(own) = process_identity(std::process::id() as i32) else { return };
    let Ok(tasks) = fs::read_dir("/proc/self/task") else { return };
    for task in tasks.flatten() {
        let children = fs::read_to_string(task.path().join("children")).unwrap_or_default();
        for child in children.split_whitespace().filter_map(|pid| pid.parse::<i32>().ok()) {
            if process_identity(child).is_ok_and(|identity| identity.session != own.session) {
                unsafe { libc::kill(child, libc::SIGKILL) };
            }
        }
    }
}
/// Whether the process group `pgid` still has a member (one this server may signal or not).
fn group_alive(pgid: i32) -> bool {
    pgid > 1 && (unsafe { libc::kill(-pgid, 0) } == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}
fn group_signal(pid: i32, signal: i32) {
    // tty::new calls setsid; child PID is the session's original PGID.
    if pid > 1 {
        unsafe {
            libc::kill(-pid, signal);
        }
    }
}
/// Tells fish that the terminal reflows wrapped lines itself on a resize.
///
/// fish decides this from the terminal's XTVERSION answer or `$TERM`, and with neither naming a reflowing
/// terminal it repaints its prompt on every SIGWINCH. That repaint moves the cursor by the rows fish expects,
/// which no longer match the rows the grid holds once it has reflowed, so each width change left a broken copy
/// of the prompt behind. A value the user already set wins.
fn reflow_env() -> Option<(String, String)> {
    std::env::var_os("fish_handle_reflow")
        .is_none()
        .then(|| ("fish_handle_reflow".into(), "0".into()))
}

/// Tells programs that read it (pi and its agents) that the pane draws Kitty graphics. A value the user already set
/// wins; the planted fault `pi-protocol-overwritten` replaces it.
fn image_protocol_env() -> Option<(String, String)> {
    (std::env::var_os("PI_IMAGE_PROTOCOL").is_none() || crate::faults::planted("pi-protocol-overwritten"))
        .then(|| ("PI_IMAGE_PROTOCOL".into(), "kitty".into()))
}

/// Where an adopted pane's thread starts: how far the pane's previous thread had got.
#[derive(Default)]
pub(crate) struct Resume {
    /// The terminal's output had ended.
    pub eof: bool,
    /// The program's exit status was read (it is reaped; there is nothing left to wait for).
    pub status: bool,
    /// Typed input not yet written to the terminal.
    pub pending: Vec<u8>,
}

/// A terminal handed back by its pane's thread for a server update ([`Process::release`]).
pub(crate) struct Released {
    pub master: OwnedFd,
    pub pid: u32,
    pub pending: Vec<u8>,
    pub eof: bool,
    pub status: bool,
}

/// A pane's thread: writes typed input, reads output into the command and the tab, notices the program's end and
/// stops it when asked. It owns the PTY until the pane is done or, for a server update, hands it back.
#[allow(clippy::too_many_arguments)]
fn run_pane(
    mut pty: tty::Pty,
    pid: i32,
    child_event: Option<OwnedFd>,
    mut wake_reader: UnixStream,
    rx: Receiver<Control>,
    stopping: Arc<AtomicBool>,
    pending_count: Arc<AtomicUsize>,
    command: Arc<super::super::Command>,
    tab: Arc<super::super::Tab>,
    resume: Resume,
) {
    let Resume { mut eof, mut status, pending } = resume;
    let mut pending = std::collections::VecDeque::<u8>::from(pending);
    let mut deadline = None;
    let mut killed = false;
    let mut foreground = None;
    let mut buffer = [0u8; 16384];
    // The gates' fixed piece size for output (BOLTTY_GATE_FEED_CHUNK), and the bytes held for the next piece.
    let chunk = crate::parse_count::feed_chunk();
    let mut carry = Vec::new();
    loop {
        if stopping.load(Ordering::Acquire) && deadline.is_none() {
            let pgid = unsafe { libc::tcgetpgrp(pty.file().as_raw_fd()) };
            if pgid > 1 && pgid != unsafe { libc::getpgrp() } {
                foreground = Some(pgid);
            }
            if let Some(fg) = foreground {
                group_signal(fg, libc::SIGHUP);
            }
            group_signal(pid, libc::SIGHUP);
            deadline = Some(Instant::now() + Duration::from_millis(200));
        }
        if let Some(d) = deadline
            && Instant::now() >= d
            && !killed
        {
            if let Some(fg) = foreground {
                group_signal(fg, libc::SIGKILL);
            }
            group_signal(pid, libc::SIGKILL);
            killed = true;
        }
        for _ in 0..64 {
            match rx.try_recv() {
                Ok(Control::Input(bytes)) => {
                    pending.extend(bytes);
                }
                Ok(Control::Resize(r, c)) => pty.on_resize(size(r, c)),
                Ok(Control::Release(reply)) => {
                    // A server update: hand the terminal back as it stands, without a signal or a wait, and end
                    // this thread without finishing the command (the new build goes on with it).
                    let (master, pid) = pty.release();
                    let _ = reply.send(Released { master, pid, pending: pending.into(), eof, status });
                    return;
                }
                Err(_) => break,
            }
        }
        if !pending.is_empty() {
            let (a, _) = pending.as_slices();
            match pty.writer().write(a) {
                Ok(n) => {
                    pending.drain(..n);
                    pending_count.fetch_sub(n, Ordering::AcqRel);
                }
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    pending_count.fetch_sub(pending.len(), Ordering::AcqRel);
                    pending.clear();
                }
            }
        }
        if !eof {
            let mut paused = false;
            for _ in 0..16 {
                match pty.reader().read(&mut buffer) {
                    Ok(0) => {
                        eof = true;
                        break;
                    }
                    Ok(n) => match chunk {
                        // The gates' fixed piece size: whole pieces now, the rest when the program pauses.
                        Some(size) => {
                            carry.extend_from_slice(&buffer[..n]);
                            let whole = carry.len() - carry.len() % size;
                            for piece in carry[..whole].chunks(size) {
                                command.append(piece);
                                tab.feed(&command.id, piece);
                            }
                            carry.drain(..whole);
                        },
                        None => {
                            command.append(&buffer[..n]);
                            tab.feed(&command.id, &buffer[..n]);
                        },
                    },
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        paused = true;
                        break;
                    },
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.raw_os_error() == Some(libc::EIO) => {
                        eof = true;
                        break;
                    }
                    Err(e) => {
                        command.failed(format!("PTY read failed: {e}"));
                        eof = true;
                        break;
                    }
                }
            }
            if (paused || eof) && !carry.is_empty() {
                let piece = std::mem::take(&mut carry);
                command.append(&piece);
                tab.feed(&command.id, &piece);
            }
        }
        if !status {
            if let Some(ChildEvent::Exited(Some(s))) = pty.next_child_event() {
                command.exited(s.code(), s.signal());
                status = true;
            }
            // Exited(None) is also emitted for an unrelated child's SIGCHLD.
            // Poll as a fallback: a consumed/missed notification must not lose status.
            if !status {
                let mut raw = 0;
                let got = unsafe { libc::waitpid(pid, &mut raw, libc::WNOHANG) };
                if got == pid {
                    let s = std::process::ExitStatus::from_raw(raw);
                    command.exited(s.code(), s.signal());
                    status = true;
                } else if got < 0
                    && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
                {
                    command.failed("child status unavailable".into());
                    command.exited(None, None);
                    status = true;
                }
            }
        }
        if eof && status && (deadline.is_none() || killed) {
            break;
        }
        // Being stopped, a pane whose program has ended, whose terminal nothing holds any more and whose groups
        // have no member left is done before the SIGKILL step: closing a tab with an idle shell is immediate. A
        // group with a member left still gets its SIGKILL. The planted fault `close-waits-deadline` always waits.
        if eof
            && status
            && deadline.is_some()
            && !killed
            && !group_alive(pid)
            && !foreground.is_some_and(group_alive)
            && !crate::faults::close_waits_deadline()
        {
            break;
        }
        // During forced shutdown never wait indefinitely for an unrelated slave holder.
        if killed
            && deadline.is_some_and(|d| Instant::now() > d + Duration::from_millis(500))
            && status
        {
            if !eof {
                command.failed("PTY forcibly closed before EOF".into());
            }
            break;
        }
        // A synchronized update whose end does not come shows when its time is up.
        let mut held=tab.held_until();
        if held.is_some_and(|until|Instant::now()>=until) {
            tab.release_held_output();
            held=None;
        }
        // A large output is told when its rest does not follow soon.
        let mut untold=tab.untold_until().filter(|_|!crate::faults::planted("piece-waits-without-end"));
        if untold.is_some_and(|until|Instant::now()>=until) {
            tab.tell_window();
            untold=None;
        }
        let now=Instant::now();
        let stop_deadline=deadline.map(|d|if killed{d+Duration::from_millis(500)}else{d}).filter(|d|*d>now);
        let child_deadline=(child_event.is_none() && !status).then_some(now+Duration::from_secs(1));
        let timeout=stop_deadline.into_iter().chain(child_deadline).chain(held).chain(untold).min()
            .map(|d|d.saturating_duration_since(now).as_millis().saturating_add(1).min(i32::MAX as u128) as i32).unwrap_or(-1);
        let mut fds=[
            libc::pollfd{fd:if eof{-1}else{pty.file().as_raw_fd()},events:libc::POLLIN|if pending.is_empty(){0}else{libc::POLLOUT},revents:0},
            libc::pollfd{fd:wake_reader.as_raw_fd(),events:libc::POLLIN,revents:0},
            libc::pollfd{fd:if status{-1}else{child_event.as_ref().map_or(-1,AsRawFd::as_raw_fd)},events:libc::POLLIN,revents:0},
        ];
        let ready=unsafe{libc::poll(fds.as_mut_ptr(),fds.len() as libc::nfds_t,timeout)};
        if ready<0 && io::Error::last_os_error().kind()!=io::ErrorKind::Interrupted {
            command.failed("PTY event wait failed".into());stopping.store(true,Ordering::Release);
            thread::sleep(Duration::from_millis(1));
        }
        if fds[1].revents!=0 {
            let mut bytes=[0;64];
            while matches!(wake_reader.read(&mut bytes),Ok(n) if n>0){}
        }
    }
    tab.eof(&command.id);
    tab.command_drained(&command);
    // Retain Pty until its child has been reaped by next_child_event. Its Drop
    // calls Child::wait; dropping it earlier would block and discard status.
    drop(pty);
}

pub(crate) fn spawn(
    argv: &[String],
    cwd: &Path,
    rows: usize,
    cols: usize,
    extra_env: &[(String, String)],
    command: Arc<super::super::Command>,
    tab: Arc<super::super::Tab>,
) -> io::Result<Process> {
    let options = tty::Options {
        shell: Some(tty::Shell::new(argv[0].clone(), argv[1..].to_vec())),
        working_directory: Some(cwd.into()),
        drain_on_exit: true,
        env: [
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
        ]
        .into_iter()
        .chain(reflow_env())
        .chain(image_protocol_env())
        .chain(extra_env.iter().cloned())
        .collect(),
        open_files_limit: original_open_files(),
    };
    // Reserve registry space before creating any child. Never discard roots:
    // descendants can outlive both their shell and its terminal tab.
    let mut roots = pty_roots()
        .write()
        .map_err(|_| io::Error::other("PTY registry unavailable"))?;
    if roots.len() >= MAX_PTY_ROOTS {
        return Err(io::Error::other("PTY ancestry registry full"));
    }
    let (wake_reader,wake)=UnixStream::pair()?;
    wake_reader.set_nonblocking(true)?;wake.set_nonblocking(true)?;
    let pty = tty::new(&options, size(rows, cols), 0)?;
    let pid = pty.pid() as i32;
    // pidfd wakes on child exit even when a descendant still holds the slave.
    // Older kernels retain a one-second child-status deadline, not a busy loop.
    let child_fd=unsafe{libc::syscall(libc::SYS_pidfd_open,pid,0)};
    let child_event=(child_fd>=0).then(||unsafe{OwnedFd::from_raw_fd(child_fd as i32)});
    let identity = process_identity(pid).ok();
    let master = pty.file().try_clone()?;
    let mut slave_number: libc::c_uint = 0;
    let slave_device =
        if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCGPTN, &mut slave_number) } == 0 {
            fs::metadata(format!("/dev/pts/{slave_number}"))
                .ok()
                .map(|m| m.rdev())
        } else {
            None
        };
    // tty::from_fd completes setsid before spawn returns, so PGID and SID
    // are known even if a very short-lived child already exited.
    roots.push(PtyRoot {
        pid,
        start: identity.map(|p| p.start),
    });
    drop(roots);
    let (tx, rx) = mpsc::sync_channel(64);
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let queued = Arc::new(AtomicUsize::new(0));
    let pending_count = queued.clone();
    let join = thread::spawn(move || {
        run_pane(pty, pid, child_event, wake_reader, rx, stopping, pending_count, command, tab, Resume::default())
    });
    Ok(Process {
        front: Mutex::new(None),
        shell_seen: Mutex::new(None),
        folder: Mutex::new(None),
        tx,
        wake,
        pid: pid as u32,
        identity,
        master,
        slave_device,
        queued,
        stop,
        join: Mutex::new(Some(join)),
    })
}

/// Takes over a pane whose terminal a previous build of this process handed back before replacing itself with
/// this one ([`Process::release`]): the program is still this process's child, so the same thread loop goes on
/// with it where the old one stopped. Nothing is sent to the program.
pub(crate) fn adopt(
    released: Released,
    rows: usize,
    cols: usize,
    command: Arc<super::super::Command>,
    tab: Arc<super::super::Tab>,
) -> io::Result<Process> {
    let Released { master, pid, pending, eof, status } = released;
    let pty = tty::adopt(master, pid)?;
    let pid = pid as i32;
    let child_fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    let child_event = (child_fd >= 0 && !status).then(|| unsafe { OwnedFd::from_raw_fd(child_fd as i32) });
    let identity = process_identity(pid).ok();
    let master = pty.file().try_clone()?;
    let mut slave_number: libc::c_uint = 0;
    let slave_device = if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCGPTN, &mut slave_number) } == 0 {
        fs::metadata(format!("/dev/pts/{slave_number}")).ok().map(|m| m.rdev())
    } else {
        None
    };
    // The window may have resized the pane between the save and now; the size the restored terminal has wins.
    let _ = (rows, cols);
    let (wake_reader, wake) = UnixStream::pair()?;
    wake_reader.set_nonblocking(true)?;
    wake.set_nonblocking(true)?;
    let (tx, rx) = mpsc::sync_channel(64);
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let queued = Arc::new(AtomicUsize::new(pending.len()));
    let pending_count = queued.clone();
    let resume = Resume { eof, status, pending };
    let join = thread::spawn(move || {
        run_pane(pty, pid, child_event, wake_reader, rx, stopping, pending_count, command, tab, resume)
    });
    Ok(Process {
        front: Mutex::new(None),
        shell_seen: Mutex::new(None),
        folder: Mutex::new(None),
        tx,
        wake,
        pid: pid as u32,
        identity,
        master,
        slave_device,
        queued,
        stop,
        join: Mutex::new(Some(join)),
    })
}

/// The pids of every program the server started in a terminal, with their start times: the roots the owner and
/// agent checks trace a caller's ancestry to. A server update carries them, or a program started before it would
/// stop counting as one of the server's.
pub(crate) fn pty_roots_export() -> Vec<(i32, Option<u64>)> {
    pty_roots().read().map(|roots| roots.iter().map(|root| (root.pid, root.start)).collect()).unwrap_or_default()
}

/// Puts back the roots a previous build of this process exported ([`pty_roots_export`]).
pub(crate) fn pty_roots_import(roots: Vec<(i32, Option<u64>)>) -> io::Result<()> {
    if roots.len() > MAX_PTY_ROOTS {
        return Err(io::Error::other("PTY ancestry registry full"));
    }
    let mut held = pty_roots().write().map_err(|_| io::Error::other("PTY registry unavailable"))?;
    *held = roots.into_iter().map(|(pid, start)| PtyRoot { pid, start }).collect();
    Ok(())
}

/// The innermost process of a terminal's foreground group, as [`Process::foreground`] finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreground {
    pub pid: i32,
    /// Its start time in clock ticks after boot: a new run under a reused pid has another.
    pub start: u64,
    /// `/proc/<pid>/comm`, then the base names of its first argument and of its first argument that is not an
    /// option (the script an interpreter runs), without repeats.
    pub names: Vec<String>,
}

/// The program waiting for a terminal's input, as [`Process::line_reader_after`] finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineReader {
    pub wait: InputWait,
    /// Its name, `/proc/<pid>/comm` (node's main thread names itself `node-MainThread`).
    pub program: String,
    /// It was started with something to run: an argument that is not an option.
    pub script: bool,
    /// The terminal's line discipline: lines edited by the kernel (ICANON), typed keys echoed (ECHO).
    pub canonical: bool,
    pub echo: bool,
}

/// How a program sleeps while it waits for the terminal's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputWait {
    /// A read (or splice) of the slave itself, or a poll or select whose set holds the slave for reading (the line
    /// editors wait so: readline in pselect6, fish and Python's REPL in poll): certain evidence.
    Read,
    /// An event-loop wait (epoll) whose set watches the slave for input. Node
    /// programs and Python asyncio wait like this both when idle and between
    /// spinner frames, so the caller asks for a longer quiet interval.
    Poll,
}

/// Require a kernel sleeping state and a read syscall on the actual slave
/// device. In particular, nanosleep, pipe reads and silence do not count, nor a
/// poll or select that does not watch the slave for reading (its descriptor set is
/// read from the waiting task's memory, which needs ptrace access: the server is
/// the ancestor of every program in its panes; a set-user-ID program cannot be read
/// and does not count).
/// `splice` with the slave as its input counts as a read: coreutils `cat` (9.x)
/// waits for terminal input in `splice`, never in `read`. An epoll wait counts
/// as `InputWait::Poll` when the epoll set watches the slave for input.
fn blocked_on_slave(task: &Path, device: u64) -> Option<InputWait> {
    let stat = fs::read_to_string(task.join("stat")).ok()?;
    if stat
        .rsplit_once(')')
        .and_then(|(_, tail)| tail.split_whitespace().next())
        != Some("S")
    {
        return None;
    }
    let syscall = fs::read_to_string(task.join("syscall")).ok()?;
    let fields: Vec<_> = syscall.split_whitespace().collect();
    let number = fields.first().and_then(|s| s.parse::<libc::c_long>().ok())?;
    let hex = |index: usize| {
        fields
            .get(index)
            .and_then(|s| u64::from_str_radix(s.strip_prefix("0x").unwrap_or(s), 16).ok())
    };
    // The first argument is the descriptor in every call counted here but poll's, where it is the address of the
    // pollfd array.
    if number == libc::SYS_poll || number == libc::SYS_ppoll {
        let address = hex(1).filter(|address| *address != 0)?;
        let count = hex(2).filter(|n| *n > 0 && *n <= 64)? as usize;
        let tid = task.file_name()?.to_str()?.parse::<i32>().ok()?;
        let bytes = read_memory(tid, address, count * 8)?;
        let watched = bytes.as_chunks::<8>().0.iter().any(|entry| {
            let descriptor = i32::from_ne_bytes([entry[0], entry[1], entry[2], entry[3]]);
            let events = i16::from_ne_bytes([entry[4], entry[5]]);
            descriptor >= 0 && events & libc::POLLIN != 0 && is_slave(task, descriptor as u64, device)
        });
        return (watched && fs::read_to_string(task.join("syscall")).ok().as_deref() == Some(syscall.as_str()))
            .then_some(InputWait::Read);
    }
    let fd = hex(1).filter(|fd| *fd <= i32::MAX as u64)?;
    let wait = if [libc::SYS_epoll_wait, libc::SYS_epoll_pwait, libc::SYS_epoll_pwait2].contains(&number) {
        if !epoll_watches_slave(task, fd, device) {
            return None;
        }
        InputWait::Poll
    } else if number == libc::SYS_select || number == libc::SYS_pselect6 {
        // select(nfds, readfds, ...): `fd` is nfds, the second argument the read set's address.
        let count = (fd as usize).min(1024);
        let address = hex(2).filter(|address| *address != 0)?;
        let tid = task.file_name()?.to_str()?.parse::<i32>().ok()?;
        let bytes = read_memory(tid, address, count.div_ceil(8))?;
        let watched = (0..count).any(|descriptor| {
            bytes[descriptor / 8] & (1 << (descriptor % 8)) != 0 && is_slave(task, descriptor as u64, device)
        });
        if !watched {
            return None;
        }
        InputWait::Read
    } else {
        // The field holding the byte (or iovec) count: the third argument of read
        // and readv, the fifth of splice(fd_in, off_in, fd_out, off_out, len, flags).
        let count_field = match number {
            n if n == libc::SYS_read || n == libc::SYS_readv => 3,
            n if n == libc::SYS_splice => 5,
            _ => return None,
        };
        if hex(count_field).is_none_or(|count| count == 0) || !is_slave(task, fd, device) {
            return None;
        }
        InputWait::Read
    };
    // Recheck the syscall after resolving its descriptor to reject moving
    // observations (e.g. a task waking and replacing the descriptor).
    (fs::read_to_string(task.join("syscall")).ok().as_deref() == Some(syscall.as_str())).then_some(wait)
}

/// Whether descriptor `fd` of the task is the terminal's slave device.
/// `len` bytes of process `pid`'s memory at `address`, or None when they cannot all be read.
fn read_memory(pid: i32, address: u64, len: usize) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; len];
    let local = libc::iovec { iov_base: buffer.as_mut_ptr().cast(), iov_len: len };
    let remote = libc::iovec { iov_base: address as usize as *mut libc::c_void, iov_len: len };
    // SAFETY: the kernel writes at most `len` bytes into `buffer`, which we own; the remote address is only read
    // through the kernel's checked access to the other process.
    let read = unsafe { libc::process_vm_readv(pid, &local, 1, &remote, 1, 0) };
    (usize::try_from(read).ok() == Some(len)).then_some(buffer)
}
fn is_slave(task: &Path, fd: u64, device: u64) -> bool {
    use std::os::unix::fs::FileTypeExt;
    // /dev/tty (5, 0) is the task's controlling terminal: the slave when the task's stat names it (getpass and
    // password prompts open /dev/tty rather than read standard input).
    const DEV_TTY: u64 = 5 << 8;
    let controlled = || {
        fs::read_to_string(task.join("stat")).ok().and_then(|stat| {
            stat.rsplit_once(')')?.1.split_whitespace().nth(4)?.parse::<u64>().ok()
        }) == Some(device)
    };
    fs::metadata(task.join(format!("fd/{fd}"))).is_ok_and(|metadata| {
        metadata.file_type().is_char_device() && (metadata.rdev() == device || (metadata.rdev() == DEV_TTY && controlled()))
    })
}

/// Whether the epoll set behind descriptor `epfd` watches the slave for input.
/// The kernel lists each watched descriptor in the set's fdinfo as
/// `tfd: N events: HEX ...`; EPOLLIN is bit 0x1 of the events.
fn epoll_watches_slave(task: &Path, epfd: u64, device: u64) -> bool {
    let Ok(info) = fs::read_to_string(task.join(format!("fdinfo/{epfd}"))) else {
        return false;
    };
    info.lines().take(4096).any(|line| {
        let mut words = line.split_whitespace();
        if words.next() != Some("tfd:") {
            return false;
        }
        let Some(target) = words.next().and_then(|n| n.parse::<u64>().ok()) else {
            return false;
        };
        let events = words
            .skip_while(|word| *word != "events:")
            .nth(1)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok());
        events.is_some_and(|events| events & libc::EPOLLIN as u32 != 0) && is_slave(task, target, device)
    })
}

const MAX_PTY_ROOTS: usize = 65_536;
struct PtyRoot {
    pid: i32,
    start: Option<u64>,
}
/// The registry of pane roots. `spawn` (and the handover's import) take it to write and hold it from before a pane's
/// program starts until it is registered; everything that only reads it (the owner check, the peer record, the
/// reaper) shares it, so owner checks of connections opened together run side by side and still never overlap a
/// pane being started.
fn pty_roots() -> &'static RwLock<Vec<PtyRoot>> {
    static ROOTS: OnceLock<RwLock<Vec<PtyRoot>>> = OnceLock::new();
    ROOTS.get_or_init(|| RwLock::new(Vec::new()))
}

/// The registry to read. The planted `accept-checks-serial` takes it to write instead, so owner checks wait for each
/// other again, as when it was a plain lock.
fn roots_read() -> std::sync::LockResult<RootsGuard> {
    if crate::faults::accept_checks_serial() {
        return match pty_roots().write() {
            Ok(guard) => Ok(RootsGuard::Write(guard)),
            Err(poisoned) => Err(std::sync::PoisonError::new(RootsGuard::Write(poisoned.into_inner()))),
        };
    }
    match pty_roots().read() {
        Ok(guard) => Ok(RootsGuard::Read(guard)),
        Err(poisoned) => Err(std::sync::PoisonError::new(RootsGuard::Read(poisoned.into_inner()))),
    }
}

/// A read of the registry, held either way.
enum RootsGuard {
    Read(std::sync::RwLockReadGuard<'static, Vec<PtyRoot>>),
    Write(std::sync::RwLockWriteGuard<'static, Vec<PtyRoot>>),
}

impl std::ops::Deref for RootsGuard {
    type Target = Vec<PtyRoot>;
    fn deref(&self) -> &Vec<PtyRoot> {
        match self {
            RootsGuard::Read(guard) => guard,
            RootsGuard::Write(guard) => guard,
        }
    }
}

/// A process in a terminal's session, for the window's question before a close ([`Process::session_members`]).
#[derive(Clone, Debug)]
pub struct SessionMember {
    pub pid: i32,
    /// The kernel's name for it (`/proc/<pid>/comm`).
    pub name: String,
    /// Its first arguments, each cut to 256 bytes.
    pub argv: Vec<String>,
    /// The state letter: R, S, D or T (stopped).
    pub state: char,
    /// Whether it is in the terminal's foreground process group.
    pub foreground: bool,
    /// Seconds it has run.
    pub seconds: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProcessIdentity {
    pid: i32,
    parent: i32,
    group: i32,
    session: i32,
    start: u64,
}
/// The first arguments of process `pid`, as a question or a saved command line shows them: at most 8, of 256 bytes.
fn shown_arguments(pid: i32) -> Vec<String> {
    let data = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    data.split(|byte| *byte == 0)
        .filter(|arg| !arg.is_empty())
        .take(8)
        .map(|arg| String::from_utf8_lossy(&arg[..arg.len().min(256)]).into_owned())
        .collect()
}

/// `found` and its parents as pids and start times, up to the leader of its process group and never past it: what
/// started the leader (a shell, or a wrapper with a group of its own) is not part of what has the terminal.
fn up_to_leader(found: ProcessIdentity, look: &dyn Fn(i32) -> Option<ProcessIdentity>) -> Vec<(u32, u64)> {
    let (group, mut current) = (found.group, found);
    let mut chain = Vec::new();
    // No process group nests deeper in practice; the limit only bounds a race with changing parents.
    for _ in 0..64 {
        let Ok(pid) = u32::try_from(current.pid) else { break };
        chain.push((pid, current.start));
        if current.pid == group {
            break;
        }
        match look(current.parent) {
            Some(parent) if parent.group == group => current = parent,
            _ => break,
        }
    }
    chain
}

/// The processes that can be in `shell`'s session, for `session_members`: the shell's descendants, and the processes
/// this server adopted (it is a child subreaper, so a program that left the pane's tree by a double fork is its child)
/// with theirs when they are still in the shell's session. The caller checks each one's session. Walking these reads a few files per process in Boltty's panes instead of one per process on the machine;
/// a kernel without the children lists (or the planted `session-members-full-scan`) falls back to every process.
fn session_candidates(shell: ProcessIdentity) -> io::Result<Vec<i32>> {
    let walked = if crate::faults::session_members_full_scan() { None } else { descendants(shell.pid) };
    let Some(mut pids) = walked else {
        return Ok(fs::read_dir("/proc")?
            .flatten()
            .take(1 << 18)
            .filter_map(|entry| entry.file_name().to_str().and_then(|name| name.parse::<i32>().ok()))
            .collect());
    };
    let me = std::process::id() as i32;
    for pid in own_children() {
        if pid == shell.pid || pids.contains(&pid) {
            continue;
        }
        let Ok(child) = process_identity(pid) else { continue };
        if child.parent != me || child.session != shell.session {
            continue;
        }
        pids.push(pid);
        pids.extend(descendants(pid).unwrap_or_default());
    }
    pids.sort_unstable();
    pids.dedup();
    Ok(pids)
}

/// The processes below `root` (not `root` itself), breadth first, from each thread's `children` list, at most 4096.
/// None when `root`'s own lists cannot be read (a kernel built without them, or `root` gone).
fn descendants(root: i32) -> Option<Vec<i32>> {
    let children = |pid: i32| -> Option<Vec<i32>> {
        let mut found = Vec::new();
        let mut read = false;
        for task in fs::read_dir(format!("/proc/{pid}/task")).ok()?.take(4096).flatten() {
            let Ok(list) = fs::read_to_string(task.path().join("children")) else { continue; };
            read = true;
            found.extend(list.split_whitespace().filter_map(|pid| pid.parse::<i32>().ok()));
        }
        read.then_some(found)
    };
    let mut found = children(root)?;
    let mut next = 0;
    while next < found.len() && found.len() < 4096 {
        let more = children(found[next]).unwrap_or_default();
        found.extend(more);
        next += 1;
    }
    found.truncate(4096);
    Some(found)
}

/// The account's full name from the password file's comment field, else its login name.
pub fn user_display_name() -> Option<String> {
    let uid = unsafe { libc::getuid() };
    let text = fs::read_to_string("/etc/passwd").ok()?;
    let fields: Vec<&str> = text.lines().map(|line| line.split(':').collect::<Vec<_>>())
        .find(|fields| fields.len() >= 7 && fields[2].parse::<u32>().ok() == Some(uid))?;
    let full = fields[4].split(',').next().unwrap_or("").trim();
    let name = if full.is_empty() { fields[0] } else { full };
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// Device and inode of the file at `path`. A rebuilt or reinstalled binary has a
/// new inode, so two paths compare equal only when they name the very same file.
pub fn file_identity(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::metadata(path).ok()?;
    Some(format!("{}:{}", metadata.dev(), metadata.ino()))
}

/// [`file_identity`] of the file this process runs, even after it was replaced.
pub fn executable_identity() -> Option<String> {
    file_identity(Path::new("/proc/self/exe"))
}

fn process_identity(pid: i32) -> io::Result<ProcessIdentity> {
    if pid < 1 {
        return Err(io::Error::other("invalid process identity"));
    }
    parse_identity(pid, &fs::read_to_string(format!("/proc/{pid}/stat"))?)
}

/// The identity in `text`, what /proc/PID/stat holds for process `pid`.
fn parse_identity(pid: i32, text: &str) -> io::Result<ProcessIdentity> {
    // comm may contain spaces, parentheses and newlines. Its closing ')' is
    // the last one; all subsequent stat fields are kernel-formatted numbers.
    let (head, tail) = text
        .rsplit_once(')')
        .ok_or_else(|| io::Error::other("invalid process stat"))?;
    let actual = head
        .split_once(' ')
        .and_then(|(p, _)| p.parse::<i32>().ok());
    let fields: Vec<_> = tail.split_whitespace().collect();
    let invalid = || io::Error::other("invalid process stat");
    let number = |i: usize| {
        fields
            .get(i)
            .ok_or_else(invalid)?
            .parse::<i32>()
            .map_err(|_| invalid())
    };
    if actual != Some(pid) {
        return Err(invalid());
    }
    let start = fields
        .get(19)
        .ok_or_else(invalid)?
        .parse::<u64>()
        .map_err(|_| invalid())?;
    let identity = ProcessIdentity {
        pid,
        parent: number(1)?,
        group: number(2)?,
        session: number(3)?,
        start,
    };
    // A group or session of 0 is real: the process's leader is outside the reader's pid namespace, so the kernel
    // cannot number it here. It is no pane's (a pane's shell has a session of its own in the server's namespace), and
    // it matches no pane root, since a root's pid is never 0.
    let zero_valid = !crate::faults::pidns_zero_refused();
    if identity.group < 0
        || identity.session < 0
        || (!zero_valid && (identity.group < 1 || identity.session < 1))
    {
        return Err(invalid());
    }
    Ok(identity)
}

/// Whether the process `pid` runs the session server's binary: `/proc/PID/exe` names a file called `boltty-server`,
/// or `boltty-server (deleted)` once an upgrade replaced that file under the running server. False when the link
/// cannot be read (another user's process, such as init or sshd, or one that has gone).
fn runs_server_binary(pid: i32) -> bool {
    let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    matches!(
        exe.file_name().and_then(OsStr::to_str),
        Some("boltty-server" | "boltty-server (deleted)")
    )
}

/// The instance lock of the Boltty session server `pid`, proven from the kernel: the process runs the server's binary
/// ([`runs_server_binary`]) and holds an exclusive flock on a file whose name ends in `.lock`. Every session server
/// holds its instance lock ([`ServerLock`], `<socket>.lock`) for its whole life. That lock sits beside the server's
/// socket, and a server started with `--socket` may put its socket in any folder, so a `.lock` file anywhere counts,
/// not only one under the runtime folder. A program in a pane can change neither fact for a process above it; a
/// program that copies the name only gets its own descendants refused. A `boltty-server --stdio` bridge holds no such
/// lock and is no session server. None for any other process.
fn server_lock_path(pid: i32) -> Option<PathBuf> {
    if !runs_server_binary(pid) {
        return None;
    }
    let locks = fs::read_to_string("/proc/locks").ok()?;
    // A held lock reads "N: FLOCK  ADVISORY  WRITE PID MAJ:MIN:INODE START END"; a waiter's line has "->" after
    // "N:" and is skipped. Files are matched by inode only: on some file systems (btrfs subvolumes) the device number
    // /proc/locks shows differs from the one stat reports for the same file.
    let held: Vec<u64> = locks
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            match fields.as_slice() {
                [_, "FLOCK", _, "WRITE", owner, file, ..] if owner.parse::<i32>().ok() == Some(pid) => {
                    file.rsplit(':').next()?.parse::<u64>().ok()
                }
                _ => None,
            }
        })
        .collect();
    if held.is_empty() {
        return None;
    }
    let mut found: Vec<PathBuf> = fs::read_dir(format!("/proc/{pid}/fd"))
        .ok()?
        .take(4096)
        .flatten()
        .filter_map(|fd| {
            let path = fd.path();
            let target = fs::read_link(&path).ok()?;
            let named_lock = target.file_name()?.as_bytes().ends_with(b".lock");
            (named_lock && fs::metadata(&path).is_ok_and(|meta| held.contains(&meta.ino()))).then_some(target)
        })
        .collect();
    // The short-lived start and token locks are held beside the instance lock now and then; prefer the latter.
    found.sort_by_key(|path| {
        let name = path.as_os_str().as_bytes();
        name.ends_with(b".startup.lock") || name.ends_with(b".owner.lock")
    });
    found.into_iter().next()
}

/// Whether a session server is found walking up from the leader of `peer`'s session instead of from the peer, as an
/// owner check that trusted the session did. False when that leader is gone, so a program that left its pane with
/// `setsid` and a double fork passes. Used only under the planted fault `ancestry-stops-at-session`.
fn server_above_session_leader(peer: &ProcessIdentity) -> bool {
    let Ok(mut current) = process_identity(peer.session) else {
        return false;
    };
    // A leader that has exited but is not reaped yet (state Z) counts as gone, as it would for a check of whether
    // the leader is alive.
    let zombie = fs::read_to_string(format!("/proc/{}/stat", peer.session))
        .ok()
        .and_then(|stat| stat.rsplit_once(')').map(|(_, tail)| tail.trim_start().starts_with('Z')))
        .unwrap_or(true);
    if zombie {
        return false;
    }
    for _ in 0..256 {
        if current.pid != peer.pid && server_lock_path(current.pid).is_some() {
            return true;
        }
        match process_identity(current.parent) {
            Ok(parent) => current = parent,
            Err(_) => return false,
        }
    }
    false
}

/// Server-observed provenance for audit; never taken from request arguments.
#[derive(Clone, serde::Serialize)]
pub struct AgentPeer {
    pub pid: u32,
    pub ancestry: Vec<u32>,
    pub terminal_roots: Vec<u32>,
}

pub fn agent_peer(stream: &LocalStream) -> io::Result<AgentPeer> {
    let invalid = || io::Error::other("peer ancestry unavailable or changed");
    let Some(peer) = stream.1 else {
        if crate::faults::pidns_unseen_peer_trusted() {
            // The planted fault: a peer the server cannot see is let through with no ancestry at all.
            return Ok(AgentPeer { pid: 0, ancestry: Vec::new(), terminal_roots: Vec::new() });
        }
        return Err(invalid());
    };
    if process_identity(peer.pid).ok() != Some(peer) {
        return Err(invalid());
    }
    let roots = roots_read().map_err(|_| invalid())?;
    let mut chain: Vec<ProcessIdentity> = Vec::new();
    let mut terminal_roots = Vec::new();
    let mut pid = peer.pid;
    for _ in 0..256 {
        let current = process_identity(pid)?;
        if chain.iter().any(|p| p.pid == pid)
            || chain
                .last()
                .is_some_and(|child| current.start > child.start)
        {
            return Err(invalid());
        }
        for root in roots.iter() {
            if (current.group == root.pid
                || current.session == root.pid
                || (current.pid == root.pid && root.start.is_none_or(|s| s == current.start)))
                && !terminal_roots.contains(&(root.pid as u32))
            {
                terminal_roots.push(root.pid as u32);
            }
        }
        chain.push(current);
        if current.pid == 1 && current.parent == 0 {
            if chain
                .iter()
                .any(|p| process_identity(p.pid).ok() != Some(*p))
            {
                return Err(invalid());
            }
            return Ok(AgentPeer {
                pid: peer.pid as u32,
                ancestry: chain.iter().map(|p| p.pid as u32).collect(),
                terminal_roots,
            });
        }
        if current.parent < 1 {
            return Err(invalid());
        }
        pid = current.parent;
    }
    Err(invalid())
}

/// Fails when this process's /proc belongs to another pid namespace: /proc/self/stat then names a pid that is not
/// the one `getpid` returns, so every walk of a peer's parents would read the wrong processes and the owner rules
/// could not be trusted. A server in a new pid namespace needs its own /proc (`unshare --pid --fork --mount-proc`).
pub fn check_proc_namespace() -> Result<(), String> {
    if crate::faults::pidns_foreign_proc() {
        return Ok(());
    }
    let own = std::process::id();
    let seen = fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|text| text.split_once(' ').and_then(|(pid, _)| pid.parse::<u32>().ok()));
    match seen {
        Some(pid) if pid == own => Ok(()),
        _ => Err(format!(
            "this process's /proc belongs to another pid namespace (it names process {} where this one is {own}); \
             mount a /proc of this namespace, for example by starting the namespace with `unshare --pid --fork \
             --mount-proc`",
            seen.map_or_else(|| "none".to_owned(), |pid| pid.to_string())
        )),
    }
}

/// How often the session server looks for adopted processes that have ended.
const REAP_INTERVAL: Duration = Duration::from_millis(500);

/// Makes the session server a child subreaper (PR_SET_CHILD_SUBREAPER), so a program that leaves its pane (setsid,
/// a double fork, nohup, a tmux server) stays the server's descendant when its parents exit, and `owner_eligible`'s
/// walk up its parents meets the server and refuses it. Then starts the thread that reaps what the server adopts.
/// The flag is not inherited by children, and when the server ends its adopted processes go on to the next
/// subreaper or init, alive.
pub fn adopt_orphans() -> io::Result<()> {
    if !crate::faults::owner_escape_setsid() {
        // SAFETY: PR_SET_CHILD_SUBREAPER takes one integer argument and touches no memory of this process.
        if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    thread::Builder::new().name("boltty-reaper".into()).spawn(|| loop {
        if !crate::faults::owner_escape_no_reap() {
            reap_adopted();
        }
        thread::sleep(REAP_INTERVAL);
    })?;
    Ok(())
}

/// The state letter of process `pid` ('Z' for a zombie), from /proc/<pid>/stat.
fn process_state(pid: i32) -> Option<char> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    text.rsplit_once(')')?.1.split_whitespace().next()?.chars().next()
}

/// This process's children, from /proc/self/task/*/children (each thread lists the children it forked; adopted ones
/// are listed too), or from every process's parent when the kernel has no such lists.
fn own_children() -> Vec<i32> {
    let me = std::process::id() as i32;
    let mut found = Vec::new();
    let mut listed = false;
    if let Ok(tasks) = fs::read_dir("/proc/self/task") {
        for task in tasks.flatten() {
            if let Ok(text) = fs::read_to_string(task.path().join("children")) {
                listed = true;
                found.extend(text.split_whitespace().filter_map(|pid| pid.parse::<i32>().ok()));
            }
        }
    }
    if !listed && let Ok(processes) = fs::read_dir("/proc") {
        for process in processes.flatten() {
            let pid = process.file_name().to_str().and_then(|name| name.parse::<i32>().ok());
            if let Some(pid) = pid
                && process_identity(pid).is_ok_and(|identity| identity.parent == me)
            {
                found.push(pid);
            }
        }
    }
    found
}

/// Reaps the adopted processes that have ended, and only those, so no zombie is left and no exit status is taken from
/// the code that waits for it. A zombie child is left alone when it is in the server's own session (a helper the
/// server started, which its own code waits for) or when it is a pane's program the server registered (the pane's
/// thread waits for it and reports its exit status). The registry's lock is held while deciding, as `spawn` holds it
/// from before a pane's program starts until it is registered, so a pane's program is never mistaken for an orphan.
fn reap_adopted() {
    let Ok(roots) = pty_roots().read() else {
        return;
    };
    let Ok(server) = process_identity(std::process::id() as i32) else {
        return;
    };
    for pid in own_children() {
        if process_state(pid) != Some('Z') {
            continue;
        }
        let Ok(child) = process_identity(pid) else {
            continue;
        };
        let pane = roots.iter().any(|root| root.pid == pid && root.start.is_none_or(|start| start == child.start));
        if child.parent != server.pid || child.session == server.session || pane {
            continue;
        }
        let mut status = 0;
        // SAFETY: `status` outlives the call; WNOHANG never blocks, and the pid is a zombie child of this process.
        unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
    }
}

/// The processes of this user whose current folder is `folder` or below it (from /proc/<pid>/cwd), as the worktree
/// list asks before it lets a folder be removed. Processes it may not read are left out.
pub fn processes_in(folder: &Path) -> Vec<i32> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| fs::read_link(format!("/proc/{pid}/cwd")).is_ok_and(|cwd| cwd.starts_with(folder)))
        .collect()
}

/// The extended attribute a session server sets on the cgroup of a systemd unit it has to itself. Programs that leave
/// its panes stay in that cgroup after the server exits (reparenting never moves a process to another cgroup), so the
/// mark still names them as a server's leftovers when no server is left above them.
const CGROUP_MARK: &str = "user.boltty-server";

/// The cgroup v2 path of process `pid` ("self" for this one), from /proc/<pid>/cgroup's "0::" line.
fn cgroup_of(pid: &str) -> Option<String> {
    let text = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("0::"))
        .map(str::to_owned)
        .filter(|path| path.starts_with('/'))
}

/// The cgroup folder of cgroup `path` under the cgroup v2 mount, as a C string.
fn cgroup_folder(path: &str) -> Option<CString> {
    CString::new(format!("/sys/fs/cgroup{path}")).ok()
}

/// Whether cgroup `path` carries [`CGROUP_MARK`].
fn cgroup_marked(path: &str) -> bool {
    let (Some(folder), Ok(name)) = (cgroup_folder(path), CString::new(CGROUP_MARK)) else {
        return false;
    };
    // SAFETY: both strings are NUL-terminated; a zero-length buffer only asks whether the attribute exists.
    unsafe { libc::getxattr(folder.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) >= 0 }
}

/// Marks this server's cgroup with [`CGROUP_MARK`] when the cgroup is the server's own: a systemd unit whose only
/// process is the server, its main process (`systemd-run --user boltty-server`, or the shipped unit). A cgroup shared
/// with anything else (a terminal's scope, a login session, a unit whose main process is a wrapper or a script that
/// may start other clients there) is never marked, so programs started outside every server keep their owner rights.
/// True when the cgroup is marked; false when it is not the server's alone or cannot be marked (no cgroup v2, a
/// read-only cgroup folder), and the caller then protects the panes' leftovers with a reaper instead
/// ([`start_reaper`]).
pub fn mark_own_cgroup() -> bool {
    let Some(path) = cgroup_of("self") else {
        return false;
    };
    let Some(folder) = cgroup_folder(&path) else {
        return false;
    };
    let Ok(procs) = fs::read_to_string(format!("/sys/fs/cgroup{path}/cgroup.procs")) else {
        return false;
    };
    let me = std::process::id().to_string();
    if procs.split_whitespace().any(|pid| pid != me) {
        return false;
    }
    let Ok(name) = CString::new(CGROUP_MARK) else {
        return false;
    };
    // SAFETY: both strings are NUL-terminated and the value is one byte read from a live slice.
    unsafe { libc::setxattr(folder.as_ptr(), name.as_ptr(), b"1".as_ptr().cast(), 1, 0) == 0 }
}

/// Whether process `pid` is a peer left behind by another session server under a unit of its own: its cgroup carries
/// [`CGROUP_MARK`] and is not this server's own cgroup. The planted faults `cgroup-check-off` and
/// `orphan-outlives-server-trusted` turn the check off.
fn in_other_server_cgroup(pid: i32) -> bool {
    if crate::faults::planted("cgroup-check-off") || crate::faults::planted("orphan-outlives-server-trusted") {
        return false;
    }
    let Some(peer) = cgroup_of(&pid.to_string()) else {
        return false;
    };
    cgroup_of("self").as_deref() != Some(peer.as_str()) && cgroup_marked(&peer)
}

/// Every argument of process `pid`, empty ones too; None when it is gone.
pub fn process_arguments(pid: i32) -> Option<Vec<String>> {
    let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let bytes = bytes.strip_suffix(b"\0").unwrap_or(&bytes);
    (!bytes.is_empty()).then(|| bytes.split(|byte| *byte == 0).map(|arg| String::from_utf8_lossy(arg).into_owned()).collect())
}

/// The arguments of process `pid`, from /proc/<pid>/cmdline.
fn arguments_of(pid: i32) -> Vec<String> {
    fs::read(format!("/proc/{pid}/cmdline"))
        .map(|bytes| {
            bytes
                .split(|byte| *byte == 0)
                .filter(|arg| !arg.is_empty())
                .map(|arg| String::from_utf8_lossy(arg).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The socket of a server's reaper `pid` (`boltty-server --reaper PID --socket PATH`), when `pid` is one. A program
/// may copy the name; that only makes its own descendants refused. The planted faults `reaper-not-recognised` and
/// `orphan-outlives-server-trusted` never recognise one.
fn reaper_socket(pid: i32) -> Option<PathBuf> {
    if crate::faults::planted("reaper-not-recognised")
        || crate::faults::planted("orphan-outlives-server-trusted")
        || !runs_server_binary(pid)
    {
        return None;
    }
    let args = arguments_of(pid);
    if args.get(1).map(String::as_str) != Some("--reaper") {
        return None;
    }
    let at = args.iter().position(|arg| arg == "--socket")?;
    args.get(at + 1).map(PathBuf::from)
}

/// The server the reaper forwards signals to, and whether it has exited; read by the signal handler.
static REAPED_SERVER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static SERVER_GONE: AtomicBool = AtomicBool::new(false);

extern "C" fn forward_signal(signal: libc::c_int) {
    let server = REAPED_SERVER.load(Ordering::Acquire);
    if server > 0 && !SERVER_GONE.load(Ordering::Acquire) {
        // SAFETY: kill is async-signal-safe and touches no memory.
        unsafe { libc::kill(server, signal) };
    }
}

/// Starts the session server under a reaper, for a server without a systemd unit of its own: the process forks, the
/// child goes on as the server (and ends if the reaper is killed: PR_SET_PDEATHSIG), and the parent becomes
/// `boltty-server --reaper CHILD --socket SOCKET` ([`run_reaper`]). Programs that leave the server's panes stay below
/// the reaper after the server ends, so the owner check still finds a server above them. Called first thing, while
/// the process has one thread. Returns in the child only; an error leaves the process as it was.
pub fn start_reaper(socket: &Path) -> io::Result<()> {
    let parent = std::process::id() as libc::pid_t;
    let exe = CString::new("/proc/self/exe").map_err(io::Error::other)?;
    let args: Vec<CString> = [
        "boltty-server".to_owned(),
        "--reaper".to_owned(),
        String::new(),
        "--socket".to_owned(),
        socket.to_string_lossy().into_owned(),
    ]
    .into_iter()
    .map(|arg| CString::new(arg).map_err(io::Error::other))
    .collect::<io::Result<_>>()?;
    // SAFETY: the process has one thread here, so the child may run any code after fork.
    let child = unsafe { libc::fork() };
    if child < 0 {
        return Err(io::Error::last_os_error());
    }
    if child == 0 {
        // The server ends with its reaper, so a killed reaper never leaves a server nobody reaps after.
        // SAFETY: prctl and getppid take no pointers.
        unsafe {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0);
            if libc::getppid() != parent {
                libc::_exit(1);
            }
        }
        return Ok(());
    }
    let mut args = args;
    args[2] = CString::new(child.to_string()).map_err(io::Error::other)?;
    let mut argv: Vec<*const libc::c_char> = args.iter().map(|arg| arg.as_ptr()).collect();
    argv.push(std::ptr::null());
    // SAFETY: argv holds NUL-terminated strings that outlive the call and ends with a null pointer.
    unsafe { libc::execv(exe.as_ptr(), argv.as_ptr()) };
    // The exec failed: reap here instead, under this program's own name.
    std::process::exit(run_reaper(child));
}

/// The reaper's life (`boltty-server --reaper SERVER`): a child subreaper that passes TERM, INT, HUP and QUIT on to
/// the server, reaps every child, and once the server has ended stays while any program it left behind lives, then
/// exits with the server's status. It holds no file of the server's (its standard streams are /dev/null). The planted
/// fault `reaper-exits-early` exits as soon as the server does.
pub fn run_reaper(server: i32) -> i32 {
    if let Ok(null) = fs::OpenOptions::new().read(true).write(true).open("/dev/null") {
        for fd in 0..3 {
            // SAFETY: dup2 onto the standard streams of this process.
            unsafe { libc::dup2(null.as_raw_fd(), fd) };
        }
    }
    REAPED_SERVER.store(server, Ordering::Release);
    let handler: extern "C" fn(libc::c_int) = forward_signal;
    // SAFETY: plain flag and handler installs; the handler only calls kill.
    unsafe {
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT] {
            libc::signal(signal, handler as libc::sighandler_t);
        }
    }
    let early = crate::faults::planted("reaper-exits-early");
    let mut code = 0;
    loop {
        let mut status = 0;
        // SAFETY: status outlives the call.
        let pid = unsafe { libc::waitpid(-1, &mut status, 0) };
        if pid < 0 {
            match io::Error::last_os_error().raw_os_error() {
                Some(libc::EINTR) => continue,
                _ => return code,
            }
        }
        if pid == server {
            SERVER_GONE.store(true, Ordering::Release);
            code = if libc::WIFEXITED(status) {
                libc::WEXITSTATUS(status)
            } else {
                128 + libc::WTERMSIG(status)
            };
            if early {
                return code;
            }
        }
    }
}

/// Whether this process's parent is its own reaper: `boltty-server --reaper PID` naming this process. True for a server
/// an update with end_shells started afresh in the process it already had, which keeps its reaper (and its pid).
pub fn under_own_reaper() -> bool {
    // The planted fault `end-shells-new-pid` never sees it, so the fresh start forks a second reaper.
    if crate::faults::planted("end-shells-new-pid") {
        return false;
    }
    // SAFETY: getppid takes no arguments and cannot fail.
    let parent = unsafe { libc::getppid() };
    if parent <= 1 || !runs_server_binary(parent) {
        return false;
    }
    let args = arguments_of(parent);
    args.get(1).map(String::as_str) == Some("--reaper")
        && args.get(2).and_then(|pid| pid.parse::<u32>().ok()) == Some(std::process::id())
}

/// The parent of process `pid`, for a launcher that started a server and finds its reaper between them.
pub fn parent_of(pid: u32) -> Option<u32> {
    let identity = process_identity(i32::try_from(pid).ok()?).ok()?;
    u32::try_from(identity.parent).ok()
}

/// Kernel-proven owner provenance. A token alone is never owner authority.
/// Unknown, changing or excessively deep ancestry is deliberately ineligible.
pub fn owner_eligible(stream: &LocalStream) -> io::Result<bool> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            stream.0.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut _ as *mut _,
            &mut len,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    if cred.pid == 0 && len as usize == std::mem::size_of_val(&cred) && cred.uid == uid()
        && crate::faults::pidns_unseen_peer_trusted()
    {
        return Ok(true);
    }
    if len as usize != std::mem::size_of_val(&cred) || cred.uid != uid() || cred.pid < 1 {
        return Ok(false);
    }
    // Synchronize with spawn registration; the server ancestor check also
    // denies children during the interval before a root can be recorded.
    let roots = roots_read().map_err(|_| io::Error::other("PTY registry unavailable"))?;
    let Some(peer) = stream.1 else {
        return Ok(false);
    };
    if peer.pid != cred.pid || process_identity(cred.pid).ok() != Some(peer) {
        return Ok(false);
    }
    let server = process_identity(std::process::id() as i32)?;
    // A program left behind by another session server that ran under a unit of its own is still in that unit's
    // cgroup, whatever its parents are now: never the owner here.
    if in_other_server_cgroup(cred.pid) {
        return Ok(false);
    }
    // A program under another Boltty session server (in one of its panes, or left behind by one, which that server
    // adopts as a child subreaper) is an agent there and never the owner here. Only the processes above the peer are
    // tested: a `boltty-server --stdio` bridge is the peer itself, and it is the owner exactly when its own ancestry
    // says so. The planted faults below each undo one part of that, for the gate to show its check fails.
    let ancestors_tested = if crate::faults::other_server_ancestor_trusted()
        || (crate::faults::peer_exe_counted() && runs_server_binary(cred.pid))
    {
        false
    } else if crate::faults::ancestry_stops_at_session() {
        if server_above_session_leader(&peer) {
            return Ok(false);
        }
        false
    } else {
        true
    };
    let mut chain: Vec<ProcessIdentity> = Vec::new();
    let mut pid = cred.pid;
    for _ in 0..256 {
        let current = match process_identity(pid) {
            Ok(p) => p,
            Err(_) => return Ok(false),
        };
        if current.session == 0 && crate::faults::pidns_zero_ends_walk() {
            return Ok(true);
        }
        if current.pid == server.pid || chain.iter().any(|p| p.pid == pid) {
            return Ok(false);
        }
        if roots.iter().any(|root| {
            // Group/session numbers remain reserved security roots even after
            // leader exit. Numeric reuse is ambiguous and must deny, not allow.
            current.group == root.pid
                || current.session == root.pid
                || (current.pid == root.pid && root.start.is_none_or(|s| s == current.start))
        }) {
            return Ok(false);
        }
        if ancestors_tested
            && !chain.is_empty()
            && (crate::faults::outside_refused()
                || server_lock_path(current.pid).is_some()
                || reaper_socket(current.pid).is_some())
        {
            return Ok(false);
        }
        if let Some(child) = chain.last()
            && current.start > child.start
        {
            return Ok(false);
        }
        chain.push(current);
        if current.pid == 1 && current.parent == 0 {
            // Re-read every link to catch PID reuse, reparenting, setsid and
            // process-group changes during the walk. Never accept a torn chain.
            for identity in &chain {
                if process_identity(identity.pid).ok() != Some(*identity) {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        if current.parent < 1 {
            return Ok(false);
        }
        pid = current.parent;
    }
    Ok(false)
}

/// The socket of the nearest Boltty session server above the peer of `stream` (the server whose pane the peer runs
/// in, or which adopted it after it left that pane), found by the same test as [`owner_eligible`]'s walk. It may be
/// this server's own socket; the caller compares. None when no session server is above the peer (a peer outside
/// every server) or when the peer cannot be identified. The peer itself is not tested, as in the owner walk.
pub fn server_ancestor(stream: &LocalStream) -> io::Result<Option<PathBuf>> {
    Ok(nearest_server(stream).map(|(socket, _)| socket))
}

/// As [`server_ancestor`], with the peer's place in one of that server's live panes, None when it has none there. A
/// server found only through its reaper (the server has ended) has no live panes.
pub fn server_ancestor_pane(stream: &LocalStream) -> io::Result<Option<(PathBuf, Option<PaneSeat>)>> {
    let Some((socket, server)) = nearest_server(stream) else {
        return Ok(None);
    };
    let seat = stream.1.zip(server).and_then(|(peer, server)| PaneSeat::find(peer, server));
    Ok(Some((socket, seat)))
}

/// A process's place in a live pane of another session server, read from the kernel alone, so that server needs to
/// know nothing of it (any version will do).
///
/// A process is in a pane when it has the pane's terminal and belongs to the session of the program the pane was
/// started with. That program leads its session, is a direct child of the server, and the server holds the master side
/// of its terminal open. A process the server adopted after it left its pane is a child of the server too, but no
/// master of the server's belongs to a terminal it opened for itself. What cannot be read counts as not in a pane.
pub struct PaneSeat {
    peer: ProcessIdentity,
    /// The pid and start time of the program that leads the process's session.
    leader: (i32, u64),
    terminal: i64,
    server: i32,
    /// The server's file descriptor of the terminal's master side.
    master: i32,
    /// The process ended or left its pane, which is final: the connection may have passed to another one.
    gone: bool,
    /// The pane's own server was asked about this place ([`PaneSeat::ask_server`]) and said yes, or is of a release
    /// that does not know the question.
    confirmed: bool,
}

impl PaneSeat {
    fn find(peer: ProcessIdentity, server: i32) -> Option<Self> {
        let (now, terminal) = live_process(peer.pid)?;
        if (now.start, now.session) != (peer.start, peer.session) || terminal == 0 {
            return None;
        }
        if crate::faults::planted("driver-needs-starter") && now.parent == server && now.pid != now.session {
            return None;
        }
        let leads = |pid: i32| {
            let (leader, its) = live_process(pid)?;
            (leader.parent == server && leader.pid == leader.session && its == terminal).then_some((pid, leader.start))
        };
        let leader = leads(now.session)?;
        if crate::faults::planted("driver-takes-adopted") {
            return Some(Self { peer: now, leader, terminal, server, master: -1, gone: false, confirmed: false });
        }
        // Terminal numbers are only unique within one devpts mount, and a process can make a mount of its own. A
        // terminal has one session, so when two children of the server lead one on this number, one of them has such
        // a terminal, and which one cannot be told.
        if children_of(server)?.into_iter().any(|pid| pid != now.session && leads(pid).is_some()) {
            return None;
        }
        let master = fs::read_dir(format!("/proc/{server}/fdinfo"))
            .ok()?
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .find(|fd| holds_master(server, *fd, terminal))?;
        Some(Self { peer: now, leader, terminal, server, master, gone: false, confirmed: false })
    }

    /// Whether the process is still there and in its pane, asked for every request. The first time, and when the place
    /// had to be found anew, the pane's own server, listening at `socket`, is asked too, and again for the next request
    /// while it gives no answer.
    pub fn still_there(&mut self, socket: &Path) -> Seated {
        if !self.in_place() {
            return Seated::No;
        }
        if !self.confirmed {
            match self.ask_server(socket) {
                Seated::Yes => self.confirmed = true,
                other => return other,
            }
        }
        Seated::Yes
    }

    /// What the kernel says of it, reading as little as it can.
    /// When the pane closes or its first program ends, the kernel takes the terminal from the whole session, which
    /// the process's own record shows, and the answer is no from then on. While only the server's side cannot be read,
    /// as for a moment of its update, the answer is no for this request. The planted `driver-pid-only` takes a new process with the same pid for it.
    fn in_place(&mut self) -> bool {
        if crate::faults::planted("driver-decided-once") {
            return true;
        }
        if crate::faults::planted("driver-check-scans") {
            let pids = fs::read_dir("/proc").into_iter().flatten().flatten();
            for pid in pids.filter_map(|entry| entry.file_name().to_str()?.parse().ok()) {
                let _ = live_process(pid);
            }
        }
        if self.gone {
            return false;
        }
        let Some((now, terminal)) = live_process(self.peer.pid) else {
            self.gone = !crate::faults::planted("driver-pid-only");
            return false;
        };
        let same = (now.start, now.session, terminal) == (self.peer.start, self.peer.session, self.terminal);
        if !same && !crate::faults::planted("driver-pid-only") {
            self.gone = true;
            return false;
        }
        if same && (self.master < 0 || holds_master(self.server, self.master, terminal)) {
            return true;
        }
        // An update of the server may give the master side another descriptor.
        let found = Self::find(now, self.server);
        found.map(|seat| *self = seat).is_some()
    }

    /// Asks the pane's own server, listening at `socket`, whether the leader of the process's session is a program it
    /// started a pane with. The kernel alone cannot tell that program from one that left the session, kept the
    /// terminal open and took it over when that program ended.
    ///
    /// No when the server says so, and when another process listens there. Yes also when the server is of a release that
    /// does not know the question and says that: then the kernel's word stands alone. Anything else, no answer within
    /// 1 s above all, is none: a program that can keep the server busy must not get in that way.
    fn ask_server(&self, socket: &Path) -> Seated {
        if crate::faults::planted("pane-server-not-asked") {
            return Seated::Yes;
        }
        let limit = if crate::faults::planted("pane-answer-awaited") { 60 } else { 1 };
        match self.ask(socket, Duration::from_secs(limit)) {
            Ok(Some(true)) => Seated::Yes,
            Ok(Some(false)) => Seated::No,
            Ok(None) if !crate::faults::planted("pane-silence-refused") => Seated::Yes,
            Err(_) if crate::faults::planted("pane-silence-allowed") => Seated::Yes,
            _ => Seated::Unanswered,
        }
    }

    /// The server's answer; None when it does not know the question.
    fn ask(&self, socket: &Path, limit: Duration) -> io::Result<Option<bool>> {
        let deadline = Instant::now() + limit;
        let left = || {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() { Err(io::Error::from(io::ErrorKind::TimedOut)) } else { Ok(left) }
        };
        let mut stream = connect_within(socket, limit)?;
        // The kernel names the process that listens; the listener of a server that ended names nobody.
        let listener = peer_pid(&stream)?;
        if listener != self.server && !crate::faults::planted("pane-answer-any-process") {
            return Ok(Some(false));
        }
        let (pid, start) = self.leader;
        let question = serde_json::json!({"v": 3, "id": "pane", "op": "pane_program", "pid": pid, "start": start});
        stream.set_write_timeout(Some(left()?))?;
        stream.write_all(format!("{question}\n").as_bytes())?;
        let mut answer = Vec::new();
        while !answer.ends_with(b"\n") {
            let mut piece = [0; 512];
            stream.set_read_timeout(Some(left()?))?;
            match stream.read(&mut piece) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(got) => answer.extend_from_slice(&piece[..got]),
                // Frozen and running again: `left` still ends the wait.
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
            if answer.len() > 4096 {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        let answer: serde_json::Value = serde_json::from_slice(&answer)?;
        // Releases before 2.6.6 refuse every v3 request of a connection that is not the owner's with this code, known
        // or not. Later ones never answer the question with it, however busy they are.
        if answer["ok"] == false && answer["error"]["code"] == "permission_denied" {
            return Ok(None);
        }
        answer["result"]["in_pane"].as_bool().map(Some).ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

/// Whether a process is in its pane ([`PaneSeat::still_there`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seated {
    Yes,
    No,
    /// The pane's own server gave no answer: refused for this request, asked again for the next.
    Unanswered,
}

/// Connects to the socket at `path`, waiting at most `limit` while the listener's queue is full.
fn connect_within(path: &Path, limit: Duration) -> io::Result<UnixStream> {
    // SAFETY: socket takes no pointers; the fd it returns is owned here alone.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above.
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    // On Linux a socket's write timeout bounds its connect too.
    stream.set_write_timeout(Some(limit))?;
    // SAFETY: an all-zero sockaddr_un is valid.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let name = path.as_os_str().as_bytes();
    if name.len() >= address.sun_path.len() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for (to, from) in address.sun_path.iter_mut().zip(name) {
        *to = *from as libc::c_char;
    }
    loop {
        // SAFETY: `address` outlives the call and its length is its size.
        let done = unsafe {
            libc::connect(fd, std::ptr::from_ref(&address).cast(), std::mem::size_of_val(&address) as libc::socklen_t)
        };
        if done >= 0 {
            return Ok(stream);
        }
        // A connect the process was frozen in made no connection: a Unix socket's can simply be asked for again.
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// The pid of the process at the other end of `stream`; for a connection made here, the one that listens.
fn peer_pid(stream: &UnixStream) -> io::Result<i32> {
    // SAFETY: an all-zero ucred is valid, and getsockopt writes at most `len` bytes into it.
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    let got = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::from_mut(&mut cred).cast(),
            &mut len,
        )
    };
    if got < 0 { Err(io::Error::last_os_error()) } else { Ok(cred.pid) }
}

/// Whether descriptor `fd` of process `pid` is the master side of the pseudo-terminal with the device number
/// `terminal` (`tty_nr` in /proc/PID/stat). The kernel writes `tty-index` for a master side only.
fn holds_master(pid: i32, fd: i32, terminal: i64) -> bool {
    // tty_nr holds the major number in bits 8 to 19 and the minor number, a pty's index, in the others.
    const PTY_SLAVE_MAJOR: i64 = 136;
    let index = (terminal & 0xff) | ((terminal >> 12) & 0xf_ff00);
    (terminal >> 8) & 0xfff == PTY_SLAVE_MAJOR
        && fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}")).is_ok_and(|info| {
            let held = info.lines().find_map(|line| line.strip_prefix("tty-index:"));
            held.and_then(|number| number.trim().parse().ok()) == Some(index)
        })
}

/// The direct children of process `pid`, of all its threads. None when the kernel does not list them.
fn children_of(pid: i32) -> Option<Vec<i32>> {
    let mut children = Vec::new();
    for task in fs::read_dir(format!("/proc/{pid}/task")).ok()?.flatten() {
        match fs::read_to_string(task.path().join("children")) {
            Ok(text) => children.extend(text.split_whitespace().filter_map(|child| child.parse::<i32>().ok())),
            // A thread that ended since the listing has no children: they went to another thread.
            Err(_) if !task.path().exists() => (),
            Err(_) => return None,
        }
    }
    Some(children)
}

/// Process `pid` with its controlling terminal (0 for none), from one read; None when it has ended, also while its
/// parent has not collected it.
fn live_process(pid: i32) -> Option<(ProcessIdentity, i64)> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let identity = parse_identity(pid, &text).ok()?;
    let mut fields = text.rsplit_once(')')?.1.split_whitespace();
    let state = fields.next()?;
    let terminal = fields.nth(3)?.parse().ok()?;
    (!matches!(state, "Z" | "X")).then_some((identity, terminal))
}

/// The nearest Boltty session server above the peer of `stream`: its socket, and its pid when the server itself was
/// found (None when only its reaper is left).
/// What puts this process below a Boltty session server ([`server_above_self`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerAbove {
    /// A session server, or the reaper of one that ended, is among this process's ancestors: its socket.
    Socket(PathBuf),
    /// This process is in the cgroup of a server that ran under a systemd unit of its own and marked it: the cgroup.
    MarkedCgroup(String),
}

impl std::fmt::Display for ServerAbove {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerAbove::Socket(socket) => write!(f, "the session server at {}", socket.display()),
            ServerAbove::MarkedCgroup(cgroup) => write!(f, "the cgroup of a session server's unit ({cgroup})"),
        }
    }
}

/// Whether this process runs below a Boltty session server, tested as the owner check tests a peer: the nearest
/// session server or reaper among its ancestors (starting with its parent), else a server unit's marked cgroup it is
/// in. None for a process started outside every session server; Err only when this process cannot read itself.
pub fn server_above_self() -> io::Result<Option<ServerAbove>> {
    let me = process_identity(std::process::id() as i32)?;
    let mut pid = me.parent;
    for _ in 0..256 {
        let Ok(current) = process_identity(pid) else { break };
        if let Some(lock) = server_lock_path(current.pid) {
            let name = lock.as_os_str().as_bytes();
            let socket = OsStr::from_bytes(&name[..name.len() - b".lock".len()]);
            return Ok(Some(ServerAbove::Socket(PathBuf::from(socket))));
        }
        if let Some(socket) = reaper_socket(current.pid) {
            return Ok(Some(ServerAbove::Socket(socket)));
        }
        if current.parent < 1 {
            break;
        }
        pid = current.parent;
    }
    if !crate::faults::planted("cgroup-check-off")
        && let Some(cgroup) = cgroup_of("self")
        && cgroup_marked(&cgroup)
    {
        return Ok(Some(ServerAbove::MarkedCgroup(cgroup)));
    }
    Ok(None)
}

fn nearest_server(stream: &LocalStream) -> Option<(PathBuf, Option<i32>)> {
    let peer = stream.1?;
    if process_identity(peer.pid).ok() != Some(peer) {
        return None;
    }
    let mut pid = peer.parent;
    for _ in 0..256 {
        let current = process_identity(pid).ok()?;
        if let Some(lock) = server_lock_path(current.pid) {
            let name = lock.as_os_str().as_bytes();
            let socket = OsStr::from_bytes(&name[..name.len() - b".lock".len()]);
            return Some((PathBuf::from(socket), Some(current.pid)));
        }
        // A server's reaper, which holds what the server left behind after it ended.
        if let Some(socket) = reaper_socket(current.pid) {
            return Some((socket, None));
        }
        if current.parent < 1 {
            return None;
        }
        pid = current.parent;
    }
    None
}

fn private_directory(path: &Path, create: bool) -> io::Result<File> {
    if create {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| socket_folder_problem(path).unwrap_or(error))?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err(socket_folder_problem(path).unwrap_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "runtime directory must be owned and private")
        }));
    }
    Ok(file)
}
fn sidecar(socket: &Path, suffix: &str, create_parent: bool) -> io::Result<(File, CString)> {
    let parent = socket
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| io::Error::other("socket requires private parent directory"))?;
    let directory = private_directory(parent, create_parent)?;
    let mut name = socket
        .file_name()
        .ok_or_else(|| io::Error::other("invalid socket path"))?
        .to_os_string();
    name.push(suffix);
    let name =
        CString::new(name.as_bytes()).map_err(|_| io::Error::other("invalid socket path"))?;
    Ok((directory, name))
}
fn open_sidecar(directory: &File, name: &CString, flags: i32) -> io::Result<File> {
    use std::os::fd::FromRawFd;
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid() || meta.mode() & 0o7777 != 0o600 || meta.nlink() != 1
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe runtime file",
        ));
    }
    Ok(file)
}

/// Why a folder that holds Boltty's private files may not be used, and the command that fixes it; None when it may
/// be used. The folder must be a folder, belong to this user, and be writable by nobody else: by neither its group
/// nor other users, whether through its mode bits or an access ACL (which shows in the group bits as its mask).
fn folder_problem(path: &Path, meta: &fs::Metadata) -> Option<io::Error> {
    let shown = path.display().to_string();
    let quoted = shell_quoted(&shown);
    let message = if !meta.is_dir() {
        format!("{shown} is not a folder")
    } else if meta.uid() != uid() {
        let me = user_name(uid());
        format!(
            "{shown} belongs to {}, not to you ({me}); it must be your own folder: sudo chown {me} {quoted}",
            user_name(meta.uid())
        )
    } else if meta.mode() & 0o022 != 0 {
        writable_message(path)
    } else {
        return None;
    };
    Some(io::Error::new(io::ErrorKind::PermissionDenied, message))
}

/// That others can write to `path`, and the command that ends it.
fn writable_message(path: &Path) -> String {
    let shown = path.display().to_string();
    let quoted = shell_quoted(&shown);
    let mut message = format!("{shown} is writable by its group or other users; fix it with: chmod go-w {quoted}");
    if has_access_acl(path) {
        // chmod lowers the ACL's mask, which already takes the write away; this clears the entries as well.
        message.push_str(&format!(" (it also has an access ACL: setfacl -b {quoted} removes it)"));
    }
    message
}

/// How somebody else than this user and root can write to the settings file or folder `path`, with the command that
/// ends it; None when nobody can, or when nothing is there. A link counts as what it leads to. Two things that look open
/// are not: a group nobody else is in (`only_own_group`), as a umask of 002 leaves it, and a sticky folder of root's such
/// as /tmp, where nobody can replace another user's file. The planted `private-group-said` takes no group for private.
pub fn open_to_others(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let shown = path.display().to_string();
    if meta.uid() != uid() && meta.uid() != 0 {
        let me = user_name(uid());
        return Some(format!(
            "{shown} belongs to {}, not to you ({me}); fix it with: sudo chown {me} {}",
            user_name(meta.uid()),
            shell_quoted(&shown)
        ));
    }
    let shared_place = meta.uid() == 0 && meta.is_dir() && meta.mode() & 0o1000 != 0;
    if meta.mode() & 0o022 == 0 || shared_place {
        return None;
    }
    (!only_own_group_writes(path, &meta)).then(|| writable_message(path))
}

/// Whether nobody else can write to `path` although its group can: it is the group nobody but this user is in. With an ACL
/// the group's bit is the mask of its entries, which may name anybody. The planted `private-group-said` takes no group for
/// private.
fn only_own_group_writes(path: &Path, meta: &fs::Metadata) -> bool {
    meta.mode() & 0o022 == 0o020
        && only_own_group() == Some(meta.gid())
        && !has_access_acl(path)
        && !crate::faults::planted("private-group-said")
}

/// This user's primary group when nobody else is in it: it has no other member and is nobody else's primary group. Read
/// once, as groups change only with a new login.
fn only_own_group() -> Option<u32> {
    static GROUP: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *GROUP.get_or_init(|| {
        let gid = primary_group(uid())?;
        let others = group_members(gid)?.iter().any(|name| *name != user_name(uid()));
        let users = fs::read_to_string("/etc/passwd").ok()?;
        (!others && !others_primary_group(&users, uid(), gid)).then_some(gid)
    })
}

/// Whether `users`, the text of /etc/passwd, gives somebody else than `user` the primary group `group`.
fn others_primary_group(users: &str, user: u32, group: u32) -> bool {
    users.lines().any(|line| {
        let mut ids = line.split(':').skip(2).map(str::parse::<u32>);
        matches!((ids.next(), ids.next()), (Some(Ok(uid)), Some(Ok(gid))) if uid != user && gid == group)
    })
}

/// The primary group of user `id`.
fn primary_group(id: u32) -> Option<u32> {
    let mut buffer = vec![0 as libc::c_char; 4096];
    // SAFETY: an all-zero passwd is a valid value for getpwuid_r to fill in.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer refers to memory owned above, and the buffer's length is passed with it.
    let status = unsafe { libc::getpwuid_r(id, &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found) };
    (status == 0 && !found.is_null()).then_some(entry.pw_gid)
}

/// The names of the members the group `id` lists; None when they cannot be read, also when there are too many of them.
fn group_members(id: u32) -> Option<Vec<String>> {
    let mut buffer = vec![0 as libc::c_char; 1 << 16];
    // SAFETY: an all-zero group is a valid value for getgrgid_r to fill in.
    let mut entry: libc::group = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::group = std::ptr::null_mut();
    // SAFETY: every pointer refers to memory owned above, and the buffer's length is passed with it.
    let status = unsafe { libc::getgrgid_r(id, &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found) };
    if status != 0 || found.is_null() || entry.gr_mem.is_null() {
        return None;
    }
    let mut names = Vec::new();
    let mut member = entry.gr_mem;
    // SAFETY: getgrgid_r succeeded, so gr_mem is a list of NUL-terminated names in `buffer` that ends with a null.
    unsafe {
        while !(*member).is_null() {
            names.push(std::ffi::CStr::from_ptr(*member).to_string_lossy().into_owned());
            member = member.add(1);
        }
    }
    Some(names)
}

/// Why the folder `folder` may not hold a session server's socket, with what to do; None when it may, or when it does
/// not exist yet (whoever binds creates it, mode 0700). It must be a real folder (not a link), this user's, and
/// private (mode 0700: nobody else may enter it, so nobody else can swap what is in it).
fn socket_folder_problem(folder: &Path) -> Option<io::Error> {
    let shown = folder.display().to_string();
    let quoted = shell_quoted(&shown);
    let meta = match fs::symlink_metadata(folder) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => return Some(io::Error::new(error.kind(), format!("{shown}: {error}"))),
    };
    let message = if meta.file_type().is_symlink() {
        format!(
            "{shown} is a symbolic link; the socket's folder must be a real folder of your own: start Boltty with a \
             --socket in a real folder, or replace the link with one (mkdir -m 700 {quoted})"
        )
    } else if !meta.is_dir() {
        format!("{shown} is not a folder; move it away, or start Boltty with another --socket")
    } else if meta.uid() != uid() {
        format!(
            "{shown} belongs to another user ({}), not to you ({}); start Boltty with a --socket in a folder of your own",
            user_name(meta.uid()),
            user_name(uid())
        )
    } else if meta.mode() & 0o077 != 0 {
        format!(
            "{shown} is open to other users (mode {:o}); the socket's folder must be private: chmod 700 {quoted}",
            meta.mode() & 0o7777
        )
    } else {
        return None;
    };
    Some(io::Error::new(io::ErrorKind::PermissionDenied, message))
}

/// Why the thing at a socket path may be neither used nor replaced, with what to do; None when nothing is there or it
/// is a socket of this user's. Boltty never removes such a thing, so the message says to move it away.
fn socket_problem(path: &Path) -> Option<io::Error> {
    use std::os::unix::fs::FileTypeExt;
    let shown = path.display();
    let meta = fs::symlink_metadata(path).ok()?;
    let what = if meta.file_type().is_symlink() {
        "is a symbolic link, not a socket".to_owned()
    } else if !meta.file_type().is_socket() {
        "is not a socket".to_owned()
    } else if meta.uid() != uid() {
        format!("belongs to another user ({})", user_name(meta.uid()))
    } else {
        return None;
    };
    Some(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{shown} {what}; Boltty never removes it: move it away, or start Boltty with another --socket"),
    ))
}

/// Whether process `pid` still runs: it exists and has not ended (a process that ended and waits to be reaped
/// counts as ended, since it holds no lock or socket any more).
/// How many whole seconds process `pid` has run, from its start time in /proc; None when it is gone or unreadable.
pub fn process_seconds(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, tail) = stat.rsplit_once(')')?;
    let start = tail.split_whitespace().nth(19)?.parse::<f64>().ok()?;
    let uptime = fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse::<f64>().ok()?;
    // SAFETY: sysconf reads a constant of the running system and touches no memory of this process.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    (ticks > 0).then(|| (uptime - start / ticks as f64).max(0.0) as u64)
}

pub fn process_running(pid: u32) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    // The state follows the command name, which is in parentheses and may itself hold ") ".
    stat.rfind(')')
        .and_then(|end| stat[end + 1..].split_whitespace().next())
        .is_some_and(|state| state != "Z" && state != "X")
}

/// The systemd user unit this process is the main process of, if it is: the unit name from the process's cgroup, taken
/// only when systemd says it executed this very process (`SYSTEMD_EXEC_PID`), so a server a window started from
/// inside the window's own service never claims that service's name. Read once.
pub fn own_unit() -> Option<String> {
    static UNIT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    UNIT.get_or_init(|| {
        let executed = std::env::var("SYSTEMD_EXEC_PID").ok()?.parse::<u32>().ok()?;
        if executed != std::process::id() {
            return None;
        }
        unit_from_cgroup(&fs::read_to_string("/proc/self/cgroup").ok()?)
    })
    .clone()
}

/// The service unit named by the last folder of the cgroup v2 line (`0::/user.slice/.../name.service`).
fn unit_from_cgroup(text: &str) -> Option<String> {
    let path = text.lines().find_map(|line| line.strip_prefix("0::"))?;
    let name = path.rsplit('/').next()?;
    valid_unit_name(name).then(|| name.to_owned())
}

/// Whether `name` is a plain service unit name, safe to hand to systemctl as an argument: letters, digits and
/// `: _ . @ -` ending in `.service`, and not starting with `-`.
pub fn valid_unit_name(name: &str) -> bool {
    name.len() <= 256
        && name.ends_with(".service")
        && !name.starts_with(['-', '.'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '@' | '-'))
}

/// Runs `systemctl --user ARGS` and gives its output.
pub fn systemctl_user(args: &[&str]) -> io::Result<std::process::Output> {
    let mut command = std::process::Command::new("systemctl");
    command
        .arg("--user")
        .args(args)
        .stdin(std::process::Stdio::null());
    restore_open_files(&mut command);
    command.output()
}

/// Sends SIGTERM to process `pid`: how an older session server without `server_stop` is asked to stop, the same
/// stop its signal handler runs.
pub fn terminate(pid: u32) -> io::Result<()> {
    let pid = libc::pid_t::try_from(pid).map_err(|_| io::Error::other("pid out of range"))?;
    // SAFETY: kill only sends a signal; it takes no pointers.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether the socket at `path` is one an ended server left behind, which a new server may replace: a socket of this
/// user's in a private folder of this user's, whose connect is refused.
pub fn socket_is_stale(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return false;
    };
    if socket_folder_problem(parent).is_some() || socket_problem(path).is_some() {
        return false;
    }
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_socket())
        && matches!(UnixStream::connect(path), Err(e) if e.kind() == io::ErrorKind::ConnectionRefused)
}

/// A path as the user's shell takes it in a command a message suggests: as it is when it holds only plain
/// characters, else in single quotes by that shell's rules, so a fish user never pastes a wrongly quoted command.
fn shell_quoted(path: &str) -> String {
    crate::shell_quote::for_users_shell(path)
}

/// The login name of a user ID, or "user N" when the system has none for it.
fn user_name(id: u32) -> String {
    let mut buffer = vec![0 as libc::c_char; 4096];
    // SAFETY: an all-zero passwd is a valid value for getpwuid_r to fill in.
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer refers to memory owned above, and the buffer's length is passed with it.
    let status =
        unsafe { libc::getpwuid_r(id, &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found) };
    if status == 0 && !found.is_null() && !entry.pw_name.is_null() {
        // SAFETY: getpwuid_r succeeded, so pw_name points to a NUL-terminated name inside `buffer`.
        if let Ok(name) = unsafe { std::ffi::CStr::from_ptr(entry.pw_name) }.to_str() {
            return name.to_owned();
        }
    }
    format!("user {id}")
}

/// Whether the folder has an access ACL of its own (beyond its mode bits).
fn has_access_acl(path: &Path) -> bool {
    let (Ok(path), Ok(name)) = (CString::new(path.as_os_str().as_bytes()), CString::new("system.posix_acl_access"))
    else {
        return false;
    };
    // SAFETY: both strings are NUL-terminated; a null buffer of length 0 only asks for the attribute's size.
    unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) >= 0 }
}

// Existing configuration directories may be 0755. Require ownership, no
// group/other write permission, and no symlink; the state file itself is 0600.
fn config_directory(path: &Path, create: bool) -> io::Result<File> {
    if create {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    let dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| {
            // O_NOFOLLOW refuses a link with ELOOP (or ENOTDIR with O_DIRECTORY): say what it is and what to do.
            let link = fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
            if link {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!("{} is a symbolic link; it must be a real folder", path.display()),
                )
            } else {
                error
            }
        })?;
    let meta = dir.metadata()?;
    if let Some(problem) = folder_problem(path, &meta) {
        // A umask of 002 leaves the user's own group the write permission.
        let own = meta.is_dir() && meta.uid() == uid() && only_own_group_writes(path, &meta);
        if !own {
            return Err(problem);
        }
    }
    Ok(dir)
}

/// Open an existing owner-only regular state file without following symlinks.
pub fn read_private_file(path: &Path) -> io::Result<File> {
    let parent = path.parent().ok_or_else(|| io::Error::other("missing configuration directory"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("invalid state file"))?;
    let name = CString::new(name.as_bytes()).map_err(|_| io::Error::other("invalid state file"))?;
    open_sidecar(&config_directory(parent, false)?, &name, libc::O_RDONLY)
}

/// Create or validate a safe configuration directory without following symlinks.
pub fn create_private_directory(path: &Path) -> io::Result<()> {
    config_directory(path, true).map(|_| ())
}

/// Serialize new-server startup and restoration separately from server lifetime.
/// Keep this guard until startup/restore is complete. Never unlink its file.
pub struct StartupLock {
    _file: File,
}
impl StartupLock {
    pub fn acquire(socket: &Path) -> io::Result<Self> {
        let (directory, name) = sidecar(socket, ".startup.lock", true)?;
        let file = open_sidecar(&directory, &name, libc::O_RDWR | libc::O_CREAT)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                return Ok(Self { _file: file });
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::WouldBlock {
                return Err(error);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "startup lock timed out"));
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The lock file is permanent; unlinking it could create two lock domains.
/// Holds a shared lock on the file at `path` (created owner-only, never through a link) for as long as the returned
/// file lives, so other processes can tell that what it marks is in use.
pub fn hold_shared_lock(path: &Path) -> io::Result<File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    // SAFETY: the descriptor belongs to `file`, which outlives the call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

/// Whether some process holds a lock on the file at `path` now: an exclusive lock cannot be taken. A file that does
/// not exist, or cannot be opened, is not held.
pub fn lock_is_held(path: &Path) -> bool {
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
    else {
        return false;
    };
    // SAFETY: the descriptor belongs to `file`, which outlives the call; the lock, if taken, goes with it.
    let taken = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    !taken
}

/// The values of the environment variable `name` in every process whose environment this user may read
/// (`/proc/<pid>/environ`); processes of other users are skipped.
pub fn environment_values(name: &str) -> Vec<OsString> {
    let prefix = format!("{name}=");
    let Ok(processes) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut values = Vec::new();
    for process in processes.flatten() {
        let is_pid = process.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        if !is_pid {
            continue;
        }
        let Ok(environ) = fs::read(process.path().join("environ")) else {
            continue;
        };
        for entry in environ.split(|&byte| byte == 0) {
            if let Some(value) = entry.strip_prefix(prefix.as_bytes()) {
                values.push(OsStr::from_bytes(value).to_owned());
            }
        }
    }
    values
}

pub struct ServerLock {
    _file: File,
}
impl ServerLock {
    /// The lock's fd, for a server update to keep open (and so keep holding the lock) across its `exec`.
    pub fn raw_fd(&self) -> RawFd {
        self._file.as_raw_fd()
    }
    /// Takes over the lock an earlier build of this process kept open across an update. The lock is still held:
    /// a lock taken with flock belongs to the open file, which the `exec` kept.
    pub fn take_over(fd: RawFd) -> io::Result<Self> {
        // SAFETY: the fd was handed over for this lock alone and is owned by it from here on.
        let file = unsafe { File::from_raw_fd(fd) };
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { _file: file })
    }
    pub fn acquire(socket: &Path) -> io::Result<Self> {
        let (dir, name) = sidecar(socket, ".lock", true)?;
        let file = open_sidecar(&dir, &name, libc::O_RDWR | libc::O_CREAT)?;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { _file: file })
    }
}

/// Read or create the private capability. No error includes capability bytes.
pub fn owner_token(socket: &Path, create: bool) -> io::Result<String> {
    let (dir, name) = sidecar(socket, ".owner", create)?;
    // Serialize creation/read so a concurrent reader never sees a partially
    // written capability. The short-lived writer lock is independent of the
    // server instance lock (which remains held for the server's entire life).
    let (_, guard_name) = sidecar(socket, ".owner.lock", false)?;
    let guard = open_sidecar(
        &dir,
        &guard_name,
        libc::O_RDWR | if create { libc::O_CREAT } else { 0 },
    )?;
    let mode = if create { libc::LOCK_EX } else { libc::LOCK_SH };
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if unsafe { libc::flock(guard.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
            break;
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::WouldBlock {
            return Err(error);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "capability lock timed out",
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
    let mut file = match open_sidecar(&dir, &name, libc::O_RDONLY) {
        Ok(file) => file,
        Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
            let mut random = [0u8; 32];
            File::open("/dev/urandom")?.read_exact(&mut random)?;
            let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
            let mut file =
                open_sidecar(&dir, &name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
            file.write_all(token.as_bytes())?;
            file.sync_all()?;
            return Ok(token);
        }
        Err(e) => return Err(e),
    };
    if file.metadata()?.len() != 64 {
        return Err(io::Error::other("invalid owner capability file"));
    }
    let mut bytes = [0u8; 64];
    file.read_exact(&mut bytes)?;
    if !bytes.iter().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::other("invalid owner capability file"));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| io::Error::other("invalid owner capability file"))
}

pub fn default_socket() -> io::Result<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", uid())));
    socket_under(&runtime)
}

/// The runtime directory must be ours and writable by nobody else, so no other
/// user can replace `boltty/` inside it. Group search (mode 0710, used on some
/// systems) is allowed; Boltty's own directory must still be fully private.
fn socket_under(runtime: &Path) -> io::Result<PathBuf> {
    let meta = fs::metadata(runtime)?;
    if let Some(problem) = folder_problem(runtime, &meta) {
        return Err(problem);
    }
    let directory = runtime.join("boltty");
    private_directory(&directory, true)?;
    Ok(directory.join("server.sock"))
}

/// Create private input/observation files without following an existing link.
pub fn create_private_file(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
}

/// Replace this process while preserving its PID and ancestry.
pub fn exec_program(program: &Path, args: &[String]) -> io::Error {
    HelperCommand::new(program).args(args).exec()
}

pub fn spawn_server(exe: &Path, socket: &Path) -> io::Result<Child> {
    spawn_server_configured(exe, socket, None, false, Stdio::null())
}
/// Starts a session server in its own session; `stderr` is where it writes what goes wrong (see [`startup_reasons`]).
pub fn spawn_server_configured(
    exe: &Path,
    socket: &Path,
    config: Option<&Path>,
    post_ai: bool,
    stderr: Stdio,
) -> io::Result<Child> {
    let mut command = HelperCommand::new(exe);
    command
        .arg("--server")
        .arg("--socket")
        .arg(socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr);
    if let Some(path) = config { command.arg("--config").arg(path); }
    if post_ai { command.arg("--post-ai"); }
    unsafe {
        command.pre_exec(|| {
            restore_open_files_in_child();
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.spawn()
}
/// A file for a starting server's stderr, so its launcher can say why it stopped: an unnamed file in the temporary
/// folder (O_TMPFILE), private to this user and gone with its last handle. Returns the launcher's handle and the
/// server's end.
pub fn startup_reasons() -> io::Result<(File, Stdio)> {
    let folder = CString::new(std::env::temp_dir().as_os_str().as_bytes())
        .map_err(|_| io::Error::other("the temporary folder's path holds a NUL byte"))?;
    // SAFETY: `folder` is a valid NUL-terminated path; the returned descriptor is checked and then owned by the File.
    let fd = unsafe {
        libc::open(
            folder.as_ptr(),
            libc::O_TMPFILE | libc::O_RDWR | libc::O_CLOEXEC,
            0o600 as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened above and nothing else owns it.
    let file = unsafe { File::from_raw_fd(fd) };
    let server = file.try_clone()?;
    Ok((file, server.into()))
}
pub fn spawn_pipe(program: &OsStr, args: &[OsString]) -> io::Result<Child> {
    let mut command = HelperCommand::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    restore_open_files(&mut command);
    command.spawn()
}
pub fn spawn_ssh(host: &str) -> io::Result<Child> {
    if host.is_empty()
        || host.starts_with('-')
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid SSH host",
        ));
    }
    let args: Vec<OsString> = ["-T", "-oBatchMode=yes", "--", host, "boltty", "--stdio"]
        .iter()
        .map(OsString::from)
        .collect();
    spawn_pipe(OsStr::new("ssh"), &args)
}

/// Validate the process lifetime on both sides of the cwd read.
fn identity_cwd(identity: ProcessIdentity) -> Option<String> {
    if process_identity(identity.pid).ok() != Some(identity) {
        return None;
    }
    let path = fs::read_link(format!("/proc/{}/cwd", identity.pid)).ok()?;
    let path = path.to_str()?;
    // proc appends this suffix for deleted directories: it is not a usable path.
    if !Path::new(path).is_absolute() || path.ends_with(" (deleted)")
        || path.contains('\0') || process_identity(identity.pid).ok() != Some(identity)
    {
        return None;
    }
    Some(path.to_owned())
}

/// Decode only local file URLs. No DNS, filesystem lookup or guessed directory.
pub(crate) fn local_osc7_cwd(bytes: &[u8]) -> Option<String> {
    let url = std::str::from_utf8(bytes).ok()?.strip_prefix("file://")?;
    let (host, path) = url.split_once('/')?;
    // The planted fault `tab-uses-reported-folder` takes a folder reported for any host.
    let any_host = crate::faults::planted("tab-uses-reported-folder");
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") && !any_host {
        static HOST: OnceLock<Option<String>> = OnceLock::new();
        let local = HOST.get_or_init(|| {
            let mut bytes = [0u8; 256];
            if unsafe { libc::gethostname(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
                return None;
            }
            let end = bytes.iter().position(|b| *b == 0)?;
            std::str::from_utf8(&bytes[..end]).ok().map(str::to_owned)
        });
        if !local.as_ref().is_some_and(|local| host.eq_ignore_ascii_case(local)) {
            return None;
        }
    }
    // Reject credentials, ports, query/fragment components and raw controls.
    if host.contains(['@', ':', '%']) || path.contains(['?', '#'])
        || bytes.iter().any(|b| b.is_ascii_control())
    {
        return None;
    }
    let mut decoded = vec![b'/'];
    let mut bytes = path.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let hex = |b: u8| (b as char).to_digit(16).map(|n| n as u8);
            (hex(bytes.next()?)? << 4) | hex(bytes.next()?)?
        } else {
            byte
        });
    }
    let path = String::from_utf8(decoded).ok()?;
    if path.contains('\0') || !Path::new(&path).is_absolute() {
        return None;
    }
    Some(path)
}

/// Stop and reap a server child by its owned PID, allowing normal PTY cleanup.
pub fn stop_server(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    if unsafe { libc::kill(child.id() as i32, libc::SIGTERM) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.kill()?;
    child.wait()?;
    Ok(())
}

/// Saved command history: `$XDG_DATA_HOME/boltty/history.sqlite3`, or under
/// `$HOME/.local/share` when XDG_DATA_HOME is unset or empty.
pub fn history_path() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|home| PathBuf::from(home).join(".local/share")))?;
    data.is_absolute().then(|| data.join("boltty/history.sqlite3"))
}

/// Create the history directory (0700) and an empty owner-only file (0600) if missing.
/// An existing file keeps its bytes; only its mode is narrowed.
pub fn prepare_history_file(path: &Path) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("history file has no directory"))?;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    match fs::OpenOptions::new().write(true).create_new(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if fs::symlink_metadata(path)?.file_type().is_symlink() {
                return Err(io::Error::other("history file is a symbolic link"));
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        }
        Err(e) => Err(e),
    }
}

/// This machine's host name, or an empty string when the system has none.
pub fn host_name() -> String {
    let mut bytes = [0u8; 256];
    if unsafe { libc::gethostname(bytes.as_mut_ptr().cast(), bytes.len()) } != 0 {
        return String::new();
    }
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Process `pid`'s start time (one read of `/proc/<pid>/stat`), to tell it later from a process that got its pid;
/// None once it ended.
pub fn process_start(pid: u32) -> Option<u64> {
    process_identity(i32::try_from(pid).ok()?).ok().map(|identity| identity.start)
}

/// When a process of this boot with the start time `start` started, on the wall clock.
fn started_at(start: u64) -> Option<std::time::SystemTime> {
    // SAFETY: sysconf has no preconditions; clock_gettime writes only the timespec we own.
    let ticks = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok().filter(|ticks| *ticks > 0)?;
    let mut now: libc::timespec = unsafe { std::mem::zeroed() };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) } != 0 {
        return None;
    }
    let up = Duration::new(u64::try_from(now.tv_sec).ok()?, u32::try_from(now.tv_nsec).ok()?);
    let start = Duration::from_millis(start.saturating_mul(1000) / ticks);
    std::time::SystemTime::now().checked_sub(up.checked_sub(start)?)
}

/// When a process of this boot with the start time `start` started, in Unix milliseconds.
pub fn started_unix_ms(start: u64) -> Option<i64> {
    let since = started_at(start)?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

/// What tells one state of a file from the next without reading it: its inode, its size and when it was written.
pub type FileStamp = (u64, u64, i64, i64);

/// The stamp of the file at `path` itself, not of what a link there names. None when there is none.
pub fn file_stamp(path: &Path) -> Option<FileStamp> {
    use std::os::unix::fs::MetadataExt;
    let about = fs::symlink_metadata(path).ok()?;
    Some((about.ino(), about.size(), about.mtime(), about.mtime_nsec()))
}

/// What a running process wrote about itself into `path`, at most `most` bytes: only from a regular file of this user,
/// not through a link, written after the process with the start time `start` began. `NotFound` when there is no such
/// file or it is an older process's; `InvalidData` for one that is not read. Never waits (a FIFO is refused) and never
/// changes the file.
///
/// The planted `session-file-link-followed`, `session-file-any-owner`, `session-file-unbounded`,
/// `session-file-limit-too-low` and `stale-conversation-file` each leave out one of these rules.
pub fn read_process_file(path: &Path, most: u64, start: u64) -> io::Result<Vec<u8>> {
    use crate::faults::planted;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    let follow = if planted("session-file-link-followed") { 0 } else { libc::O_NOFOLLOW };
    let file = File::options().read(true).custom_flags(follow | libc::O_NONBLOCK | libc::O_NOCTTY).open(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound { e } else { refused("cannot be opened") }
    })?;
    let about = file.metadata()?;
    if !about.is_file() || (about.uid() != uid() && !planted("session-file-any-owner")) {
        return Err(refused("not a regular file of this user"));
    }
    // The clocks of the file system and of processes are coarse, and the wall clock may have been set a little since.
    let old = started_at(start).zip(about.modified().ok()).is_none_or(|(start, written)| written + Duration::from_secs(2) < start);
    if old && !planted("stale-conversation-file") {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let most = match () {
        () if planted("session-file-unbounded") => u64::MAX - 1,
        () if planted("session-file-limit-too-low") => most / 2,
        () => most,
    };
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(refused("too large"));
    }
    Ok(bytes)
}

/// This boot's id: a pid and start time name a process only together with it. None when it cannot be read.
pub fn boot_id() -> Option<String> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let id = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?.trim().to_owned();
        (!id.is_empty()).then_some(id)
    })
    .clone()
}

/// The user this process runs as.
pub fn user_id() -> u32 {
    uid()
}

/// Whether process `pid` belongs to the user this process runs as.
pub fn process_is_ours(pid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(format!("/proc/{pid}")).is_ok_and(|process| process.uid() == uid())
}

/// Whether process `pid`, started at `start`, still comes from the terminal whose program is `root`, by the rule a
/// connection is admitted with: it or a parent is in `root`'s group or session, or is `root`. The first read settles
/// the usual case, a process in the pane's session; only one that left it walks its parents.
pub fn still_under(pid: u32, start: u64, root: u32) -> bool {
    let (Ok(mut pid), Ok(root)) = (i32::try_from(pid), i32::try_from(root)) else { return false };
    let Ok(first) = process_identity(pid) else { return false };
    if first.start != start {
        return false;
    }
    let mut current = first;
    for _ in 0..256 {
        if current.group == root || current.session == root || current.pid == root {
            return true;
        }
        if current.parent < 1 {
            return false;
        }
        pid = current.parent;
        match process_identity(pid) {
            Ok(parent) => current = parent,
            Err(_) => return false,
        }
    }
    false
}

/// Soft open-files limit Boltty raises itself to, capped by the process's hard limit.
const OPEN_FILES_LIMIT: libc::rlim_t = 65_536;
static ORIGINAL_OPEN_FILES_SET: AtomicBool = AtomicBool::new(false);
static ORIGINAL_OPEN_FILES_CUR: AtomicU64 = AtomicU64::new(0);
static ORIGINAL_OPEN_FILES_MAX: AtomicU64 = AtomicU64::new(0);

fn open_files_target(cur: u64, max: u64) -> Option<u64> {
    let target = max.min(OPEN_FILES_LIMIT);
    (target > cur).then_some(target)
}

/// Raises this process's soft `RLIMIT_NOFILE` up to its hard limit (at most 65536), recording the original limit so
/// every child process spawned later can restore it. Does nothing when the planted `open-files-default` fault is set.
pub fn raise_open_files() {
    if crate::faults::open_files_default() {
        return;
    }
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `limit` is valid writable storage for `getrlimit`.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return;
    }
    let Some(target) = open_files_target(limit.rlim_cur, limit.rlim_max) else {
        return;
    };
    let raised = libc::rlimit {
        rlim_cur: target,
        rlim_max: limit.rlim_max,
    };
    // SAFETY: `raised` has `rlim_cur <= rlim_max` and does not raise the hard limit.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } == 0
        && !ORIGINAL_OPEN_FILES_SET.load(Ordering::Acquire)
    {
        ORIGINAL_OPEN_FILES_CUR.store(limit.rlim_cur, Ordering::Relaxed);
        ORIGINAL_OPEN_FILES_MAX.store(limit.rlim_max, Ordering::Relaxed);
        ORIGINAL_OPEN_FILES_SET.store(true, Ordering::Release);
    }
}

/// The `(soft, hard)` `RLIMIT_NOFILE` this process was started with, when [`raise_open_files`] raised it.
pub fn original_open_files() -> Option<(u64, u64)> {
    ORIGINAL_OPEN_FILES_SET.load(Ordering::Acquire).then(|| {
        (
            ORIGINAL_OPEN_FILES_CUR.load(Ordering::Relaxed),
            ORIGINAL_OPEN_FILES_MAX.load(Ordering::Relaxed),
        )
    })
}

/// Has a block of 1 MiB and more go back to the system the moment it is freed. glibc starts that way at 128 KiB, but each
/// large block that is freed raises the size, up to 32 MiB: a pane's output of 8 MiB, once let go of, would then stay with
/// the program. Called before the first thread starts. The planted fault `freed-output-kept` leaves glibc its own way.
pub fn give_back_large_blocks() {
    #[cfg(target_env = "gnu")]
    if !crate::faults::planted("freed-output-kept") {
        const LARGE: libc::c_int = 1024 * 1024;
        // SAFETY: mallopt only sets numbers of the allocator, and no other thread runs yet.
        unsafe {
            libc::mallopt(libc::M_MMAP_THRESHOLD, LARGE);
            // Setting one stops glibc from adapting both, so the end of a heap would go back at every 128 KiB freed.
            libc::mallopt(libc::M_TRIM_THRESHOLD, 2 * LARGE);
        }
    }
}

/// Gives memory the program has freed back to the system. glibc keeps what lies between blocks still in use; musl (the
/// static build) gives it back by itself.
pub fn give_back_freed_memory() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim has no preconditions and takes the allocator's own locks.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Restores the original `RLIMIT_NOFILE` inside a forked child before `exec`. Only reads atomics and calls
/// `setrlimit`, so it is safe to call from `CommandExt::pre_exec`.
pub fn restore_open_files_in_child() {
    if ORIGINAL_OPEN_FILES_SET.load(Ordering::Acquire) {
        let limit = libc::rlimit {
            rlim_cur: ORIGINAL_OPEN_FILES_CUR.load(Ordering::Relaxed),
            rlim_max: ORIGINAL_OPEN_FILES_MAX.load(Ordering::Relaxed),
        };
        // SAFETY: restoring a previously read limit with `rlim_cur <= rlim_max`.
        let _ = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) };
    }
}

/// Arranges for `command` to inherit the open-files limit this process was started with instead of the raised one.
pub fn restore_open_files(command: &mut HelperCommand) {
    if ORIGINAL_OPEN_FILES_SET.load(Ordering::Acquire) {
        // SAFETY: `restore_open_files_in_child` only reads atomics and calls `setrlimit`.
        unsafe {
            command.pre_exec(|| {
                restore_open_files_in_child();
                Ok(())
            });
        }
    }
}

/// The kernel's name for process `pid` (`/proc/<pid>/comm`), for naming a program in a question; None once it ended.
pub fn process_name(pid: u32) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|name| name.trim_end().to_owned())
}

#[cfg(test)]
mod runtime_directory_tests {
    use super::*;

    fn scratch(mode: u32) -> PathBuf {
        let base = std::env::temp_dir().join(format!("boltty-runtime-{}-{mode:o}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir(&base).unwrap();
        fs::set_permissions(&base, fs::Permissions::from_mode(mode)).unwrap();
        base
    }

    #[test]
    fn group_search_runtime_is_accepted_and_boltty_dir_is_private() {
        // Fedora with a 0710 /run/user/UID: seen on the developer's machine.
        let base = scratch(0o710);
        let socket = socket_under(&base).unwrap();
        assert_eq!(socket, base.join("boltty/server.sock"));
        assert_eq!(fs::metadata(base.join("boltty")).unwrap().mode() & 0o777, 0o700);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_unit_is_the_last_folder_of_the_cgroup() {
        let line = "0::/user.slice/user-1000.slice/app.slice/boltty-server.service\n";
        assert_eq!(unit_from_cgroup(line).as_deref(), Some("boltty-server.service"));
        // A scope (a terminal's or a session's) is no unit of ours, and cgroup v1 lines say nothing.
        assert_eq!(unit_from_cgroup("0::/user.slice/user-1000.slice/session-3.scope\n"), None);
        assert_eq!(unit_from_cgroup("12:cpu:/user.slice\n"), None);
        assert_eq!(unit_from_cgroup("0::/\n"), None);
    }

    #[test]
    fn a_unit_name_is_plain() {
        assert!(valid_unit_name("boltty-server.service"));
        assert!(valid_unit_name("boltty-server-gate-1234.service"));
        // A template instance carries an at sign.
        assert!(valid_unit_name(&format!("app-boltty{}autostart.service", '@')));
        for bad in ["boltty-server", "--now.service", ".hidden.service", "a b.service", "a/b.service", "a;b.service", ""] {
            assert!(!valid_unit_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn group_writable_runtime_is_refused() {
        let base = scratch(0o770);
        assert_eq!(socket_under(&base).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(!base.join("boltty").exists());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_others_can_write_to_is_named_with_its_fix() {
        let base = scratch(0o755);
        let file = base.join("config.xml");
        fs::write(&file, "x").unwrap();
        for path in [&base, &file] {
            let set = |mode| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
            set(0o755);
            assert_eq!(open_to_others(path), None);
            set(0o757);
            let shown = path.display();
            assert_eq!(
                open_to_others(path),
                Some(format!("{shown} is writable by its group or other users; fix it with: chmod go-w {shown}"))
            );
            set(0o755);
        }
        assert_eq!(open_to_others(&base.join("none")), None);
        // Root's sticky folder, where nobody replaces another user's file.
        assert_eq!(open_to_others(Path::new("/tmp")), None);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_primary_group_is_private_only_while_nobody_else_has_it() {
        let users = "root:x:0:0::/root:/bin/sh\nann:x:1000:1000::/home/ann:/bin/sh\nbob:x:1001:100::/home/bob:/bin/sh\n";
        assert!(!others_primary_group(users, 1000, 1000));
        assert!(others_primary_group(users, 1000, 100));
        assert!(others_primary_group(users, 1001, 1000));
        assert!(!others_primary_group("ann:x:1000\n\nbad", 1, 1000));
    }

    #[test]
    fn a_refused_folder_names_itself_and_its_fix() {
        let base = scratch(0o775);
        let shown = base.display();
        assert_eq!(
            socket_under(&base).unwrap_err().to_string(),
            format!("{shown} is writable by its group or other users; fix it with: chmod go-w {shown}")
        );
        // For the socket's folder no group is private; for saved files the user's own group is.
        assert_eq!(create_private_directory(&base).is_ok(), only_own_group() == Some(fs::metadata(&base).unwrap().gid()));
        fs::set_permissions(&base, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(
            create_private_directory(&base).unwrap_err().to_string(),
            format!("{shown} is writable by its group or other users; fix it with: chmod go-w {shown}")
        );
        fs::remove_dir_all(&base).unwrap();
        // A path a shell would split is quoted in the command, a quote in it escaped.
        let rules = std::env::var("SHELL").ok().and_then(|shell| crate::shell_quote::rules_of(&shell));
        let rules = rules.unwrap_or(crate::shell_quote::Rules::Posix);
        assert_eq!(shell_quoted("/tmp/my dir"), "'/tmp/my dir'");
        assert_eq!(shell_quoted("/tmp/it's"), crate::shell_quote::quote(rules, "/tmp/it's"));
        assert_eq!(shell_quoted("/run/user/1000"), "/run/user/1000");
    }

    #[test]
    fn open_files_target_respects_hard_limit_and_cap() {
        assert_eq!(open_files_target(1024, 1_048_576), Some(65_536));
        assert_eq!(open_files_target(1024, 4096), Some(4096));
        assert_eq!(open_files_target(65_536, 1_048_576), None);
        assert_eq!(open_files_target(1024, 1024), None);
        assert_eq!(open_files_target(100_000, 1_048_576), None);
    }
}

#[cfg(test)]
mod chain_tests {
    use super::*;
    use crate::program_resume::{Reports, Said};

    #[test]
    fn what_started_the_leader_never_counts_and_the_leaders_own_report_settles_it() {
        // A wrapper with a group of its own (5) started the leader (7), which started a child in its group (8).
        let known = [(5, 1, 5), (7, 5, 7), (8, 7, 7)];
        let look = |pid: i32| {
            let (pid, parent, group) = *known.iter().find(|(known, ..)| *known == pid)?;
            Some(ProcessIdentity { pid, parent, group, session: 5, start: 100 + u64::from(pid.unsigned_abs()) })
        };
        let chain = up_to_leader(look(8).unwrap(), &look);
        assert_eq!(chain, [(8, 108), (7, 107)]);
        let leader = [(7, 107)];
        let id = |said: Option<&Said>| match said {
            Some(Said::Command { argv, .. }) => argv.last().cloned(),
            _ => None,
        };
        // All three reported, each a conversation of its own.
        let reports = Reports::of(&[(5, 105, "wrapper"), (7, 107, "leader"), (8, 108, "child")]);
        assert_eq!(id(reports.said(&chain)).as_deref(), Some("leader"));
        assert_eq!(reports.said(&leader), reports.said(&chain));
        // Without one of its own the leader leaves it to its child; the wrapper still has no say.
        let reports = Reports::of(&[(5, 105, "wrapper"), (8, 108, "child")]);
        assert_eq!(reports.said(&leader), None);
        assert_eq!(id(reports.said(&chain)).as_deref(), Some("child"));
    }
}
