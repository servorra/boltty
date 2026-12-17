//! `boltty-cli instance list|new|remove|profile|enable|disable`: the session server instances.
//!
//! - `list [--json]`: `main` first, then the others by name, one line each, `NAME  PROFILE  running pid N, M panes`
//!   or `NAME  PROFILE  stopped`.
//! - `new NAME [--profile full|light]`: lists a new instance in the settings file (Light unless asked); it does not
//!   start. At most 16 instances, `main` included.
//! - `remove NAME`: takes it out of the settings file with its restore folder and AI conversations, and keeps its
//!   logs; refused for `main` and while it runs with panes.
//! - `profile NAME full|light`: writes the profile, and switches a running server when it can.
//! - `enable NAME` / `disable NAME`: whether its user unit starts with the login.
//!
//! Exit status: 0 done, 1 refused or failed, 2 bad use.

use std::process::ExitCode;

use boltty_client::{
    faults::Faults,
    instance::check_name,
    servers::{self, ProfileApplied},
};
use boltty_state::{config::Config, instances::Profile};
use serde_json::{Value, json};

const USAGE: &str = "usage: boltty-cli instance list [--json] | new NAME [--profile full|light] | remove NAME | profile NAME \
                     full|light | enable NAME | disable NAME";

enum Problem {
    Usage(String),
    Failed(String),
}

/// Runs `boltty-cli instance ...`, given the arguments after `instance`.
pub fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Problem::Usage(message)) => {
            eprintln!("boltty-cli: {message}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(message)) => {
            eprintln!("boltty-cli: {message}");
            ExitCode::FAILURE
        }
    }
}

/// The name a command names, checked: an invalid one is a usage error with the naming rule.
fn named(words: &[String]) -> Result<&str, Problem> {
    let [name] = words else {
        return Err(Problem::Usage("name one instance".to_owned()));
    };
    check_name(name).map_err(|error| Problem::Usage(error.message().to_owned()))?;
    Ok(name)
}

/// The settings, read strictly: a command that lists or changes instances must not run on defaults it was not given.
fn settings() -> Result<Config, Problem> {
    Config::load_strict(None).map_err(Problem::Failed)
}

fn run_inner(args: &[String]) -> Result<(), Problem> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Problem::Usage("say what to do".to_owned()));
    };
    let failed = Problem::Failed;
    match command.as_str() {
        "list" => {
            let json = match rest {
                [] => false,
                [flag] if flag == "--json" => true,
                _ => return Err(Problem::Usage("list takes only --json".to_owned())),
            };
            let all = servers::list(&settings()?);
            if json {
                let rows: Vec<Value> = all
                    .iter()
                    .map(|server| {
                        json!({
                            "name": server.name,
                            "profile": server.profile.name(),
                            "running": server.running,
                            "pid": server.pid,
                            "panes": server.panes,
                            "version": server.version,
                            "installed_version": boltty_client::BUILD_VERSION,
                            "uptime_secs": server.uptime_secs,
                            "enabled": server.enabled,
                            "socket_error": server.socket_error,
                        })
                    })
                    .collect();
                println!("{}", Value::Array(rows));
                return Ok(());
            }
            for server in all {
                let state = match (server.running, server.pid, &server.socket_error) {
                    (true, Some(pid), _) => {
                        let panes = format!("{} pane{}", server.panes, if server.panes == 1 { "" } else { "s" });
                        format!("running pid {pid}, {panes}")
                    }
                    (_, _, Some(error)) => format!("unknown ({error})"),
                    _ => "stopped".to_owned(),
                };
                println!("{}  {}  {state}", server.name, server.profile.name());
            }
            Ok(())
        }
        "new" => {
            let mut words = Vec::new();
            let mut profile = None;
            let mut items = rest.iter();
            while let Some(item) = items.next() {
                if item == "--profile" {
                    let value = items.next().ok_or_else(|| Problem::Usage("--profile needs full or light".to_owned()))?;
                    profile = Some(
                        Profile::named(value)
                            .ok_or_else(|| Problem::Usage(format!("--profile takes full or light, not {value}")))?,
                    );
                } else {
                    // Anything else is the name, checked below: `-x` is a bad name, not an unknown option.
                    words.push(item.clone());
                }
            }
            let name = named(&words)?;
            // `main` is taken by the default server: a usage error with the naming rule, as for any name `new`
            // cannot take.
            if name == boltty_client::instance::MAIN {
                return Err(Problem::Usage(format!(
                    "{}; main is the default server's own name",
                    boltty_client::instance::NAME_RULE
                )));
            }
            // A new instance is Light unless asked (Y286 A); the planted fault makes it Full.
            let default = if Faults::from_environment().is("instance-new-defaults-full") { Profile::Full } else { Profile::Light };
            let profile = profile.unwrap_or(default);
            servers::add(name, profile, None).map_err(failed)?;
            println!("Instance {name} added ({}). Start it with: boltty-cli --instance {name} server start", profile.name());
            Ok(())
        }
        "remove" => {
            let name = named(rest)?;
            servers::remove(name, None).map_err(failed)?;
            println!("Instance {name} removed. Its logs were kept.");
            Ok(())
        }
        "profile" => {
            let [name, value] = rest else {
                return Err(Problem::Usage("profile takes a name and full or light".to_owned()));
            };
            check_name(name).map_err(|error| Problem::Usage(error.message().to_owned()))?;
            let profile = Profile::named(value)
                .ok_or_else(|| Problem::Usage(format!("a profile is full or light, not {value}")))?;
            if !settings()?.knows_instance(name) {
                return Err(failed(format!("there is no instance named {name}: add it with boltty-cli instance new {name}")));
            }
            match servers::set_profile(name, profile, None).map_err(failed)? {
                ProfileApplied::Now => println!("{name} is now a {} server.", label(profile)),
                ProfileApplied::NextStart => {
                    println!("{name} is set to {}; it applies at its next start.", label(profile));
                }
            }
            Ok(())
        }
        verb @ ("enable" | "disable") => {
            let name = named(rest)?;
            if !settings()?.knows_instance(name) {
                return Err(failed(format!("there is no instance named {name}: add it with boltty-cli instance new {name}")));
            }
            servers::set_start_with_login(name, verb == "enable").map_err(failed)?;
            let unit = servers::unit_of(name);
            println!("{unit} {}.", if verb == "enable" { "starts with the login" } else { "no longer starts with the login" });
            Ok(())
        }
        other => Err(Problem::Usage(format!("unknown command {other}"))),
    }
}

/// A profile as a sentence names it.
fn label(profile: Profile) -> &'static str {
    match profile {
        Profile::Full => "Full",
        Profile::Light => "Light",
    }
}
