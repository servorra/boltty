//! Boltty's window-side state, kept apart from any drawing library so every window (today's and the gpui-ce one)
//! shares it: the config and its file, themes and terminal colour schemes, the command-input model, mouse selection,
//! notifications, cursor blink, the clipboard bridge, the saved layout and the key bindings. Tabs, panes and their
//! split tree live in `boltty-core`. The selection of a list the arrow keys move through is here too, with the find
//! bar's model and the command palette's list and its matching rule.
pub mod agent_picker;
pub mod accounts;
pub mod agent_review;
pub mod ai_config;
pub mod copy_mode;
pub mod copy_rows;
pub mod ai_help_view;
pub mod attach;
pub mod agent_view;
pub mod blocks;
pub mod change_counts;
pub mod clipboard;
pub mod command_palette;
pub mod compose_box;
pub mod command_input;
pub mod config;
pub mod config_xml;
pub mod instances;
pub mod context_menu;
pub mod editor_config;
mod faults;
pub mod field_paste;
pub mod files_tree;
pub mod history_panel;
pub mod cursor_blink;
pub mod layout_store;
pub mod restore;
pub mod line_field;
pub mod list_selection;
pub mod look;
pub mod mouse;
pub mod key_hold;
pub mod keys;
pub mod notifications;
pub mod omarchy;
pub mod pane_find;
pub mod pane_input;
pub mod path_link;
pub mod platform;
pub mod project;
pub mod recall;
pub mod prompt_stack;
pub mod settings;
pub mod shell_complete;
pub mod terminal_schemes;
mod retired;
pub mod theme_runtime;
pub mod theme_store;
pub mod themes;
pub mod unknown_keys;
