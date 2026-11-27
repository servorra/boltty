<!-- Modified by the Boltty project; see FORK.md in this crate. -->
# boltty-vt

Forked from [alacritty_terminal](https://crates.io/crates/alacritty_terminal) 0.26.0, the terminal engine of
[Alacritty](https://github.com/alacritty/alacritty), by Christian Duerr, Joe Wilm and the Alacritty contributors.
Licensed under Apache-2.0 (LICENSE-APACHE). Upstream's CHANGELOG.md is kept as it was.

## Changes by the Boltty project

- Renamed the package to `boltty-vt` and the library to `boltty_vt`; `publish = false`.
- Depends on `boltty-vte` (our fork of vte) through the dependency name `vte`, so the source still says `vte::`.
- `tests/ref.rs` and one doc example in `src/term/mod.rs`: `alacritty_terminal::` renamed to `boltty_vt::`.

- `src/term/mod.rs`: bound OSC 52 stores to 1 MiB decoded (including a pre-decode encoded bound); ignore non-clipboard selections for stores and loads.
- `src/event.rs`: redact clipboard store values from Debug output.
- `src/tty/unix.rs`: `ShellUser::from_env` allows `clippy::question_mark`; the suggested `?` would move the passwd
  entry that the later fields still read. Behaviour is unchanged.
- `FORK.md`: record these local modifications and retain the fork notice.

- `src/grid/mod.rs`: added non-serialized history-eviction and anchor-revision counters.
  History growth/eviction, history clearing and limit reduction update the eviction count;
  reverse/partial-region scrolling and reset invalidate row anchors. Grid bytes and VT
  behaviour are unchanged. The app invalidates anchors on resize instead of guessing reflow.

## Upstream fixes

Check Alacritty's releases every release or two and port relevant fixes here, noting each one in this file.
