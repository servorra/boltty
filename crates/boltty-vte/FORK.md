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
- `src/snapshot.rs` (new): a small versioned-by-the-caller binary writer and reader with checked lengths, used to
  save parser and terminal state in one process and read it in another.
- `src/lib.rs`, `src/params.rs`: `Parser::save` and `Parser::restore` (std only) write and read the whole parser
  state, including a sequence or UTF-8 character cut off between two reads; restore refuses values the parser could
  not reach itself. Parser states get fixed numbers for this. The test dispatcher records APC strings.
- `src/ansi.rs`: `Processor::save` and `Processor::restore` for the std processor: the parser, the character REP
  repeats, and a synchronized update in progress with its bytes and the time left before its deadline.
  Boltty's session server uses these to hand its terminals to a newer build without ending the programs in them.
- `src/ansi.rs`: `Processor::advance_watched` and the `Watcher` trait: besides the `Handler`, a caller can watch
  what the processor parses (printed characters, C0 controls, every OSC and APC string, the end of each CSI and ESC
  sequence), each item after the handler has acted on it, also when a synchronized update ends. Boltty reads its
  shell marks and images this way in the same parse, instead of running a second parser over the same bytes.
  `advance` is unchanged (it watches nothing).
- `src/ansi.rs`: `Processor::stop_sync_watched` ends a synchronized update for a caller that watches, and
  `SYNC_UPDATE_TIMEOUT` is public, so Boltty's session server can show an update whose end never comes.
- Renamed the package to `boltty-vte` and the library to `boltty_vte`; `publish = false`.
- `examples/parselog.rs` and one doc example: `vte::` renamed to `boltty_vte::`.
