# Rust sources may begin with #![attribute] lines; those are not shebangs.
%global __brp_mangle_shebangs_exclude_from ^%{_prefix}/src/debug/

Name:           boltty
Version:        2.11.0
Release:        1%{?dist}
Summary:        GPU-rendered terminal for coding agents
# Boltty is MIT OR Apache-2.0; its bundled fonts are OFL-1.1 (Geist, Geist Mono, JetBrains Mono, Inter) and Bitstream-Vera (DejaVu).
License:        (MIT OR Apache-2.0) AND OFL-1.1 AND Bitstream-Vera
URL:            https://github.com/servorra/boltty
Source0:        https://github.com/servorra/boltty/archive/v%{version}.tar.gz#/boltty-%{version}.tar.gz
BuildRequires:  cargo
BuildRequires:  rust
# Saved history links the system SQLite (rusqlite without its bundled copy).
BuildRequires:  sqlite-devel
Provides:       bundled(crate(boltty-vt)) = 0.26.0
Provides:       bundled(crate(boltty-vte)) = 0.15.0

%description
Boltty is a GPU-rendered terminal with tabs, split panes, and a local socket
API for coding agents.

%prep
%setup -q

%build
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=8
cargo build --release --locked --offline -p boltty --bin boltty -j 8

%check
"${CARGO_TARGET_DIR:-target}/release/boltty" --help > /dev/null

%install
install -d -m 0755 %{buildroot}%{_prefix} %{buildroot}%{_bindir} \
    %{buildroot}%{_datadir} %{buildroot}%{_datadir}/applications \
    %{buildroot}%{_datadir}/icons %{buildroot}%{_datadir}/icons/hicolor \
    %{buildroot}%{_datadir}/icons/hicolor/scalable %{buildroot}%{_datadir}/icons/hicolor/scalable/apps \
    %{buildroot}%{_metainfodir} %{buildroot}%{_mandir} %{buildroot}%{_mandir}/man1 \
    %{buildroot}%{_licensedir} %{buildroot}%{_licensedir}/%{name}
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/boltty" %{buildroot}%{_bindir}/boltty
install -Dm644 packaging/linux/boltty.desktop %{buildroot}%{_datadir}/applications/boltty.desktop
install -Dm644 packaging/linux/com.servorra.Boltty.metainfo.xml %{buildroot}%{_metainfodir}/com.servorra.Boltty.metainfo.xml
# The icon cache is refreshed by RPM's file trigger of gtk-update-icon-cache, so no scriptlet is needed.
cp -r assets/icons/hicolor/. %{buildroot}%{_datadir}/icons/hicolor/
find %{buildroot}%{_datadir}/icons/hicolor -type f -exec chmod 0644 {} +
install -Dm644 packaging/linux/boltty.1 %{buildroot}%{_mandir}/man1/boltty.1
# A setgid build directory would otherwise pass its setgid bit to every directory here;
# only a five-digit mode clears it (GNU chmod keeps it for 0755).
find %{buildroot} -type d -exec chmod 00755 {} +

%files
%license LICENSE-MIT LICENSE-APACHE NOTICE
%license assets/fonts/OFL-JetBrainsMono.txt assets/fonts/OFL-Inter.txt assets/fonts/LICENSE-DejaVu.txt
%license assets/fonts/OFL-Geist.txt
%license assets/themes/upstream/LICENSE-Catppuccin assets/icons/LICENSE-lucide.txt
%{_bindir}/boltty
%{_datadir}/applications/boltty.desktop
%{_metainfodir}/com.servorra.Boltty.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/boltty.*
%{_datadir}/icons/hicolor/symbolic/apps/boltty-symbolic.svg
%{_mandir}/man1/boltty.1*

%changelog
* Thu Dec 31 2026 Marc Mironescu <marcm@servorra.com> - 2.11.0-1
- Put tabs together in the project or group you choose

* Wed Dec 30 2026 Marc Mironescu <marcm@servorra.com> - 2.10.0-1
- Drag a tab or project out into a window of its own

