//! The system text of Boltty's own AI for a model of the settings: the composing itself is
//! `boltty_model::prompt_stack`, which the session server calls on the same settings; this module calls it for
//! Settings' preview and the settings probe, on the settings as [`AiConfig::to_json`] sends them, so both read the
//! levels the same way.

pub use boltty_model::prompt_stack::{
    DEFAULT_PROMPT, Feature, Level, Levels, Mode, PROMPT_MAX, SIGNIN_ANTHROPIC_LINE, check_text, compose, locked,
    provider_level, tools_by_default,
};
use boltty_model::prompt_stack as shared;

use crate::ai_config::{AiConfig, AiModel};

/// The levels the settings give a model for a feature.
pub fn levels_for(ai: &AiConfig, model: &AiModel, feature: Feature) -> Levels {
    let settings = ai.to_json();
    shared::levels_from_json(settings.as_object().expect("an object"), &model.to_json(), feature)
}

/// Whether a model is offered tools: its own `tools` setting, else on for a cloud model and off for a local one.
pub fn tools_on(model: &AiModel) -> bool {
    shared::entry_tools(&model.to_json())
}

/// The system text a model receives for a feature, as Settings' preview shows it (the Anthropic sign-in's first
/// block aside).
pub fn system_for(ai: &AiConfig, model: &AiModel, feature: Feature) -> String {
    compose(&levels_for(ai, model, feature), feature, tools_on(model))
}

/// The system blocks a model receives for a feature, in order, as the session server sends them.
pub fn system_blocks(ai: &AiConfig, model: &AiModel, feature: Feature) -> Vec<String> {
    let settings = ai.to_json();
    shared::blocks_from_json(settings.as_object().expect("an object"), &model.to_json(), feature)
}
