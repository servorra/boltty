//! `boltty-gui +logo [--config PATH] [--then PROGRAM [ARGUMENT...]]`: Boltty's logo drawn with block characters in
//! the terminal. No window opens.
//!
//! The 40 column logo shows when the terminal has at least 40 columns and 20 rows, else the 20 column one when it has
//! at least 20 columns, else nothing; one empty line goes before and after it. Its colours come from the terminal's
//! own palette: the bolt's upper arm in bright yellow (11), the rest of the bolt in yellow (3), the tile in bright black
//! (8) and the cursor in the text colour. With `NO_COLOR` set, or when the output is not a terminal, the art's plain
//! characters are printed and nothing moves.
//!
//! On a terminal the logo plays once, in 2.6 seconds, and ends on the still picture: the bolt starts unpowered, a charge
//! runs down it and leaves it lit, sparks jump at the tip and the cursor lights, a second pulse runs down, and the
//! cursor blinks twice and stays on. The front of the charge is the text colour in a dark theme and a gap that lets the
//! ground through in a light one, or where the appearance is not known: Boltty's session server tells its panes with
//! `BOLTTY_APPEARANCE`. The picture is redrawn only when it changes, about 40 times in all.
//!
//! A key ends the sequence at once on the still picture, and is not read: the terminal is taken out of line mode only
//! to see that input is waiting, so the key stays queued for whatever reads next. Ctrl+C and a size change end it the
//! same way. With Boltty's Animations setting off the still picture shows at once.
//!
//! `--then PROGRAM ...` runs PROGRAM in this process once the logo is done: the session server starts a first-start tab
//! as `+logo --then <the shell's own command>`, so the shell keeps Boltty's shell integration and the logo is ordinary
//! output above its first prompt.

use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use crate::control_record::Faults;

/// The two drawings, every line as wide as its name says.
const ART_40: &str = include_str!("../../../assets/brand/ascii-logo-40.txt");
const ART_20: &str = include_str!("../../../assets/brand/ascii-logo-20.txt");

/// The sequence's times in milliseconds: the charge runs from the bolt's top row to its tip between the two `CHARGE`
/// times, sparks show from the first to the third `SPARKS` time (their second spread from the second), the pulse is a
/// second, two row front, and the cursor is lit in the `CURSOR` spans. The still picture follows at `END`.
const CHARGE: (u32, u32) = (100, 1000);
const SPARKS: (u32, u32, u32) = (1000, 1150, 1300);
const PULSE: (u32, u32) = (1400, 1900);
const CURSOR: [(u32, u32); 3] = [(1000, 1500), (1850, 2200), (2550, u32::MAX)];
const END: u32 = 2600;
/// How often the picture is looked at while it plays.
const STEP: u32 = 33;

/// The palette colours, as SGR codes: bright yellow (11), yellow (3), bright black (8) and the text colour.
const UPPER: &str = "93";
const LOWER: &str = "33";
const TILE: &str = "90";
const TEXT: &str = "39";

/// Where one drawing's parts are, its rows counted from 0 at the tile's top.
struct Parts {
    art: &'static str,
    width: usize,
    /// The cursor: its row and column and everything right of and below them.
    cursor: (usize, usize),
    /// Rows above this one are the bolt's upper arm.
    upper: usize,
    /// The bolt's top row and its tip's row.
    bolt: (usize, usize),
    /// The two spreads of sparks around the tip: (row, column, character), each in a cell the art leaves blank.
    sparks: [&'static [(usize, usize, char)]; 2],
}

const LARGE: Parts = Parts {
    art: ART_40,
    width: 40,
    cursor: (13, 20),
    upper: 7,
    bolt: (2, 15),
    sparks: [
        &[(15, 9, '·'), (15, 13, '·'), (16, 10, '╱'), (16, 12, '╲')],
        &[(15, 7, '·'), (15, 15, '·'), (16, 8, '∙'), (16, 14, '∙')],
    ],
};

const SMALL: Parts = Parts {
    art: ART_20,
    width: 20,
    cursor: (7, 11),
    upper: 4,
    bolt: (1, 7),
    sparks: [&[(7, 5, '╱'), (7, 8, '╲')], &[(7, 3, '∙'), (7, 10, '∙')]],
};

/// What a cell of the art belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Tile,
    Cursor,
    Upper,
    Lower,
}

