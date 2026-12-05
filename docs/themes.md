# Themes

Boltty has 18 built-in themes. Settings → Appearance picks one for dark and one for light
appearance, and saves, imports and exports your own themes as JSON.

## Choose a theme

`theme` chooses `dark`, `light`, `system` or `omarchy` (see [Omarchy](#omarchy)). `theme_dark` and `theme_light` name the
palette for each appearance; both default to Graphite in the new window (Stone in the old one). Each picker accepts only matching
appearances. Config `colors` overrides individual theme colours.

| Theme | Appearance | Config ID |
| --- | --- | --- |
| Stone | Dark / light | `stone-dark`, `stone-light` |
| Paper | Dark / light | `paper-dark`, `paper-light` |
| Graphite | Dark / light | `graphite-dark`, `graphite-light` |
| Neutral | Dark / light | `neutral-dark`, `neutral-light` |
| Zinc | Dark / light | `zinc-dark`, `zinc-light` |
| Ink | Dark | `ink` |
| Catppuccin Latte | Light | `catppuccin-latte` |
| Catppuccin Frappé | Dark | `catppuccin-frappe` |
| Catppuccin Macchiato | Dark | `catppuccin-macchiato` |
| Catppuccin Mocha | Dark | `catppuccin-mocha` |
| AI Bedazzled | Dark | `ai-bedazzled` |
| Unicorn Tears | Light | `unicorn-tears` |
| Unicorn Vomit | Dark | `unicorn-vomit` |

Stone is warm grey; Paper is warmer; Graphite is neutral; Neutral is pure grey and Zinc a grey with a slight blue lean (both are checked by `scripts/themes/check_contrast.py`); Ink is near-black with blue buttons. Catppuccin keeps its upstream
palette. The last three use gradients and glows: violet/blue, soft pastels and a rainbow.
Every built-in theme except Catppuccin keeps interface text and terminal colours at 4.5:1 contrast or more (3:1 for dim grey hints), the joke themes included. Custom colours are not checked.

```json
{"theme":"system","theme_dark":"catppuccin-mocha","theme_light":"paper-light"}
```

## Omarchy

On Omarchy, the new window can follow Omarchy's current theme. Settings → Appearance then
starts with an **Omarchy** card, shown only while `~/.local/state/omarchy/current/theme/colors.toml` exists, showing
that theme in miniature; choosing it writes `"theme": "omarchy"` and nothing else. After `omarchy theme set` the
window takes the new colours within about half a second. While the file is briefly gone (Omarchy moves a new theme
folder into place) or removed, the colours last taken stay.

A settings file that chooses no colours at all (none of `theme`, `theme_dark`, `theme_light`, `terminal_colors`,
`colors`) follows Omarchy by default while the file exists; anywhere else Graphite stays the default. Nothing is
written for this. Picking a theme, Follow the system or Save as new theme leaves Omarchy.
On Omarchy, following is that row's default: it offers **Reset to default** only while the window does not follow,
and the reset leads back to following, with colours and saved themes in the file kept (`"theme": "omarchy"` is written
where they would otherwise read as a choice against it).

A window colour, a terminal colour or a terminal colour scheme picked in Settings while the window follows Omarchy
changes only that: it lies on top, and the window and every other colour keep following. If the file chose no
colours until then, `"theme": "omarchy"` is written with the pick. **Reset page to defaults** on Appearance takes
the window colour overrides out and leads back to following Omarchy, also while terminal colours remain (they are
reset on the Terminal page).

Boltty only reads the file, a regular file of at most 64 KiB, and fills in a key the theme leaves out as Omarchy's
own `omarchy-theme-color` does (`color0` to `color15`, `bg`, `fg`, `purple`, a missing `orange` from yellow, a missing
accent from blue, light or dark from `mode`, `theme_type`, a `light.mode` file or the background). It maps them so:

| Boltty | Omarchy |
| --- | --- |
| Background, terminal background | `background` |
| Sidebar, card | `lighter_background` in a dark theme, `dark_background` in a light one (S) |
| Muted, accent, sidebar accent / pressed | S mixed 7 % / 12 % toward `foreground` |
| Foreground / muted foreground | `foreground` / `light_foreground` |
| Border / input | `foreground` at 9 % / 13 % opacity |
| Ring, primary / primary pressed | `accent` / `accent` mixed 8 % toward `background` |
| Primary foreground | `background` |
| OK, error, agent | `green`, `red`, `orange` |
| Terminal ANSI 0-15 | `background`, the six colours, `foreground`, `muted`, the six bright ones, `bright_foreground` |
| Terminal cursor, selection | `bright_foreground`, `selection` |

A key that is not a `#rrggbb` colour, or that nothing fills in, takes Graphite's own value wherever it is used, and
the status line names it: "Omarchy theme: using Graphite for red, yellow (missing or not #rrggbb in colors.toml)".
A file with no colours at all, and `"theme": "omarchy"` without the file, show Graphite with a notice of their own.

## Your own themes

Use `$XDG_CONFIG_HOME/boltty/themes/`, or `$HOME/.config/boltty/themes/` when
XDG_CONFIG_HOME is empty or unset. `--config PATH` does not move this folder.
`workshop.json` has the ID `user:workshop`; its display name comes from `name`.
Filename stems use 1–64 letters, digits, `-` or `_`, starting with a letter or digit.

The Appearance actions being connected are:
- **Save as new theme:** save a complete edited copy under a new filename. Built-ins never change.
- **Export theme:** write a theme to a new file for sharing. Existing files are not replaced.
- **Import theme:** validate a file and copy it into the themes folder under a new filename.

User import/export preserves file bytes. Invalid edits keep the last successfully loaded
version; deleted files leave the picker on reload. The store accepts up to 128 regular `.json`
files, each at most 64 KiB, and rejects symlinks. UI reload/error reporting is still pending.

See the [complete JSON example](theme-format.md), [configuration](config.md), or
[theme storage API](theme-settings-api.md) for developer details.
