//! Planted faults for the Document's gates (`scripts/editor/gate_document.py`). Built only with the feature
//! `faults`, and then on only when `BOLTTY_EDIT_FAULT` names one; every other build has none.

/// Whether the planted fault `name` is on.
#[cfg(feature = "faults")]
pub(crate) fn on(name: &str) -> bool {
    use std::sync::OnceLock;
    static CHOSEN: OnceLock<Option<String>> = OnceLock::new();
    CHOSEN
        .get_or_init(|| std::env::var("BOLTTY_EDIT_FAULT").ok())
        .as_deref()
        == Some(name)
}

/// Whether the planted fault `name` is on: never, without the feature `faults`.
#[cfg(not(feature = "faults"))]
pub(crate) fn on(_name: &str) -> bool {
    false
}