/// How a cell looks at one moment of the sequence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    /// As in the still picture.
    Lit,
    /// Unpowered, in bright black.
    Off,
    /// The front of the charge or the pulse, in the text colour.
    Front,
    /// Not drawn: the ground shows through.
    Blank,
}

impl Parts {
    /// The drawing for a terminal of `cols` by `rows` cells, if one fits. The planted fault `logo-picks-40` takes
    /// the large one whatever the size.
    fn fitting(cols: usize, rows: usize, faults: Faults) -> Option<&'static Parts> {
        if faults.is("logo-picks-40") || (cols >= 40 && rows >= 20) {
            Some(&LARGE)
        } else if cols >= 20 {
            Some(&SMALL)
        } else {
            None
        }
    }

    fn lines(&self) -> Vec<Vec<char>> {
        self.text()
            .lines()
            .map(|line| line.chars().collect())
            .collect()
    }

    /// The art as drawn: the file's own, unless the planted `logo-wrong-art` changes it.
    fn text(&self) -> String {
        if WRONG_ART.load(Ordering::Relaxed) {
            self.art.replace('▛', "▙")
        } else {
            self.art.to_owned()
        }
    }

    fn role(&self, row: usize, col: usize, ch: char) -> Role {
        if "╭╮╰╯─│".contains(ch) {
            Role::Tile
        } else if row >= self.cursor.0 && col >= self.cursor.1 {
            Role::Cursor
        } else if row < self.upper {
            Role::Upper
        } else {
            Role::Lower
        }
    }

    /// The row a front that runs from the bolt's top over `extra` more rows has reached at `t`, while it runs.
    fn front_row(&self, (from, to): (u32, u32), extra: usize, t: u32) -> Option<usize> {
        let rows = self.bolt.1 - self.bolt.0 + 1 + extra;
        (t >= from && t < to)
            .then(|| self.bolt.0 + ((t - from) as usize * rows) / (to - from) as usize)
    }

    /// How a cell in `row` with `role` looks `t` milliseconds in; `dark` says whether the front is drawn.
    fn look(&self, role: Role, row: usize, t: u32, dark: bool) -> Look {
        let front = if dark { Look::Front } else { Look::Blank };
        match role {
            Role::Tile => Look::Lit,
            Role::Cursor if CURSOR.iter().any(|&(from, to)| t >= from && t < to) => Look::Lit,
            Role::Cursor => Look::Blank,
            Role::Upper | Role::Lower => {
                if t < CHARGE.0 {
                    return Look::Off;
                }
                if let Some(charge) = self.front_row(CHARGE, 0, t) {
                    return match row.cmp(&charge) {
                        std::cmp::Ordering::Less => Look::Lit,
                        std::cmp::Ordering::Equal => front,
                        std::cmp::Ordering::Greater => Look::Off,
                    };
                }
                match self.front_row(PULSE, 1, t) {
                    Some(pulse) if row == pulse || row + 1 == pulse => front,
                    _ => Look::Lit,
                }
            }
        }
    }

    /// The sparks shown at `t`, if any.
    fn sparks_at(&self, t: u32) -> &'static [(usize, usize, char)] {
        if t < SPARKS.0 || t >= SPARKS.2 {
            &[]
        } else if t < SPARKS.1 {
            self.sparks[0]
        } else {
            self.sparks[1]
        }
    }

    /// The picture at `t` milliseconds (None: the still picture), one string per line, with SGR colours when `colour`.
    fn picture(&self, t: Option<u32>, dark: bool, colour: bool) -> Vec<String> {
        let mut lines = self.lines();
        let sparks = t.map_or(&[][..], |t| self.sparks_at(t));
        let mut out = Vec::with_capacity(lines.len());
        for (row, line) in lines.iter_mut().enumerate() {
            let mut text = String::new();
            let mut current: Option<&str> = None;
            for (col, &ch) in line.iter().enumerate() {
                let spark = sparks
                    .iter()
                    .find(|&&(r, c, _)| r == row && c == col)
                    .map(|&(_, _, s)| s);
                let role = self.role(row, col, ch);
                let (shown, sgr) = match spark {
                    Some(s) => (s, Some(UPPER)),
                    None if ch == ' ' => (' ', None),
                    None => match t.map_or(Look::Lit, |t| self.look(role, row, t, dark)) {
                        Look::Blank => (' ', None),
                        Look::Off => (ch, Some(TILE)),
                        Look::Front => (ch, Some(TEXT)),
                        Look::Lit => (
                            ch,
                            Some(match role {
                                Role::Tile => TILE,
                                Role::Cursor => TEXT,
                                Role::Upper if SWAPPED.load(Ordering::Relaxed) => LOWER,
                                Role::Lower if SWAPPED.load(Ordering::Relaxed) => UPPER,
                                Role::Upper => UPPER,
                                Role::Lower => LOWER,
                            }),
                        ),
                    },
                };
                if colour && sgr.is_some() && sgr != current {
                    text.push_str(&format!("\x1b[{}m", sgr.unwrap_or(TEXT)));
                    current = sgr;
                }
                text.push(shown);
            }
            if colour && current.is_some() {
                text.push_str("\x1b[0m");
            }
            out.push(text);
        }
        out
    }

    /// Every picture the sequence shows, one per change, the still picture last.
    #[cfg(test)]
    fn frames(&self, dark: bool) -> Vec<Vec<String>> {
        let mut seen: Vec<Vec<String>> = Vec::new();
        for t in (0..END).step_by(STEP as usize) {
            let now = self.picture(Some(t), dark, true);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        let still = self.picture(None, dark, true);
        if seen.last() != Some(&still) {
            seen.push(still);
        }
        seen
    }
}

