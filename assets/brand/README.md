# Boltty icon

The app icon, symbolic icon and favicon for Boltty. The drawing is a bolt in a terminal: an amber enamel bolt with a
gold edge, set into brushed dark aluminium, with a lit block cursor beside it.

## Files

| File | Use |
|---|---|
| `hicolor/scalable/apps/boltty.svg` | The app icon with every detail, on a 1024 unit canvas. Install as the scalable icon. |
| `hicolor/<N>x<N>/apps/boltty.png` | App icon PNGs for 16, 22, 24, 32, 48, 64, 128, 256 and 512 px. |
| `hicolor/symbolic/apps/boltty-symbolic.svg` | One-colour icon for panels and trays, on a 16 px grid in `currentColor`: the bolt and the cursor. |
| `source/boltty-16.svg`, `-22`, `-24`, `-32` | One drawing for each small size, edges on whole pixels. Each is the source of the PNG of its size; do not scale them up. |
| `source/boltty-mid.svg` | Source of the 48 and 64 px PNGs: the full drawing without its finest detail. |
| `source/boltty-1024.svg` | The full drawing framed for the macOS icon grid (an 824 px body on 1024), for platforms that use it. |
| `favicon/favicon-16x16.png`, `favicon/favicon-32x32.png`, `favicon/favicon.ico` | Favicon PNGs from the 16 and 32 px drawings, and an .ico holding both. |
| `ascii-logo-40.txt`, `ascii-logo-20.txt` | The logo in block characters for the terminal, 40 and 20 columns wide, sampled from the icon's own shape: what `boltty-gui +logo` draws. |

The 128, 256 and 512 px PNGs are rendered from the scalable icon. From 48 px up the icon's body fills nine tenths of
the canvas, so it keeps its size from one file to the next.

## Rendering

The SVGs use only what librsvg draws. Render each PNG with `rsvg-convert -w N -h N`, from the source named above.

All SVGs are plain SVG with a `viewBox`, one `title`, no editor metadata and no scripts, and are under 20 KB each.

## Colours

| Name | Hex | Where |
|---|---|---|
| Amber enamel | `#ffe680`, `#ffbc1f`, `#f06c00` | The bolt, light at the top to deep at the tip |
| Gold edge | `#fff3c9`, `#d9a93f`, `#8c611b` | The wire around the bolt |
| Aluminium | `#7a7d87` to `#17181c` | The body, brushed, with a bright machined edge |
| Face | `#16171b` to `#292b32` | The sunken face the bolt is set in |
| Cursor | `#fff3d6` | The lit cursor |

## Use

- Keep clear space around the icon of at least an eighth of its width.
- Below 48 px use the PNG or drawing made for that size; do not scale the full drawing down.
- Where a surface wants one colour, use the symbolic icon.
- Do not recolour the icon, redraw the bolt or move the cursor.
