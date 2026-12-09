//! Saving the AI help settings and a pane's conversation for a server update; see `crate::handover`.
//!
//! An answer still streaming is not carried: its request belongs to a thread that ends with the old build. The
//! turn keeps the text that had arrived and is saved as cancelled, as the stop key would leave it.

use super::{Conversation, Entry, Settings, Turn, model};
use crate::handover::{Reader, Result, Writer, error, restore_json, restore_string_opt, save_json, save_string_opt};

/// The conversation turns a pane may hold after a restore; far above what the panel keeps.
const MAX_TURNS: usize = 65_536;

fn feature_from(text: &str) -> Result<&'static str> {
    match text {
        "ask" => Ok("ask"),
        "panel" => Ok("panel"),
        other => Err(error(format!("{other} is not an AI help feature"))),
    }
}

fn state_from(text: &str) -> Result<&'static str> {
    match text {
        "done" => Ok("done"),
        "cut" => Ok("cut"),
        "failed" => Ok("failed"),
        "cancelled" => Ok("cancelled"),
        other => Err(error(format!("{other} is not an AI help answer state"))),
    }
}

impl Conversation {
    pub(crate) fn save(&self, w: &mut Writer) {
        // The conversation as the provider sees it is not carried: it is on disk (ai_store) and read again when
        // the pane is next asked something. A Compact now under way ends with the old build, as a stream does.
        let Conversation { turns, stream: _, log: _, compact_cancel: _ } = self;
        w.seq(turns.iter(), |w, turn| {
            let Turn { user, feature, text, sent, model, state, error } = turn;
            w.bool(*user);
            w.str(feature);
            w.str(text);
            save_json(w, sent);
            save_string_opt(w, model.as_deref());
            w.str(if matches!(*state, "streaming" | "waiting") { "cancelled" } else { state });
            save_string_opt(w, error.as_deref());
        });
    }

    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<Conversation> {
        let turns = r.seq(8, |r| {
            Ok(Turn {
                user: r.bool()?,
                feature: feature_from(&r.string()?)?,
                text: r.string()?,
                sent: restore_json(r)?,
                model: restore_string_opt(r)?,
                state: state_from(&r.string()?)?,
                error: restore_string_opt(r)?,
            })
        })?;
        if turns.len() > MAX_TURNS {
            return Err(error("too many AI help turns"));
        }
        Ok(Conversation { turns, stream: None, log: Default::default(), compact_cancel: None })
    }
}

impl Settings {
    pub(crate) fn save(&self, w: &mut Writer) {
        // `context` (prompts, tools, window, compaction) is not carried: the window sends it again as it reconnects.
        let Settings { models, default, ask, panel, send_shell_folder, numbers, registered, context: _ } = self;
        // A sign-in's models (ChatGPT, Anthropic, xAI) are not carried (the format has no route for them): the window
        // sends its AI settings again as it reconnects (server_control's `use_client`).
        let carried: Vec<&Entry> = models
            .iter()
            .filter(|entry| entry.protocol != model::Protocol::Responses && entry.auth.is_none())
            .collect();
        w.seq(carried.into_iter(), |w, entry| {
            // `provider` is not carried: the window sends its AI settings again whenever it reconnects to a server
            // (server_control's `use_client`), and until then a cloud model finds only a key of its own.
            let Entry { name, cloud, provider: _, protocol, url, model, auth: _ } = entry;
            w.str(name);
            w.bool(*cloud);
            w.u8(match protocol {
                model::Protocol::OpenAi => 0,
                model::Protocol::Anthropic => 1,
                model::Protocol::Responses => unreachable!("not carried"),
            });
            w.str(url);
            w.str(model);
        });
        for chosen in [default, ask, panel] {
            save_string_opt(w, chosen.as_deref());
        }
        w.bool(*send_shell_folder);
        for number in numbers {
            w.u32(*number);
        }
        w.seq(registered.iter(), |w, key| w.str(key));
    }

    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<Settings> {
        let models = r.seq(8, |r| {
            Ok(Entry {
                name: r.string()?,
                cloud: r.bool()?,
                provider: None,
                protocol: match r.u8()? {
                    0 => model::Protocol::OpenAi,
                    1 => model::Protocol::Anthropic,
                    code => return Err(error(format!("{code} is not a model protocol"))),
                },
                url: r.string()?,
                model: r.string()?,
                auth: None,
            })
        })?;
        let default = restore_string_opt(r)?;
        let ask = restore_string_opt(r)?;
        let panel = restore_string_opt(r)?;
        let send_shell_folder = r.bool()?;
        let mut numbers = [0u32; 10];
        for number in &mut numbers {
            *number = r.u32()?;
        }
        let registered = r.seq(8, Reader::string)?;
        Ok(Settings { models, default, ask, panel, send_shell_folder, numbers, registered, context: Default::default() })
    }
}