/// Set by the signal handlers: Ctrl+C or a size change ends the sequence.
static STOP: AtomicBool = AtomicBool::new(false);

/// The planted faults that change the picture itself, set once before anything is drawn: `logo-colours-swapped`
/// colours the bolt's two parts the other way round, `logo-wrong-art` draws the bolt's edge with other blocks.
static SWAPPED: AtomicBool = AtomicBool::new(false);
static WRONG_ART: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// The terminal's size in cells, if stdout is one.
fn terminal_size() -> Option<(usize, usize)> {
    // SAFETY: TIOCGWINSZ writes one winsize into the struct it is given, which lives for the call.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &raw mut size) };
    (done == 0 && size.ws_col > 0).then(|| (usize::from(size.ws_col), usize::from(size.ws_row)))
}

/// stdin out of line mode and echo, so a waiting key can be seen without reading it; the old settings come back when
/// this is dropped. `TCSANOW`, never a flush: a key typed already stays queued.
struct KeyWatch(Option<libc::termios>);

impl KeyWatch {
    fn start() -> Self {
        if !io::stdin().is_terminal() {
            return KeyWatch(None);
        }
        // SAFETY: tcgetattr fills the termios it is given; tcsetattr reads one. Both act on stdin, a terminal.
        unsafe {
            let mut old: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &raw mut old) != 0 {
                return KeyWatch(None);
            }
            let mut watching = old;
            watching.c_lflag &= !(libc::ICANON | libc::ECHO);
            if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const watching) != 0 {
                return KeyWatch(None);
            }
            KeyWatch(Some(old))
        }
    }

    /// Waits up to `wait` for a key; true when one is waiting (it is left unread, unless the planted
    /// `logo-reads-key` reads it).
    fn key_within(&self, wait: Duration, faults: Faults) -> bool {
        if self.0.is_none() {
            std::thread::sleep(wait);
            return false;
        }
        let mut watched = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: libc::POLLIN,
            revents: 0,
        };
        let millis = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: poll reads one pollfd and writes its revents; the struct lives for the call.
        let ready = unsafe { libc::poll(&raw mut watched, 1, millis) } > 0
            && watched.revents & libc::POLLIN != 0;
        if ready && faults.is("logo-reads-key") {
            let mut byte = [0u8; 16];
            // SAFETY: read writes at most the buffer's length into it.
            let _ = unsafe { libc::read(libc::STDIN_FILENO, byte.as_mut_ptr().cast(), byte.len()) };
        }
        ready
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        if let Some(old) = &self.0 {
            // SAFETY: puts back the settings read in `start`, on the same terminal.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, old) };
        }
    }
}

