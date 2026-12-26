// Added by the Boltty project; see FORK.md in this crate.
//! Faults the gates plant in the terminal grid, to show each check fails when the behaviour it checks is broken. A build
//! with the `faults` feature reads the fault's name from BOLTTY_CONTROL_FAULT; a build without it has none.

/// Whether the fault `name` is planted.
#[cfg(feature = "faults")]
pub(crate) fn planted(name: &str) -> bool {
    static FAULT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAULT.get_or_init(|| std::env::var("BOLTTY_CONTROL_FAULT").ok()).as_deref() == Some(name)
}

/// Whether the fault `name` is planted: never, in a build without the `faults` feature.
#[cfg(not(feature = "faults"))]
pub(crate) fn planted(_name: &str) -> bool {
    false
}
