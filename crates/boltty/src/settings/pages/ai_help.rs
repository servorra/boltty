//! AI help: which model answers each feature, what is sent with a question, how long to wait and how long an answer
//! may be (docs/config.md, "AI help"; the mockup's Settings > AI help). The models themselves, their keys and
//! sign-ins are on Accounts & models, which this page links to. The model choices are the user's own data: they have
//! no default, so no Reset, and Reset page to defaults leaves them alone.

use boltty_state::{
    ai_config::AiConfig,
    config::{Range, default_of},
    prompt_stack::{self, Feature, Mode},
};
use serde_json::{Value, json};

use crate::settings::{
    ButtonAction, PageContext, Row,
    pages::accounts::{Action, PromptApply, PromptBox, prompt_rows},
    whole_number,
};

/// What a model choice row shows when it follows the default model.
pub const SAME_AS_DEFAULT: &str = "Same as default";

/// The AI help page's rows, in the mockup's order. On a Light window's server AI help is off: the page says so first, and its rows stay to edit, for Full servers.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let rows = page_rows(context);
    match context.light {
        Some(name) => std::iter::once(super::servers::light_note(name, "Changes here apply to Full servers."))
            .chain(rows)
            .collect(),
        None => rows,
    }
}

/// The AI help page's own rows.
fn page_rows(context: &PageContext<'_>) -> Vec<Row> {
    let ai = &context.config.ai;
    let mut rows = vec![
        model_choice(
            "ai_default",
            "Default model",
            "Used wherever no other model is chosen below.",
            ai.default.as_deref(),
            "None",
        )
        .in_group("Which model answers"),
        model_choice(
            "ai_ask_model",
            "Ask in the input",
            "Proposes a command into the input.",
            ai.ask_model.as_deref(),
            SAME_AS_DEFAULT,
        ),
        model_choice(
            "ai_panel_model",
            "Help panel",
            "Explains and answers beside the pane.",
            ai.panel_model.as_deref(),
            SAME_AS_DEFAULT,
        ),
    ];
    // The models themselves, their keys and sign-ins are on Accounts & models (Y236 A).
    let mut accounts = Row::buttons(
        "Add or change models",
        "Keys, sign-ins and the list of models are on Accounts & models.",
        vec![("Accounts & models".into(), ButtonAction::Account(Action::OpenAccounts))],
    )
    .record_group("row:ai_accounts")
    .user_data();
    // Named in the record by this key, though it writes no setting.
    accounts.key = "ai_accounts";
    rows.push(accounts);
    rows.extend(prompt_group(ai));
    rows.push(
        Row::switch(
            "ai_send_shell_folder",
            "Shell and folder",
            "The shell's name, the current folder and its git branch.",
            ai.send_shell_folder,
        )
        .in_group("What the model is sent"),
    );
    let context_lines = ai.number("ai_context_lines").unwrap_or_default();
    rows.push(
        Row::stepper(
            "ai_context_lines",
            "Recent output",
            "The last lines of the pane, sent with each question. 0 sends none. Secrets are always hidden first.",
            context_lines as f32,
            (0.0, 2000.0),
        )
        .step(10.0)
        // The stepper's number is stored whole, as the config takes it.
        .writes(|value| vec![("ai_context_lines", Some(json!(value.as_f64().unwrap_or(0.0).round() as u64)))]),
    );
    for (key, label, description, group) in [
        (
            "ai_block_lines",
            "Attached block",
            "The most lines of a block sent with Ask about this, in lines.",
            None,
        ),
        (
            "ai_connect_timeout_s",
            "Connect",
            "How long to wait for the model's server to take the connection, in seconds.",
            Some("Waiting"),
        ),
        (
            "ai_first_word_timeout_s",
            "First word",
            "How long to wait for the answer to begin, in seconds. A local model may load first.",
            None,
        ),
        (
            "ai_idle_timeout_s",
            "Between words",
            "How long the answer may pause before Boltty gives up, in seconds.",
            None,
        ),
        (
            "ai_answer_timeout_s",
            "Whole answer",
            "The longest an answer may take in all, in seconds.",
            None,
        ),
        (
            "ai_answer_kib",
            "Longest answer",
            "Boltty stops reading an answer at this size, in KiB.",
            Some("Answers"),
        ),
        (
            "ai_max_tokens",
            "Most tokens asked for",
            "Sent to the model as the most tokens it may write.",
            None,
        ),
        (
            "ai_retry_max",
            "Retries",
            "How many times a rate-limited question is tried again, waiting as the provider asks.",
            None,
        ),
        (
            "ai_tool_turns",
            "Tool turns",
            "The most rounds of reading the pane's screen, blocks and folder before a model must answer. 0 turns the \
             reading off; proposing a command still works.",
            Some("Tools"),
        ),
        (
            "ai_compact_at",
            "Compact at",
            "A conversation is summarised when it reaches this share of the model's context window, in percent.",
            None,
        ),
        (
            "ai_compact_keep_tokens",
            "Keep the latest",
            "The most recent messages kept word for word after a compaction, in tokens (never more than a quarter of the window).",
            None,
        ),
        (
            "ai_compact_idle_minutes",
            "Compact after idle",
            "A large conversation resumed after this many minutes of silence is compacted then, in minutes. 0 turns it off.",
            None,
        ),
        (
            "ai_compact_idle_share",
            "Idle needs at least",
            "How full the window must be for the idle rule to apply, in percent.",
            None,
        ),
        (
            "ai_conversation_days",
            "Keep conversations",
            "Saved conversations older than this are deleted, in days.",
            Some("Saved conversations"),
        ),
        (
            "ai_conversation_mib",
            "Conversations size",
            "The most all saved conversations may take, in MiB; the oldest go first.",
            None,
        ),
    ] {
        if key == "ai_compact_at" {
            rows.push(
                Row::switch(
                    "ai_auto_compact",
                    "Auto-compact",
                    "Summarise a long conversation instead of cutting it. Off: nothing is compacted or trimmed, and a full window stops the question until you press Compact now.",
                    ai.auto_compact,
                )
                .in_group("Compaction"),
            );
        }
        let (least, most) = match default_of(key).map(|setting| setting.range) {
            Some(Range::Whole(least, most)) => (least, most),
            _ => (0, u64::MAX),
        };
        let value = ai.number(key).unwrap_or_default();
        let mut row = Row::field(
            key,
            label,
            format!("{description} From {least} to {most}."),
            value.to_string(),
            whole_number,
        )
        .within(least, most);
        if let Some(group) = group {
            row = row.in_group(group);
        }
        rows.push(row);
    }
    // The planted fault: none of the page's settings is written.
    if context.faults.ai_setting_not_written() {
        rows = rows
            .into_iter()
            .map(|row| row.writes(|_| Vec::new()))
            .collect();
    }
    rows
}