/// Catches Ctrl+C and a size change for the time the sequence plays; the old handlers come back when this is dropped.
struct Signals(Vec<(libc::c_int, libc::sigaction)>);

impl Signals {
    fn catch() -> Self {
        let mut old = Vec::new();
        for signal in [libc::SIGINT, libc::SIGWINCH] {
            // SAFETY: a plain handler that only stores to an atomic; sigaction reads `ours` and fills `before`.
            unsafe {
                let mut ours: libc::sigaction = std::mem::zeroed();
                ours.sa_sigaction = stop as extern "C" fn(libc::c_int) as libc::sighandler_t;
                libc::sigemptyset(&raw mut ours.sa_mask);
                let mut before: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, &raw const ours, &raw mut before) == 0 {
                    old.push((signal, before));
                }
            }
        }
        Signals(old)
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for (signal, before) in &self.0 {
            // SAFETY: puts back the handler sigaction returned for this signal.
            unsafe { libc::sigaction(*signal, before, std::ptr::null_mut()) };
        }
    }
}

/// What `+logo` was asked for.
struct Options {
    config: Option<PathBuf>,
    then: Vec<OsString>,
}

fn options(args: &[OsString]) -> Result<Options, String> {
    let mut options = Options {
        config: None,
        then: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.to_str() {
            Some("--config") => {
                options.config = Some(PathBuf::from(rest.next().ok_or("--config needs a path")?));
            }
            Some("--then") => {
                options.then = rest.by_ref().cloned().collect();
                if options.then.is_empty() {
                    return Err("--then needs a program".into());
                }
            }
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }
    Ok(options)
}

/// Whether Boltty's settings file has the Animations setting on (it is, when the file cannot be read). The path is
/// always given, so reading it never migrates an old settings file as the window's own start does.
fn animations_on(config: Option<&PathBuf>) -> bool {
    config
        .cloned()
        .or_else(boltty_state::platform::settings_path)
        .and_then(|path| boltty_state::config::Config::load(Some(&path)).ok())
        .is_none_or(|config| config.animations)
}

/// Draws the logo, then runs `--then`'s program if one was given.
pub fn run(args: &[OsString]) -> ExitCode {
    let options = match options(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("boltty-gui +logo: {message}");
            return ExitCode::from(2);
        }
    };
    let faults = Faults::from_environment();
    SWAPPED.store(faults.is("logo-colours-swapped"), Ordering::Relaxed);
    WRONG_ART.store(faults.is("logo-wrong-art"), Ordering::Relaxed);
    if let Err(error) = draw(&options, faults) {
        eprintln!("boltty-gui +logo: {error}");
    }
    let Some((program, rest)) = options.then.split_first() else {
        return ExitCode::SUCCESS;
    };
    if faults.is("logo-no-then") {
        return ExitCode::SUCCESS;
    }
    let error = Command::new(program).args(rest).exec();
    eprintln!(
        "boltty-gui +logo: starting {}: {error}",
        program.to_string_lossy()
    );
    ExitCode::from(127)
}

fn draw(options: &Options, faults: Faults) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let terminal = out.is_terminal();
    let no_colour = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    let colour = (terminal && !no_colour) || faults.is("logo-always-colour");
    // A pipe or a file has no size: it gets the large drawing.
    let parts = match terminal_size() {
        Some((cols, rows)) => match Parts::fitting(cols, rows, faults) {
            Some(parts) => parts,
            None => return Ok(()),
        },
        None => &LARGE,
    };
    debug_assert!(parts.lines().iter().all(|line| line.len() == parts.width));
    if !colour {
        let mut text = String::from("\n");
        for line in parts.text().lines() {
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
        return out.write_all(text.as_bytes()).and_then(|()| out.flush());
    }
    let dark = std::env::var("BOLTTY_APPEARANCE").as_deref() == Ok("dark")
        && !faults.is("logo-appearance-ignored");
    let still = parts.picture(None, dark, true);
    let animate = terminal
        && (animations_on(options.config.as_ref()) || faults.is("logo-ignores-animations"));
    out.write_all(b"\n")?;
    if animate {
        play(&mut out, parts, dark, faults)?;
    }
    for line in &still {
        writeln!(out, "{line}")?;
    }
    out.write_all(b"\n")?;
    out.flush()
}

