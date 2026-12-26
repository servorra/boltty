//! What Boltty's programs share as clients of the session server: connecting to it or starting it, stopping it,
//! starting an agent in a pane, and where the programs themselves are. Nothing here draws or links a window toolkit.

pub mod agent_launch;
pub mod askpass;
pub mod faults;
pub mod instance;
/// The lanes to a remote session server now live beside the client that runs over them.
pub use boltty_api::lanes;
pub mod lifecycle;
pub mod programs;
pub mod remote;
pub mod runs;
pub mod servers;
pub mod session;
pub mod window_tools;

use boltty_state::{config, layout_store, platform};

/// The name of this build, as `git describe` gives it (see build.rs).
pub const BUILD_VERSION: &str = env!("BOLTTY_BUILD_VERSION");
/// The newest release (`X.Y.Z`) this build is or builds on: the release whose programs can be downloaded for it.
pub const RELEASE_VERSION: &str = env!("BOLTTY_RELEASE_VERSION");