/// A model choice: a button showing the model chosen that opens the menu of models (`model-menu`).
fn model_choice(
    key: &'static str,
    label: &str,
    description: &str,
    chosen: Option<&str>,
    none: &str,
) -> Row {
    Row::menu(
        key,
        label.to_owned(),
        description.to_owned(),
        chosen.unwrap_or(none).to_owned(),
    )
    .user_data()
}

/// The system prompts: Boltty's default text, then the global level and the one of each feature, each with its own
/// Preview. A provider's prompt is in its card on Accounts & models, a model's on its row.
fn prompt_group(ai: &AiConfig) -> Vec<Row> {
    let mut rows = Vec::new();
    let default = prompt_stack::DEFAULT_PROMPT.to_owned();
    let apply: PromptApply = std::rc::Rc::new(|text, _| {
        vec![("ai_default_prompt", text.filter(|text| text != prompt_stack::DEFAULT_PROMPT).map(Value::from))]
    });
    let mut first = prompt_rows(PromptBox {
        key: "ai_default_prompt",
        mode_key: None,
        label: "Boltty's default prompt".into(),
        description: "What every answer starts from: where the assistant is and a few rules. The tools and the answer form \
                      are added after it and cannot be edited away."
            .into(),
        text: ai.default_prompt.clone().unwrap_or(default.clone()),
        mode: Mode::Add,
        group: "row:ai_prompt_default",
        apply,
        preview: Some(Action::PreviewGlobal),
        default: Some(default),
        page_name: Some("Boltty's default prompt"),
    });
    if let Some(row) = first.first_mut() {
        row.group = Some("System prompts");
    }
    rows.extend(first);
    rows.extend(level_rows(
        "ai_system_prompt",
        "ai_system_prompt_mode",
        "Global prompt",
        "Added for every model, after Boltty's default prompt.",
        &ai.system_prompt,
        Action::PreviewGlobal,
        Some("Global prompt"),
    ));
    rows.extend(level_rows(
        "ai_ask_prompt",
        "ai_ask_prompt_mode",
        "Ask in the input",
        "Added only when Ask answers.",
        &ai.ask_prompt,
        Action::PreviewAsk,
        None,
    ));
    rows.extend(level_rows(
        "ai_panel_prompt",
        "ai_panel_prompt_mode",
        "Help panel",
        "Added only when the help panel answers.",
        &ai.panel_prompt,
        Action::PreviewPanel,
        None,
    ));
    rows
}

