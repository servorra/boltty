//! Faults the gates plant in the session server, to show each check fails when the behaviour it checks is broken.
//! The window binary names them (its `control-faults` build reads BOLTTY_CONTROL_FAULT) and plants them here before
//! the server starts; a build without the `control-faults` feature has none, and every check below is `false`.

#[cfg(feature = "control-faults")]
static PLANTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Plants the fault `name` for this process (the first call wins). Without the feature it does nothing.
pub fn plant(name: &str) {
    #[cfg(feature = "control-faults")]
    let _ = PLANTED.set(name.to_owned());
    #[cfg(not(feature = "control-faults"))]
    let _ = name;
}

/// The session server counts owner-eligible connections against the agents' limit of 32 too, as it once did, so a
/// window with many tabs cannot open them all.
pub fn owners_count_as_agents() -> bool {
    planted("owners-count-as-agents")
}

/// Whether the fault `name` is planted.
pub(crate) fn planted(name: &str) -> bool {
    #[cfg(feature = "control-faults")]
    return PLANTED.get().is_some_and(|planted| planted == name);
    #[cfg(not(feature = "control-faults"))]
    {
        let _ = name;
        false
    }
}
