//! Planted faults for the gates (feature `faults`, variable BOLTTY_CONTROL_FAULT). Without the feature none is ever set.

/// Whether the gates planted the fault `name`.
#[cfg(feature = "faults")]
pub fn planted(name: &str) -> bool {
    use std::sync::OnceLock;
    static FAULT: OnceLock<String> = OnceLock::new();
    FAULT.get_or_init(|| std::env::var("BOLTTY_CONTROL_FAULT").unwrap_or_default()) == name
}

/// Whether the gates planted the fault `name`: never, in a build without the `faults` feature.
#[cfg(not(feature = "faults"))]
pub fn planted(_name: &str) -> bool {
    false
}