* Mon Dec 28 2026 Marc Mironescu <marcm@servorra.com> - 2.9.0-1
- Move a whole project to another window

* Mon Dec 28 2026 Marc Mironescu <marcm@servorra.com> - 2.8.1-1
- Window buttons, moving and resizing on GNOME

* Sun Dec 27 2026 Marc Mironescu <marcm@servorra.com> - 2.8.0-1
- Up and Down use your saved history

* Sun Dec 27 2026 Marc Mironescu <marcm@servorra.com> - 2.7.2-1
- Text fields that edit like normal ones

* Sat Dec 26 2026 Marc Mironescu <marcm@servorra.com> - 2.7.1-1
- No secret in a copied command

* Sat Dec 26 2026 Marc Mironescu <marcm@servorra.com> - 2.7.0-1
- Agents come back after a reboot

* Sat Dec 26 2026 Marc Mironescu <marcm@servorra.com> - 2.6.7-1
- Panes go on after a sleep

* Fri Dec 25 2026 Marc Mironescu <marcm@servorra.com> - 2.6.6-1
- Safer remote windows, smaller scrollback

* Fri Dec 25 2026 Marc Mironescu <marcm@servorra.com> - 2.6.5-1
- Far less memory and processor time

* Wed Dec 23 2026 Marc Mironescu <marcm@servorra.com> - 2.6.4-1
- The side tabs scroll again

* Wed Dec 23 2026 Marc Mironescu <marcm@servorra.com> - 2.6.3-1
- Quick typing with many tabs open, and windows with many panes close at once

* Sat Dec 19 2026 Marc Mironescu <marcm@servorra.com> - 2.6.2-1
- On Wayland, a tab dropped on another window that the session server refuses is no longer reported as taken to the window it came from.

* Fri Dec 18 2026 Marc Mironescu <marcm@servorra.com> - 2.6.1-1
- The side tabs are cached, so typing stays quick with many tabs.
- Restored windows come back when the server stopped before them.
- Window gates switch the window's own tab.

* Fri Dec 18 2026 Marc Mironescu <marcm@servorra.com> - 2.6.0-1
- Drag tabs between windows on X11 too.
- A right-click menu in the editor.
- An idle window no longer redraws once a second; your tabs come back after logout.
- Focus reports for programs, and the system theme follows the desktop.

* Fri Dec 18 2026 Marc Mironescu <marcm@servorra.com> - 2.5.2-1
- The README shows Settings > Servers, the side shell and a tab dragged between windows.

* Fri Dec 18 2026 Marc Mironescu <marcm@servorra.com> - 2.5.1-1
- Closing a pane gives the keyboard to its neighbour.
- Settings > Servers keeps a running server's name on its card.
- The side shell's bar shows ~ for the home folder.
- A window reconnects after an update without waiting for its own drawing.

* Fri Dec 18 2026 Marc Mironescu <marcm@servorra.com> - 2.5.0-1
- Server instances with Full and Light profiles, and driving one server from another.
- Windows that own their tabs; move, merge and reopen them, and drag tabs between windows on Wayland.
- A shell of the pane's own behind a coding agent (Ctrl+Shift+S).
- Session logs and boltty-cli run; server restart keeps the shells.
- Security updates for serde_json, url and the bundled root certificates.

* Wed Dec 16 2026 Marc Mironescu <marcm@servorra.com> - 2.4.1-1
- The documentation checked against the code and brought up to 2.4.
- Imported colour schemes listed in Settings, and two Settings texts fixed.
- boltty-cli help shows mcp, close, switch and access.

* Wed Dec 16 2026 Marc Mironescu <marcm@servorra.com> - 2.4.0-1
- Gentle motion and smooth scrolling, each with its own setting.
- Classic panes and the help panel in its own window.
- Quicker typing with many busy panes, and fourteen visual refinements.

