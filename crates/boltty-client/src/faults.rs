//! Faults the gates plant in the commands, to show each check fails when the behaviour it checks is broken. A build
//! with the `control-faults` feature reads the name from BOLTTY_CONTROL_FAULT; any other build has none.

#[cfg(feature = "control-faults")]
static PLANTED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// The fault planted in this process, if any.
#[derive(Clone, Copy, Default)]
pub struct Faults(Option<&'static str>);

impl Faults {
    /// The fault BOLTTY_CONTROL_FAULT names, in builds with `control-faults`.
    #[cfg(feature = "control-faults")]
    pub fn from_environment() -> Self {
        Self(
            PLANTED
                .get_or_init(|| std::env::var("BOLTTY_CONTROL_FAULT").ok())
                .as_deref(),
        )
    }

    /// No fault: this build plants none.
    #[cfg(not(feature = "control-faults"))]
    pub fn from_environment() -> Self {
        Self::default()
    }

    /// Whether the planted fault is `name`.
    pub fn is(self, name: &str) -> bool {
        self.0 == Some(name)
    }
}