/// Plays the sequence and leaves the cursor on the line where the still picture starts.
fn play(out: &mut impl Write, parts: &Parts, dark: bool, faults: Faults) -> io::Result<()> {
    let height = parts.lines().len();
    let keys = KeyWatch::start();
    let signals = Signals::catch();
    STOP.store(false, Ordering::SeqCst);
    out.write_all(b"\x1b[?25l")?;
    let started = Instant::now();
    let mut shown: Option<Vec<String>> = None;
    loop {
        let mut t = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        // The planted fault `logo-never-stops` plays the sequence again and again until a key or a signal.
        if faults.is("logo-never-stops") {
            t %= END;
        }
        if t >= END || STOP.load(Ordering::SeqCst) {
            break;
        }
        // Drawn again only when the picture changed.
        let wanted = parts.picture(Some(t), dark, true);
        if shown.as_ref() != Some(&wanted) {
            if shown.is_some() {
                write!(out, "\x1b[{height}A\r")?;
            }
            for line in &wanted {
                writeln!(out, "{line}\x1b[K")?;
            }
            out.flush()?;
            shown = Some(wanted);
        }
        let next = (t / STEP + 1) * STEP;
        if keys.key_within(
            Duration::from_millis(u64::from(next.saturating_sub(t).max(1))),
            faults,
        ) {
            break;
        }
    }
    if shown.is_some() {
        write!(out, "\x1b[{height}A\r")?;
    }
    // The planted fault `logo-cursor-left-hidden` leaves the terminal's cursor hidden.
    if !faults.is("logo-cursor-left-hidden") {
        out.write_all(b"\x1b[?25h")?;
    }
    drop(signals);
    drop(keys);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both drawings are as wide as their names say, and the still picture without colour is the file itself.
    #[test]
    fn still_without_colour_is_the_art() {
        for parts in [&LARGE, &SMALL] {
            assert!(parts.lines().iter().all(|line| line.len() == parts.width));
            let plain = parts.picture(None, true, false);
            assert_eq!(
                plain,
                parts.art.lines().map(str::to_owned).collect::<Vec<_>>()
            );
        }
    }

    /// The sizes each drawing needs: 40 columns and 20 rows for the large one, 20 columns for the small one.
    #[test]
    fn fitting_sizes() {
        assert_eq!(
            Parts::fitting(40, 20, Faults::default()).map(|p| p.width),
            Some(40)
        );
        assert_eq!(
            Parts::fitting(80, 19, Faults::default()).map(|p| p.width),
            Some(20)
        );
        assert_eq!(
            Parts::fitting(39, 50, Faults::default()).map(|p| p.width),
            Some(20)
        );
        assert_eq!(
            Parts::fitting(20, 1, Faults::default()).map(|p| p.width),
            Some(20)
        );
        assert!(Parts::fitting(19, 50, Faults::default()).is_none());
    }

    /// The still picture's colours: upper arm 93, the rest of the bolt 33, the tile 90, the cursor 39, nothing else.
    #[test]
    fn still_colours() {
        let still = LARGE.picture(None, true, true).join("\n");
        let codes: std::collections::BTreeSet<&str> = still
            .split("\x1b[")
            .skip(1)
            .map(|part| part.split('m').next().unwrap_or(""))
            .collect();
        assert_eq!(codes, ["0", "33", "39", "90", "93"].into_iter().collect());
        assert!(LARGE.picture(None, true, true)[2].contains("\x1b[93m▗▄▄▄▄▄▄▄▄▄▖"));
    }

    /// The sequence changes about 40 times and ends on the still picture; in a light theme no front is drawn.
    #[test]
    fn frames_end_on_the_still_picture() {
        for dark in [true, false] {
            let frames = LARGE.frames(dark);
            assert!((30..=50).contains(&frames.len()), "{} frames", frames.len());
            assert_eq!(frames.last(), Some(&LARGE.picture(None, dark, true)));
        }
        let light = LARGE.picture(Some(560), false, true).join("");
        assert!(!light.contains("\x1b[39m▗") && !light.contains("\x1b[39m█"));
        let dark = LARGE.picture(Some(560), true, true).join("");
        assert!(dark.contains("\x1b[39m"));
    }
}