/// One level's prompt rows: a setting of its own for the text and one for the mode.
fn level_rows(
    key: &'static str,
    mode_key: &'static str,
    label: &str,
    description: &str,
    level: &prompt_stack::Level,
    preview: Action,
    page_name: Option<&'static str>,
) -> Vec<Row> {
    let apply: PromptApply = std::rc::Rc::new(move |text, mode| {
        vec![(key, text.map(Value::from)), (mode_key, (mode == Mode::Replace).then(|| json!(mode.name())))]
    });
    let mut rows = prompt_rows(PromptBox {
        key,
        mode_key: Some(mode_key),
        label: label.into(),
        description: description.into(),
        text: level.text.clone().unwrap_or_default(),
        mode: level.mode,
        group: "row:ai_prompt",
        apply,
        preview: Some(preview),
        default: None,
        page_name,
    });
    // The planted `page-reset-clears-prompts` makes Reset page to defaults take the Ask and help panel prompts too.
    if page_name.is_none() && super::accounts::control_fault("page-reset-clears-prompts") {
        rows = rows.into_iter().map(|row| if row.own_reset.is_some() { row.reset_with_page(key, "") } else { row }).collect();
    }
    rows
}

/// The feature a preview shows the prompt of.
pub fn feature_of(panel: bool) -> Feature {
    if panel { Feature::Panel } else { Feature::Ask }
}

/// The model a preview is for and the words that name it: the entry itself, or the first of a provider's in the lists,
/// or the one the feature uses (Ask's or the panel's choice, else the default).
fn preview_model<'a>(ai: &'a AiConfig, shown: &super::accounts::Preview, panel: bool) -> Result<&'a boltty_state::ai_config::AiModel, String> {
    use super::accounts::Preview;
    match shown {
        Preview::Model(at) => ai.models.get(*at).ok_or_else(|| "That model is not in the lists.".to_owned()),
        Preview::Provider(id) => ai
            .models
            .iter()
            .find(|model| boltty_state::accounts::provider_of(model) == Some(*id))
            .ok_or_else(|| "Switch one of its models on first.".to_owned()),
        Preview::Global | Preview::Ask | Preview::Panel => {
            let chosen = if panel { ai.panel_model.as_ref() } else { ai.ask_model.as_ref() };
            match chosen.or(ai.default.as_ref()) {
                Some(name) => ai.resolve(name).map_err(|why| format!("{name}{why}")),
                None => Err("Choose a default model first.".to_owned()),
            }
        }
    }
}

