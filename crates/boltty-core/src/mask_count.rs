//! A count of the bytes pushed through the masker, for the gates: with BOLTTY_MASK_COUNT naming a file, every
//! `Masker::push` appends one line "<tab_id> <bytes> <site>" to it. The site says which path masked the bytes:
//! "output-command" for a command's output stream, "read" for a read that masks text on demand (its tab is "-").
//! Builds without the `control-faults` feature, and servers started without the variable, write nothing.

#[cfg(feature = "control-faults")]
static FILE: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> =
    std::sync::OnceLock::new();

/// Notes one push of `bytes` bytes through the masker for tab `tab` at `site`.
pub(crate) fn note(tab: &str, bytes: usize, site: &str) {
    #[cfg(feature = "control-faults")]
    {
        use std::io::Write as _;
        let file = FILE.get_or_init(|| {
            let path = std::env::var_os("BOLTTY_MASK_COUNT")?;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
                .map(std::sync::Mutex::new)
        });
        if let Some(file) = file {
            // One write per line under the lock, so lines from different tabs never mix inside a line.
            let line = format!("{tab} {bytes} {site}\n");
            let _ = file.lock().unwrap().write_all(line.as_bytes());
        }
    }
    #[cfg(not(feature = "control-faults"))]
    let _ = (tab, bytes, site);
}