* Thu Dec 10 2026 Marc Mironescu <marcm@servorra.com> - 2.3.0-1
- Ask and the help panel sign in to Anthropic and xAI as well as take a key.
- System prompts globally, per provider, per model and for Ask and the panel.
- Prompt caching, context windows, compaction and saved conversations.

* Tue Dec 08 2026 Marc Mironescu <marcm@servorra.com> - 2.2.1-1
- Moving between splits no longer shows the tab under Other for a moment.
- NOTICE credits gpui-ce.
- CONTRIBUTING.md with the rules for pull requests.

* Mon Dec 07 2026 Marc Mironescu <marcm@servorra.com> - 2.2.0-1
- The session server reads each pane's output once and sends compact rows, using far less CPU.
- Copy mode in the window and in boltty-cli attach.
- Extended keys, so agents get Shift+Enter without tmux.
- Code folding, a breadcrumb and Go to symbol in the editor.

* Sun Dec 06 2026 Marc Mironescu <marcm@servorra.com> - 2.1.0-1
- Three programs: boltty, boltty-cli and boltty-server.
- Sessions, attach from any terminal, updates that keep shells, restore after a reboot.
- A window for another machine's session server over ssh.
- Settings > Accounts & models with keys in the keyring and ChatGPT sign-in.

* Sat Dec 05 2026 Marc Mironescu <marcm@servorra.com> - 2.0.3-1
- GitHub's language bar counts Boltty itself, not its gate scripts.

* Sat Dec 05 2026 Marc Mironescu <marcm@servorra.com> - 2.0.2-1
- Commands to stop, restart and check the session server, in the command line, the palette and the app menu.

* Sat Dec 05 2026 Marc Mironescu <marcm@servorra.com> - 2.0.1-1
- Boltty's home moves to GitHub, and the README gets a 3D bolt, a demo and new screenshots.

* Sat Dec 05 2026 Marc Mironescu <marcm@servorra.com> - 2.0.0-1
- Boltty 2.0.0: the new window built on gpui-ce, with blocks for agents, side tabs grouped by project, the code editor, Ask and the help panel, the compose box and themes.

* Sun Nov 15 2026 Marc Mironescu <marcm@servorra.com> - 1.7.0-1
- Every setting has a control in Settings; settings live in config.xml, and config.json is converted on first start.
- 40 terminal colour schemes with search and live preview; import from iTerm2, Windows Terminal, Alacritty, Kitty, Ghostty, WezTerm, Konsole, Xresources and Ptyxis.
- Larger default sizes in the style of Ptyxis (11 pt terminal text, 14 px interface, 46 px title bar, 8 px pane gaps), sharp at every display scale.
- New windows open with one or two panes (setting).
- Fixes: the first Up key in full-screen programs, editor frame colour, invisible command-input chips.

* Sat Nov 14 2026 Marc Mironescu <marcm@servorra.com> - 1.6.0-1
- A quieter window: tabs with state dots in the title bar (or vertical tabs), a tools panel with files, recent sessions and agents (Ctrl+Shift+B), and a status line.
- Quiet command blocks with space between them, a meta line with folder, time and duration, red only on failure, hover actions and a sticky line for long commands.
- A command input in every pane: shell colours, history suggestions, Tab completion, history recall and chips; bash and zsh work without setup. Classic mode keeps the shell's prompt.
- Tree-sitter syntax colours in the editor for eleven languages, from the window theme, with line numbers and a current-line highlight.
- Settings: Layout options and a theme picker with colour dots and live preview, including imported Ptyxis palettes.
- The wheel scrolls history again; blocks keep their details after a full-screen program.

