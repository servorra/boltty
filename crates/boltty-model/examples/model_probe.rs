//! Drives boltty-model for the gate (scripts/ai-help/gate_model_client.py): one streamed answer, or the model list,
//! printed as one JSON object. The arguments and the output are the gate's contract, in its docstring.

use std::{
    process::ExitCode,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use boltty_model::{Cancel, Limits, Message, Model, Protocol, Question, Role, State, ask, list_models};
use serde_json::{Value, json};

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

struct Options {
    model: Model,
    system: String,
    prompt: String,
    limits: Limits,
    cancel_after: Option<Duration>,
    list: bool,
}

fn options() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let (mut protocol, mut url, mut id) = (None, None, None);
    let mut name = "local-fast".to_owned();
    let mut key = None;
    let mut system = "You help with shell commands.".to_owned();
    let mut prompt = "go".to_owned();
    let mut limits = Limits::default();
    let mut cancel_after = None;
    let mut list = false;
    let mut cloud = false;
    while let Some(flag) = args.next() {
        if flag == "--list-models" {
            list = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let number = || value.parse::<u64>().map_err(|_| format!("{flag} takes a whole number"));
        match flag.as_str() {
            "--protocol" => {
                protocol = Some(match value.as_str() {
                    "openai" => Protocol::OpenAi,
                    "anthropic" => Protocol::Anthropic,
                    _ => return Err("--protocol is openai or anthropic".into()),
                })
            }
            "--url" => url = Some(value),
            "--kind" => {
                cloud = match value.as_str() {
                    "local" => false,
                    "cloud" => true,
                    _ => return Err("--kind is local or cloud".into()),
                }
            }
            "--model" => id = Some(value),
            "--name" => name = value,
            "--key" => key = Some(value),
            "--system" => system = value,
            "--prompt" => prompt = value,
            "--max-tokens" => limits.max_tokens = u32::try_from(number()?).map_err(|_| "--max-tokens is too big")?,
            "--connect-timeout-s" => limits.connect = Duration::from_secs(number()?),
            "--first-word-timeout-s" => limits.first_word = Duration::from_secs(number()?),
            "--idle-timeout-s" => limits.idle = Duration::from_secs(number()?),
            "--answer-timeout-s" => limits.answer = Duration::from_secs(number()?),
            "--answer-kib" => limits.answer_bytes = usize::try_from(number()?).map_err(|_| "--answer-kib")? * 1024,
            "--cancel-after-ms" => cancel_after = Some(Duration::from_millis(number()?)),
            _ => return Err(format!("unknown argument {flag}")),
        }
    }
    let model = Model {
        name,
        protocol: protocol.ok_or("--protocol is needed")?,
        url: url.ok_or("--url is needed")?,
        model: id.ok_or("--model is needed")?,
        cloud,
        key,
        route: boltty_model::routes::Route::Key,
    };
    Ok(Options { model, system, prompt, limits, cancel_after, list })
}

fn main() -> ExitCode {
    let options = match options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("model_probe: {error}");
            return ExitCode::from(2);
        }
    };
    let cancel = Cancel::default();
    let cancelled_at = options.cancel_after.map(|after| {
        let cancel = cancel.clone();
        thread::spawn(move || {
            thread::sleep(after);
            let at = now();
            cancel.cancel();
            at
        })
    });
    let started = now();
    let mut out = if options.list {
        let listed = list_models(&options.model, &options.limits, &cancel);
        let (models, error) = match listed {
            Ok(models) => (json!(models), Value::Null),
            Err(error) => (Value::Null, json!(error)),
        };
        json!({"text": "", "state": if error.is_null() { "done" } else { "failed" }, "error": error,
               "first_word_ms": null, "models": models})
    } else {
        let question = Question {
            system: options.system,
            messages: vec![Message { role: Role::User, text: options.prompt }],
        };
        let answer = ask(&options.model, &question, &options.limits, &cancel, &mut |_| {});
        let state = match answer.state {
            State::Done => "done",
            State::Cut => "cut",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        };
        json!({"text": answer.text, "state": state, "error": answer.error,
               "first_word_ms": answer.first_word.map(|d| d.as_millis() as u64), "models": null,
               "elapsed_ms": answer.elapsed.as_millis() as u64})
    };
    let returned = now();
    if out.get("elapsed_ms").is_none() {
        out["elapsed_ms"] = json!(((returned - started) * 1000.0) as u64);
    }
    out["returned_at"] = json!(returned);
    out["cancel_called_at"] = match cancelled_at {
        // A request that ended before the cancel came has no cancel time.
        Some(handle) if handle.is_finished() => json!(handle.join().unwrap_or(0.0)),
        _ => Value::Null,
    };
    println!("{out}");
    ExitCode::SUCCESS
}
