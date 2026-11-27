<!-- Modified by the Boltty project; see FORK.md in this crate. -->
# boltty-vte

Forked from [vte](https://crates.io/crates/vte) 0.15.0, the escape-sequence parser of the Alacritty project, by Joe
Wilm, Christian Duerr and the vte contributors. Licensed under Apache-2.0 or MIT (LICENSE-APACHE, LICENSE-MIT).

## Changes by the Boltty project

- `src/lib.rs`: cap std OSC input at base64-encoded 1 MiB plus 64 header bytes; count separators too. On overflow discard the entire OSC through BEL or ST, across chunks, without dispatching its prefix. No-std uses its configured bound with the same discard behavior.
- `src/ansi.rs`: reject malformed OSC 52 parameter counts entirely without logging clipboard values.
- `FORK.md`: record these local modifications and retain the fork notice.

- `src/lib.rs`: APC strings are handed to the new `Perform::apc_dispatch` callback (default no-op) instead of being
  discarded, so the Kitty graphics protocol works. Details in BOLTTY-PATCH.md. Written so it can be offered upstream.
- `src/ansi.rs`: the unhandled-OSC debug log passes its buffer by value, not by reference, which newer clippy
  rejects (`useless_borrows_in_formatting`). Behaviour is unchanged.
- Renamed the package to `boltty-vte` and the library to `boltty_vte`; `publish = false`.
- `examples/parselog.rs` and one doc example: `vte::` renamed to `boltty_vte::`.