/// The prompt preview over the page, when one is open: what the session server would send as the system text for the
/// model and the feature, built by the same function it uses; the fixed first line of an Anthropic sign-in and the
/// locked part are shown as locked.
#[allow(clippy::too_many_arguments)]
pub fn preview(
    page: &mut super::accounts::AccountsPage,
    ai: &AiConfig,
    kit: &crate::controls::Kit,
    colors: &boltty_state::themes::Colors,
    host: &crate::settings::Host,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Option<gpui::AnyElement> {
    use gpui::{FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div, px};

    use crate::{
        control_look::paint,
        controls::{Control, Group, Kind},
        settings::{Request, SCREEN},
        tokens as t,
    };

    const FIRST_ID: u32 = 96_000;
    let shown = page.preview.clone()?;
    // A model's preview is for the feature that was last looked at; Ask's, Global's and the panel's own buttons fix
    // it. The planted `preview-panel-sticky` keeps the help panel's prompt for Ask and Global once the panel's button
    // was pressed.
    let panel = match shown {
        super::accounts::Preview::Panel => true,
        super::accounts::Preview::Ask | super::accounts::Preview::Global => {
            page.preview_panel && super::accounts::control_fault("preview-panel-sticky")
        }
        _ => page.preview_panel,
    };
    let feature = feature_of(panel);
    let built = preview_model(ai, &shown, panel).map(|model| {
        let mut blocks = prompt_stack::system_blocks(ai, model, feature);
        let tools = prompt_stack::tools_on(model);
        let locked = prompt_stack::locked(feature, tools);
        let levels = prompt_stack::levels_for(ai, model, feature);
        // The planted `preview-own-composer` shows text the server does not send: the locked part is left out.
        if super::accounts::control_fault("preview-own-composer")
            && let Some(last) = blocks.last_mut()
        {
            *last = last.replace(locked.as_str(), "").trim_end().to_owned();
        }
        (model.name.clone(), blocks, locked, levels)
    });
    let mut fields = serde_json::Map::new();
    fields.insert("feature".into(), json!(feature.name()));
    // Each part, with the level it comes from, whether it is locked, and whether a more specific level that
    // replaces took it out (it is then struck through).
    let mut pieces: Vec<(&'static str, String, bool, bool)> = Vec::new();
    let heading = match &built {
        Ok((name, blocks, locked, levels)) => {
            fields.insert("model".into(), json!(name));
            fields.insert("blocks".into(), json!(blocks));
            if blocks.len() > 1 {
                pieces.push(("Required by Anthropic", blocks[0].clone(), true, false));
            }
            let user = [
                ("Global", &levels.global),
                ("Provider", &levels.provider),
                ("Model", &levels.model),
                (if panel { "Help panel" } else { "Ask" }, &levels.feature),
            ];
            let from = user
                .iter()
                .rposition(|(_, level)| level.mode == Mode::Replace && level.text.as_deref().is_some_and(|t| !t.is_empty()));
            let default = levels.default.clone().filter(|text| !text.is_empty()).unwrap_or(prompt_stack::DEFAULT_PROMPT.to_owned());
            pieces.push(("Boltty's default", default, false, from.is_some()));
            for (at, (label, level)) in user.iter().enumerate() {
                if let Some(text) = level.text.as_deref().filter(|text| !text.is_empty()) {
                    pieces.push((label, text.to_owned(), false, from.is_some_and(|from| at < from)));
                }
            }
            pieces.push(("Locked", locked.clone(), true, false));
            format!("Answered by {name}")
        }
        Err(why) => {
            fields.insert("model".into(), json!(""));
            why.clone()
        }
    };
    fields.insert(
        "parts".into(),
        json!(pieces
            .iter()
            .map(|(level, text, locked, replaced)| json!({"level": level, "text": text, "locked": locked, "replaced": replaced}))
            .collect::<Vec<_>>()),
    );
    fields.insert(
        "text".into(),
        json!(pieces.iter().filter(|(.., replaced)| !replaced).map(|(_, text, ..)| text.as_str()).collect::<Vec<_>>().join("\n\n")),
    );
    let mut tray = div().flex().flex_none().flex_wrap().justify_end().gap(px(t::SPACE_8)).mt(px(t::SPACE_16));
    for (place, (label, action)) in [
        ("Ask", Action::PreviewFor(false)),
        ("Help panel", Action::PreviewFor(true)),
        ("Close", Action::ClosePreview),
    ]
    .into_iter()
    .enumerate()
    {
        let host = std::rc::Rc::clone(host);
        let mut button = Control::new(Kind::ButtonSmall, FIRST_ID + place as u32, label)
            .group(Group::horizontal("prompt-preview"))
            .on_click(move |window, cx| host(Request::Button(ButtonAction::Account(action)), window, cx));
        if (place == 0 && !panel) || (place == 1 && panel) {
            button = button.primary();
        }
        tray = tray.child(kit.build(SCREEN, button, window, cx));
    }
    let mut body = div()
        .id("prompt-preview-text")
        .flex()
        .flex_col()
        .gap(px(t::SPACE_8))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .text_size(px(t::TEXT_DESCRIPTION));
    for (level, text, locked, replaced) in pieces {
        let tag = match (locked, replaced) {
            (true, _) if level == "Locked" => "Locked: Boltty's tools and answer form. No setting removes it.".to_owned(),
            (true, _) => format!("{level}: locked. No setting removes it."),
            (false, true) => format!("{level}: replaced by a more specific level"),
            (false, false) => level.to_owned(),
        };
        let mut shown = div()
            .p(px(t::SPACE_8))
            .rounded(px(t::RADIUS_FIELD))
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .font_family(t::TERMINAL_FONT_FAMILY)
            .text_color(paint(colors.foreground, if replaced { 0.5 } else { 1.0 }))
            .child(text);
        if replaced {
            shown = shown.line_through();
        }
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(t::SPACE_2))
                .child(div().text_color(paint(colors.muted_foreground, 1.0)).child(tag))
                .child(shown),
        );
    }
    let card = div()
        .relative()
        .flex()
        .flex_col()
        .w(px(t::PROMPT_PREVIEW_WIDTH))
        .max_w_full()
        .max_h(gpui::relative(1.0))
        .p(px(t::SPACE_16))
        .rounded(px(t::SETTINGS_PANEL_RADIUS))
        .bg(paint(colors.card, 1.0))
        .border_1()
        .border_color(paint(colors.border, 1.0))
        .child(
            div()
                .text_size(px(t::TEXT_TITLE))
                .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                .text_color(paint(colors.foreground, 1.0))
                .mb(px(t::SPACE_8))
                .child("The prompt Boltty sends"),
        )
        .child(div().mb(px(t::SPACE_8)).text_size(px(t::TEXT_DESCRIPTION)).text_color(paint(colors.muted_foreground, 1.0)).child(heading))
        .child(body)
        .child(
            div()
                .mt(px(t::SPACE_8))
                .text_size(px(t::TEXT_DESCRIPTION))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child("Scroll for the rest. The pane's folder and shell travel with each question, not in this text."),
        )
        .child(tray)
        .child(kit.record().landmark_with_fields("prompt-preview", 0, fields));
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(t::SPACE_16))
            .bg(paint([0, 0, 0, 255], 0.3))
            .occlude()
            .child(card)
            .into_any_element(),
    )
}
