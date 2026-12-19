# Themes

Boltty has 18 built-in themes. Settings > Appearance picks one for dark and one for light, can follow Omarchy, and saves, imports and exports your own as JSON. The terminal can use a colour scheme of its own.

## Built-in themes

Graphite is the theme when the settings file names none. `theme_dark` and `theme_light` name the palette for each appearance. Both default to Graphite in this window.

| Theme | Appearance | Config ID |
| --- | --- | --- |
| Graphite | Dark / light | `graphite-dark`, `graphite-light` |
| Neutral | Dark / light | `neutral-dark`, `neutral-light` |
| Zinc | Dark / light | `zinc-dark`, `zinc-light` |
| Ink | Dark | `ink` |
| Stone | Dark / light | `stone-dark`, `stone-light` |
| Paper | Dark / light | `paper-dark`, `paper-light` |
| Catppuccin Latte | Light | `catppuccin-latte` |
| Catppuccin Frappé | Dark | `catppuccin-frappe` |
| Catppuccin Macchiato | Dark | `catppuccin-macchiato` |
| Catppuccin Mocha | Dark | `catppuccin-mocha` |
| AI Bedazzled | Dark | `ai-bedazzled` |
| Unicorn Tears | Light | `unicorn-tears` |
| Unicorn Vomit | Dark | `unicorn-vomit` |

The picker shows dark themes in this order: Graphite, Neutral, Zinc, Ink, Stone, Paper, Catppuccin Mocha, Macchiato and Frappé, AI Bedazzled, Unicorn Vomit. Light themes: Graphite, Neutral, Zinc, Stone, Paper, Catppuccin Latte, Unicorn Tears. Your own themes of that appearance follow the built-ins.

Stone is warm grey. Paper is warmer. Graphite is neutral. Neutral is pure grey. Zinc is a grey with a slight blue lean. Ink is near-black. Catppuccin keeps its upstream palette. AI Bedazzled, Unicorn Tears and Unicorn Vomit use a gradient and a glow. The other built-ins do not.

`theme` is `system`, `dark`, `light` or `omarchy`.

```xml
<theme>dark</theme>
<theme_dark>ink</theme_dark>
<theme_light>paper-light</theme_light>
```

Config `colors` overrides individual window colours of the theme in use. A theme file must be complete. An override may name only the colours you change. A colour Boltty no longer uses is ignored, and a chosen theme file that still holds one is named in the unknown-settings notice. Any other unknown colour is an error.

