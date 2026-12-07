//! A count of the bytes passed through VT parsers, for the gates: with BOLTTY_PARSE_COUNT naming a file, every call
//! that feeds a chunk of a program's output to a terminal appends one line "<command_id> <bytes> <parser>" per parser
//! that walked those bytes ("grid" drives the screen, "observer" a second parser that reads shell marks). Bytes the
//! terminal makes up itself (the cursor moves after an image) are not counted. Builds without the `control-faults`
//! feature, and servers started without the variable, write nothing.

#[cfg(feature = "control-faults")]
static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> = std::sync::OnceLock::new();

/// Notes that `bytes` bytes of command `command`'s output went through parser `parser`.
pub(crate) fn note(command: &str, bytes: usize, parser: &str) {
    #[cfg(feature = "control-faults")]
    {
        use std::io::Write as _;
        if bytes == 0 {
            return;
        }
        let file = FILE.get_or_init(|| {
            let path = std::env::var_os("BOLTTY_PARSE_COUNT")?;
            std::fs::OpenOptions::new().create(true).append(true).open(path).ok().map(std::sync::Mutex::new)
        });
        if let Some(file) = file {
            // One write per line under the lock, so lines from different terminals never mix inside a line.
            let line = format!("{command} {bytes} {parser}\n");
            let _ = file.lock().unwrap().write_all(line.as_bytes());
        }
    }
    #[cfg(not(feature = "control-faults"))]
    let _ = (command, bytes, parser);
}

/// The size of the pieces a pane's output is fed in, for the gates: BOLTTY_GATE_FEED_CHUNK=N (1 to 65,536) makes the
/// server feed each pane's output in pieces of exactly N bytes, a shorter one only when the program pauses. None
/// without the variable, and always in builds without the `control-faults` feature.
pub(crate) fn feed_chunk() -> Option<usize> {
    #[cfg(feature = "control-faults")]
    {
        static CHUNK: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        *CHUNK.get_or_init(|| {
            std::env::var("BOLTTY_GATE_FEED_CHUNK").ok()?.parse().ok().filter(|n| (1..=65_536).contains(n))
        })
    }
    #[cfg(not(feature = "control-faults"))]
    None
}
