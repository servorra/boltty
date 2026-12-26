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
- `Cargo.toml`: removed the `resolver` key. A workspace member's is ignored (the workspace sets it), and Cargo
  warned about it on every build.

- `src/grid/mod.rs`: added non-serialized history-eviction and anchor-revision counters.
  History growth/eviction, history clearing and limit reduction update the eviction count;
  reverse/partial-region scrolling and reset invalidate row anchors. Grid bytes and VT
  behaviour are unchanged. The app invalidates anchors on resize instead of guessing reflow.

- `src/term/snapshot.rs`, `src/grid/snapshot.rs` (new): `Term::save` and `Term::restore` write and read a whole
  terminal (both screens with history and cursors, modes, charsets, tab stops, scroll region, changed colours,
  cursor style, titles, keyboard mode stacks) in boltty-vte's snapshot format, so Boltty's session server can hand
  its terminals to a newer build of itself. Each struct is destructured without `..`, so a new field does not
  compile until it is saved. Selection and damage are not saved (a restored terminal starts fully damaged).
  Restore checks every size and position. `grid/storage.rs` and `grid/row.rs` fields and `CellExtra`'s fields are
  `pub(crate)` for this.
- `src/tty/unix.rs`: `tty::adopt` builds a `Pty` from a kept master fd and the pid of a program this process
  already parents (started before an `exec` of a newer build); its exit is read with `waitpid`. `Pty::pid` gives
  the pid either way; `Pty::child` returns `None` for an adopted program.
- `src/tty/unix.rs`: `Pty::release` gives the master fd and pid back without SIGHUP or wait, for the update to
  hand to the next build. `src/term/snapshot.rs`: `Term::config`, so a restored terminal gets the same options.
- `src/tty/mod.rs`, `src/tty/unix.rs`: `Options::open_files_limit` lets the caller restore `RLIMIT_NOFILE` in the
  child before `exec` when the parent raised its own open-files soft limit.

- `src/term/mod.rs`: extended keys. `TermMode::EXTENDED_KEYS` is set when a terminal is made with
  `Config::kitty_keyboard` and kept across resets and hand-overs (the modes are saved), and Kitty's keyboard protocol
  and modifyOtherKeys answer only while it is set. Only `Config::kitty_flags_kept` apply (Boltty keeps disambiguate and
  all keys as escape codes); the stack remembers what applies, so `CSI ? u` names it, and `CSI = flags ; mode u`
  changes the top of the stack too (upstream changed only the active modes). modifyOtherKeys (`CSI > 4 ; n m`, asked
  with `CSI ? 4 m`) is kept as `TermMode::MODIFY_OTHER_KEYS_1` or `_2`. `Config::report_asked_flags` exists only for a
  planted gate fault. A full keyboard mode stack drops its own oldest entry (upstream took the title stack's).

- `src/grid/row.rs`, `grid/mod.rs`, `grid/storage.rs`, `grid/resize.rs`, `grid/snapshot.rs`, `term/cell.rs`: trimmed
  rows. `Term::trim_history`, called about once a second, drops the trailing run of equal cells of each history row but
  for one; `Row` keeps its width, and the cells past the stored ones read as the last stored one. A write stores every
  cell again first. During a flood of output the newest 10,000 rows are left alone. Rows made ahead of use store one cell. Resize trims each row as
  soon as it is finished. Serialized and saved rows are written at full width, so their formats are unchanged. The
  range operators on `Row` are gone; `Row::cells_mut` borrows cells to write, used in `src/term/mod.rs`.
- `src/grid/row.rs`: `Row::grow` marks the cells the row had as occupied, unless they end like the new blank ones.
  Upstream could leave a coloured background in a row that was widened and reused.
- `src/faults.rs` (new), `Cargo.toml`: the `faults` feature, off by default, for the faults our gates plant.
- `src/term/mod.rs`, `src/grid/mod.rs`: a terminal never reaches a state its own saved form refuses. A scroll region
  below the screen is ignored, as in xterm; scrolling part of the screen no longer moves a view scrolled back into the
  history; the vi mode cursor stays inside the grid when the screens are swapped. `src/term/snapshot.rs`,
  `src/grid/snapshot.rs`: such a state from an older build is put inside its limits when read, not refused.

## Upstream fixes

Check Alacritty's releases every release or two and port relevant fixes here, noting each one in this file.
