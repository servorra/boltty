//! A server's profile and who may drive it.
//!
//! A server is Full (everything) or Light: sessions, attach, capture, send and wait, `run`, logs, update handover and
//! restore, with AI help, the agent API, Blocks and agent cards off. Light holds the AI features switch on as the
//! command line's `--post-ai` does, and no window can lift it; the owner's AI help and agent requests are refused with
//! [`Engine::light_reason`]. `main`'s profile is the config's top-level `profile` (Full by default), another
//! instance's the `profile` of its entry (Light by default), and `profile_set` switches a running server.
//!
//! A program in a live pane of another instance that this one lists under `driven_from` is a driver: it may use the
//! session commands (new, ls, has, rename, send, capture, wait, detach, run, kill) without the owner token, and
//! nothing else (boltty-api checks which requests those are).

use super::{CoreError, Engine, Value, error, fields, invalid, json};
use std::sync::atomic::Ordering;

/// Writes a profile change to the settings file: `true` for Light. The server gives it.
pub type ProfileWriter = Box<dyn Fn(bool) -> Result<(), String> + Send>;

/// Non-owner connections a Full server takes at once (agents and programs in panes).
const FULL_AGENT_CONNECTIONS: usize = 32;
/// Non-owner connections a Light server takes at once: only commands typed in its panes and drivers need one.
const LIGHT_AGENT_CONNECTIONS: usize = 8;

impl Engine {
    /// Whether this server is Light.
    pub fn light(&self) -> bool {
        self.0.1.light.load(Ordering::Acquire)
    }

    /// Why a request is refused on a Light server.
    pub fn light_reason(&self) -> String {
        format!(
            "This server is a Light instance ({}): the agent API and AI help are off. Settings > Servers changes its \
             profile.",
            crate::instance::name()
        )
    }

    /// Makes this server Light (`true`) or Full. To Light, everything that turning AI features off ends ends now:
    /// agent grants, waits, agent connections, ACP agents and AI streams; back to Full, AI features follow the config
    /// again, and grants stay off until given again. Answers how many ACP agents it ended.
    pub fn set_light(&self, light: bool) -> u32 {
        let running = self.acp_agents();
        self.0.1.light.store(light, Ordering::Release);
        // The planted fault `profile-switch-keeps-grants` only marks AI features off, ending nothing.
        if light && crate::faults::profile_switch_keeps_grants() {
            self.0.1.post_ai.store(true, Ordering::Release);
            return 0;
        }
        self.set_post_ai(self.0.1.post_ai_chosen.load(Ordering::Acquire));
        if light { running } else { 0 }
    }

    /// How many panes have an ACP agent running now (what Full to Light would end).
    pub fn acp_agents(&self) -> u32 {
        let tabs: Vec<_> = self.0.0.lock().unwrap().tabs.values().cloned().collect();
        tabs.iter().filter(|tab| tab.agent.lock().unwrap().is_some()).count() as u32
    }

    /// The AI features switch as the config asks for it, kept for a later switch back from Light without applying it
    /// now (a server that took over keeps the switch it had).
    pub fn set_post_ai_choice(&self, enabled: bool) {
        self.0.1.post_ai_chosen.store(enabled, Ordering::Release);
    }

    /// Whether the user has AI features off, in the settings or by `--post-ai`; a Light profile alone does not count.
    pub fn ai_features_refused(&self) -> bool {
        self.0.1.post_ai_chosen.load(Ordering::Acquire) || self.0.1.post_ai_forced.load(Ordering::Acquire)
    }

    /// Gives the server the function that writes a profile change to its settings file.
    pub fn set_profile_writer(&self, writer: ProfileWriter) {
        *self.0.1.profile_writer.lock().unwrap() = Some(writer);
    }

    /// `profile_set`: `{"profile": "full" | "light"}`. The settings file is written first, then the server switches;
    /// answers `{profile, post_ai, ended_agents}`. `main` may be switched as any other instance.
    pub(super) fn profile_set(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["profile"])?;
        let light = match args.get("profile").and_then(Value::as_str) {
            Some("full") => false,
            Some("light") => true,
            _ => return Err(invalid("profile must be \"full\" or \"light\"")),
        };
        if let Some(writer) = &*self.0.1.profile_writer.lock().unwrap() {
            writer(light).map_err(|message| error("internal", format!("writing the profile: {message}")))?;
        }
        let ended = self.set_light(light);
        Ok(json!({"profile": if light { "light" } else { "full" }, "post_ai": self.post_ai(), "ended_agents": ended}))
    }

    /// The instances whose panes may drive this server, from its config entry's `driven_from`.
    pub fn set_driven_from(&self, instances: Vec<String>) {
        *self.0.1.driven_from.lock().unwrap() = instances;
    }

    /// Whether a program in a live pane of instance `driver` may drive this server now.
    pub fn drives(&self, driver: &str) -> bool {
        driver != crate::instance::name()
            && (crate::faults::any_instance_drives()
                || self.0.1.driven_from.lock().unwrap().iter().any(|name| name == driver))
    }

    /// Whether process `pid`, started at `start` (clock ticks since boot, as /proc/PID/stat has it), is the program
    /// one of this server's live panes, or a pane's side shell, was started with.
    pub fn pane_program(&self, pid: i32, start: u64) -> bool {
        let tabs: Vec<_> = {
            let state = self.0.0.lock().unwrap();
            state.tabs.values().chain(state.sides.values()).cloned().collect()
        };
        tabs.iter().filter(|tab| !tab.closed.load(Ordering::Acquire)).any(|tab| {
            tab.process.lock().unwrap().as_ref().is_some_and(|process| process.started_with(pid, start))
        })
    }

    /// How many non-owner connections this server takes at once: 32 when Full, 8 when Light.
    pub fn agent_connection_limit(&self) -> usize {
        if self.light() && !crate::faults::light_agent_limit_32() {
            LIGHT_AGENT_CONNECTIONS
        } else {
            FULL_AGENT_CONNECTIONS
        }
    }
}