* Fri Nov 13 2026 Marc Mironescu <marcm@servorra.com> - 1.5.0-1
- The mouse works in terminal panes as in Ptyxis: clicks, drags and the wheel reach programs that ask for them (mc, vim, htop), in X10 and SGR form; Shift overrides.
- Select text with drag, double-click and triple-click; it goes to the primary selection. Middle click pastes it; Ctrl+Shift+C and Ctrl+Shift+V copy and paste.
- On the alternate screen the wheel sends cursor keys; Ctrl+wheel zooms.
- A right-click menu: copy, paste, links, command blocks, find, splits, agents, reset. Shift+right-click opens it while a program has the mouse, and the pane bar says so.
- A pane closes when its shell exits, its tab with it, and the window after the last one.

* Fri Nov 13 2026 Marc Mironescu <marcm@servorra.com> - 1.4.0-1
- Terminal colours are no longer washed out: they are drawn as the theme sets them, and Boltty picks an 8-bit window surface on Hyprland with RADV.
- Keys match xterm: application cursor mode (mc arrows), F6, Shift and Ctrl with arrows, and Shift+Tab. Command-card focus moved to Ctrl+Shift+F6.
- Cells, bold and faint text match VTE; the cursor blinks like Ptyxis and stops 10 s after the last key.
- Settings > Terminal: font, size, line height, cursor blink and terminal colours apart from the window theme; boltty terminal-colors import FILE.palette reads a Ptyxis palette.

* Thu Nov 12 2026 Marc Mironescu <marcm@servorra.com> - 1.3.2-1

* Thu Nov 12 2026 Marc Mironescu <marcm@servorra.com> - 1.3.0-1
- Start an agent in a pane: the Agent button, Ctrl+Shift+G or boltty agent NAME opens a pane running that tool with agent access for that pane only.
- Recent credits commands an agent ran to the agent.

* Thu Nov 12 2026 Marc Mironescu <marcm@servorra.com> - 1.2.2-1
- File opens that must not follow symlinks use the system flag names, so the guard also holds on ARM64.

* Thu Nov 12 2026 Marc Mironescu <marcm@servorra.com> - 1.2.1-1
- Project rules brought in line with the maintainer's global rules; no change to the program.

* Thu Nov 12 2026 Marc Mironescu <marcm@servorra.com> - 1.2.0-1
- Darker dark themes with richer terminal colours, a new near-black Ink theme, readable joke themes.
- Packages for Debian 13, Ubuntu 26.04 and Arch.

* Tue Nov 10 2026 Marc Mironescu <marcm@servorra.com> - 1.1.0-1
- Saved command history in SQLite, with boltty history to list, search, export and delete it.

* Thu Nov 05 2026 Marc Mironescu <marcm@servorra.com> - 1.0.0-1
- First stable release: the calm look, 13 themes, Settings, Post-AI mode and faster rendering.

* Thu Nov 05 2026 Marc Mironescu <marcm@servorra.com> - 1.0.0~rc.1-1
- Calm look: Stone, Paper, Graphite, Catppuccin and three joke themes; Geist fonts; a new Settings panel.
- Faster typing and scrolling: the window fetches only the rows that changed.
- Post-AI mode, a start-up animation, and system-font fallback for icon glyphs.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.6.1-1
- Each theme has its own terminal colours; colours a program sets exactly are kept.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.6.0-1
- Studio look: rounded pane cards, side rails, command cards, glows and motion.
- Dark, light and follow-the-system themes; colour overrides and font size.
- Settings panel with live reload, export and import.
- Copy, search and clipboard use masked text.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.5.5-1
- Start on systems whose runtime directory allows group search.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.5.4-1
- Document every merged feature, the agent API and masking limits.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.5.3-1
- Send compose drafts larger than 64 KiB in pieces.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.5.2-1
- Add the text editor, session restore and command-finished notifications.

* Wed Nov 04 2026 Marc Mironescu <marcm@servorra.com> - 0.5.1-1
- Keep package versions in step with Cargo and build offline source RPMs.

* Tue Nov 03 2026 Marc Mironescu <marcm@servorra.com> - 0.5.0-1
- Package the current source version and build only the application binary.

* Tue Nov 03 2026 Marc Mironescu <marcm@servorra.com> - 0.3.3-1
- Add Linux distribution packaging.
