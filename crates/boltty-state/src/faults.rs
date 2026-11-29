//! Planted faults for the gates: `BOLTTY_STATE_FAULT` names one (or `BOLTTY_CONTROL_FAULT`, which the window's gates
//! set), read only in a build with the `faults` feature.

/// Whether the gate planted the fault of this name.
#[cfg(feature = "faults")]
pub(crate) fn planted(name: &str) -> bool {
    static FAULT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAULT
        .get_or_init(|| std::env::var("BOLTTY_STATE_FAULT").or_else(|_| std::env::var("BOLTTY_CONTROL_FAULT")).ok())
        .as_deref()
        == Some(name)
}

#[cfg(not(feature = "faults"))]
pub(crate) fn planted(_name: &str) -> bool {
    false
}