The format of a theme file is in [Theme JSON format](https://github.com/servorra/boltty/blob/main/docs/theme-format.md).

## Follow the system

Settings > Appearance > **Follow the system** is **On** or **Off**. On writes `theme` as `system`. Off writes `dark` or `light`, whichever the window is showing.

`system` follows the desktop's light or dark mode, as the desktop portal reports it, and switches when the desktop does. A desktop that reports no preference gets the dark theme. Choose **Off** and a theme card, or set `<theme>light</theme>` or `<theme>dark</theme>`, to keep one palette. Choosing a theme card while Follow the system is off also sets `theme` to that card's appearance. While it is on, the card only fills `theme_dark` or `theme_light`.

On Omarchy, while the window follows Omarchy, Follow the system shows Off. Choosing Off keeps Omarchy's mode. Following Omarchy is that row's default there: **Reset to default** shows only while the window does not follow, and the reset leads back to following.

The cards are the theme in miniature. Each name takes one line, so every card of a set is as tall as the others: a name too long for its card ends in "…", and the pointer on the card shows it whole. The chosen card has a ring and a check. While the window follows Omarchy, the saved dark and light themes keep a faint check, and only the Omarchy card has the ring. A click on a card saves it. The Dark theme and Light theme rows say that the arrows preview a theme, Enter keeps it, and Escape puts the saved one back. Closing Settings drops an unsaved preview.

## Omarchy

On Omarchy, Settings > Appearance starts with an **Omarchy** card, shown only while `~/.local/state/omarchy/current/theme/colors.toml` exists. That path is not `XDG_STATE_HOME`. Choosing the card writes `<theme>omarchy</theme>` and nothing else. The window looks at the file on the same 500 ms pass it uses for the settings file, and takes new colours when the bytes change. After `omarchy theme set` the file is briefly gone while Omarchy moves a theme folder into place. The colours last taken stay until it is back.

A settings file that chooses no colours at all (none of `theme`, `theme_dark`, `theme_light`, `terminal_colors`, `colors`) follows Omarchy while that file exists. Nothing is written for this. Anywhere else, Graphite stays the default.

Boltty only reads the file. It must be a regular file of at most 64 KiB. A FIFO, a device, or a larger file holds no colours. A key a theme leaves out is filled in the way Omarchy's own `omarchy-theme-color` does: `background` from `background`, `bg` or `color0`, `foreground` from `foreground`, `fg` or `color7`, a missing `orange` from yellow, a missing `accent` from blue. Light or dark comes from `mode`, then `theme_type`, then a `light.mode` file beside the colours, then the background (a channel sum over 382 is light).

| Boltty | From Omarchy |
| --- | --- |
| Background, terminal background | `background` |
| Sidebar, card | `lighter_background` in a dark theme, `dark_background` in a light one |
| Muted, accent, sidebar accent | that surface mixed 7% toward `foreground` |
| Pressed | that surface mixed 12% toward `foreground` |
| Foreground, muted foreground | `foreground`, `light_foreground` |
| Border, input | `foreground` at 23/255 and 33/255 opacity |
| Ring, primary | `accent` |
| Primary pressed | `accent` mixed 8% toward `background` |
| Primary foreground | `background` |
| OK, error, agent | `green`, `red`, `orange` |
| Terminal ANSI 0 to 15 | background, the six colours, foreground, muted, the six bright colours, bright foreground |
| Terminal cursor, selection | bright foreground, `selection` |

A key that is not a `#rrggbb` colour, or that nothing fills in, takes Graphite's value. The status line names it: `Omarchy theme: using Graphite for red, yellow (missing or not #rrggbb in colors.toml)`. A file with no colours says `Omarchy theme: colors.toml holds no colours, using Graphite`. `<theme>omarchy</theme>` with no file says `Omarchy theme: no colors.toml, using Graphite`.

A window colour, a terminal colour or a terminal colour scheme picked while the window follows Omarchy changes only that. It lies on top, and the rest keeps following. If the file chose no colours until then, `<theme>omarchy</theme>` is written with the pick. **Reset page to defaults** on Appearance takes the window colour overrides out and leads back to following Omarchy. Terminal colours are reset on the Terminal page.

## Corner roundness

Settings > Appearance > **Corner roundness** (`corner_roundness`) is **Square**, **Subtle**, **Default** or **Round**. Default is the look Boltty ships, and it is what a missing key means. Square multiplies every radius by 0, Subtle by a half, Round by one and a half. The result is on whole device pixels.

It scales buttons, fields, tabs, chips, menus, popovers, dialogs, cards and the compose box. Switches and sliders stay pills. Terminal cells, lines, dots and the window frame do not change. A detached help window follows the main window's theme and Corner roundness.

An unknown value is not a config error. The window uses Default and says `corner_roundness: unknown value "...", using Default (square, subtle, default or round)`.

## Terminal colour schemes

The window theme colours the title bar, the tools panel and the status line. `terminal_colors` colours the terminal apart from that: background, foreground, cursor, selection and the 16 ANSI colours. Unset entries follow the theme. Settings > Terminal lists them as colour rows, then a **Colour scheme** list.

**Follow the window theme** is the default. It takes `terminal_colors` out. Then come the 40 built-in schemes, in this order:

xterm, GNOME Terminal, Konsole Breeze, Campbell, macOS Terminal, iTerm2, Alacritty, Kitty, WezTerm, Ghostty, Ayu Mirage, Catppuccin Latte, Catppuccin Mocha, Dracula, Everforest Dark, Everforest Light, GitHub Dark, GitHub Light, Gruvbox Dark, Gruvbox Light, Kanagawa, Kanagawa Dragon, Material, Monokai, Night Owl, Nord, Oceanic Next, One Dark, One Light, Rosé Pine, Rosé Pine Moon, Rosé Pine Dawn, Solarized Dark, Solarized Light, Tokyo Night, Tokyo Night Storm, Tokyo Night Moon, Tokyo Night Day, Tomorrow Night, Zenburned.

A scheme writes all 20 colours. Changing one colour afterwards keeps the others and marks no scheme. While the window follows Omarchy, a terminal colour or a scheme changes only the terminal.

To import another terminal's colour file, run `boltty-cli import-colors` from a shell (the window has no import button for terminal schemes):

```sh
boltty-cli import-colors --config ~/.config/boltty/config.xml ~/Downloads/Nord.itermcolors
```

It reads iTerm2 `.itermcolors`, Windows Terminal JSON (a `settings.json` gives its first scheme), Alacritty TOML and YAML, Kitty `.conf`, Ghostty theme files, WezTerm TOML, Konsole `.colorscheme`, Xresources and Ptyxis `.palette` files (their `[Dark]` section). It tells them apart by content and extension. A file without a cursor colour uses its foreground for the cursor. A file without a selection colour gets the colour a quarter of the way from its background to its foreground. A file that is not a colour scheme, or is over 1 MiB, is refused and the config file is left alone.

`boltty-cli import-colors` writes the colours into `terminal_colors` in the config file and also keeps a copy in `terminal-schemes/<file name>.json` next to the config file. Settings > Terminal currently lists only Follow the window theme and the 40 built-in schemes.

`boltty-cli terminal-colors import FILE.palette` prints a Ptyxis palette's `[Dark]` section as `terminal_colors` JSON. It does not save it.

## Your own themes

Themes you save live in `themes/` beside the standard settings file: `$XDG_CONFIG_HOME/boltty/themes/`, or `~/.config/boltty/themes/` when `XDG_CONFIG_HOME` is unset or empty. `--config` does not move that folder. Only when there is no standard config directory does Boltty fall back to a `themes/` folder beside the `--config` file.

A file name is 1 to 64 letters, digits, `-` or `_`, starting with a letter or digit, plus `.json`. The picker id is `user:` plus that stem. The display name comes from `name` in the file. The store accepts up to 128 regular `.json` files, each at most 64 KiB. The themes folder itself must be a directory, not a symlink. An existing destination is refused, not replaced.

| Button | What it does |
| --- | --- |
| Save as new theme | Writes a complete theme under a new file name, selects it, and clears the window colour overrides. Built-ins are never changed |
| Import | Copies a valid theme file in, byte for byte, under a new file name, and selects it for its light or dark appearance |
| Export | Writes the selected theme to a new file. An existing file is never replaced |

Save modified colours as a new theme before you export them. Invalid edits keep the last theme that loaded. A deleted file leaves the picker on the next reload. The window looks at the settings file every 500 ms.

<!-- sources: crates/boltty-state/src/themes.rs (BUILTINS, default_id, MAX_THEME_BYTES, is_retired_color), crates/boltty-state/src/retired.rs, crates/boltty/src/window_theme.rs (chosen_id, shown_appearance, open_store, PICKER_DARK, PICKER_LIGHT), crates/boltty/src/main.rs (with_window_defaults), crates/boltty-state/src/config.rs (theme, corner_roundness, Roundness), crates/boltty/src/settings/pages/themes.rs, crates/boltty-state/src/omarchy.rs, crates/boltty/src/omarchy_follow.rs, crates/boltty-state/src/theme_store.rs, crates/boltty-state/src/terminal_schemes.rs, assets/terminal-schemes/schemes.json, crates/boltty-cli/src/colours.rs (import-colors, terminal-colors), crates/boltty/src/tokens.rs (SETTINGS_POLL_MS) -->
