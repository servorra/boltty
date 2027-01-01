# Projects and side tabs

Tabs can sit across the top of the window or down one side. Grouping puts every tab of a Git repository under one header. The tools panel lists files, changes, recent items and agents beside the panes.

## Tabs

Settings > General > Layout > **Tabs** is **Top** or **Side** (`tab_style` `horizontal` or `vertical`). Top is the default. Side tabs sit on the left by default (`side_tabs_side` `left` or `right`).

A side-tab row shows the program, a badge for its state, the title, and the git branch or folder. A split tab can show a row for each pane. With top tabs, the same states show as a dot before the title.

The title bar's first button folds the side column to a rail of icons. The icons still list every tab. `Ctrl+Shift+B` shows or hides the tools panel for this window.

## Grouping by project

**Group by project** is on by default (`tab_groups` `project` or `none`). A project is the Git work tree of the focused pane's folder, keyed by that tree's top folder. A linked worktree belongs to its repository's main folder, so the repository and its worktrees are one project. A submodule stays its own project. A folder outside any work tree, or one that does not exist, is not a project. A tab can also be put in [another project or a group of your own](#putting-tabs-together).

With grouping on, each project has a header that folds or opens in place. Any number of projects can be open at once; a project Boltty has not seen before opens when it holds the active tab and starts folded otherwise. Tabs in no project are grouped as **Other**, last. With grouping off, every tab is one list.

The header's label is the folder name. Where two projects share that name, parent folders are added until the labels differ. Folder names are escaped before they are drawn.

**Change counts** is on by default (`change_counts`). A side tab then shows how many lines the folder's work tree has added and removed since the last commit. The input can show the same counts as a chip, for example `8 files +11 −8`. Boltty reads the repository's files itself and does not run `git`. It looks again when something in the folder changed. If your home folder is itself a repository, only the files that repository tracks count there.

## Hierarchy lines

Side tabs and the Files tree can draw the list as a tree. **Git graph** is the default (`side_tab_lines` `graph`, `files_tree_lines` `graph`).

| Style | Side tabs | Files tree | What you see |
| --- | --- | --- | --- |
| Git graph | yes | yes | Lines 1.5 px wide, at 78% opacity, with a start dot and a turn into each child |
| Quiet | yes | yes | Lines 1 px wide, fainter (18% in dark, 30% in light) |
| Trace | yes | yes | Lines 1 px wide, fainter still (14% in dark, 24% in light) |
| Cards | yes | no | No lines. The open project's tabs are cards. Other projects' tabs are one line each |
| Off | yes | yes | No lines |

A guide runs down under each open parent and turns with an 8 px quarter circle into each child. The lines take no clicks. A state is always also a badge and a word.

The **Line style** button at the head of the side tabs, and of the Files tab, lists that list's styles and saves the pick. While a side-tab row has the keyboard, `L` takes the next style and `Shift+L` the one before. The same keys work in the Files tree, which has no Cards style. In a terminal, an editor or the filter field, `L` is an ordinary letter.

## Folding

Click a project header to fold or open it. A folded project still shows how many of its tabs need you. Which projects are open survives a restart, in `side-folds.json` under `$XDG_STATE_HOME/boltty`, or `~/.local/state/boltty` when `XDG_STATE_HOME` is unset or empty. A project you have not seen before opens when it holds the shown tab.

A project can move to another window with all its tabs and open files: drag its header onto that window, or out onto the desktop for a new window, or right-click it for **Move project to new window** and **Move project to window**. See [Windows](terminal.md#windows).

The filter field at the head of the side column says **Filter tabs**. It narrows the list.

## Needs you

A tab needs you when its program is waiting for input. A full-screen program waiting on the alternate screen does not count: that wait is idle. A bell or a notification also marks the tab, and so does a shell back at its prompt after a command that finished, with or without an error, while its tab was not shown: that mark holds until the tab is shown, and a failed or done row keeps its own mark beside it. The header says `1 needs you` or `2 need you`.

The mark holds for two looks after the program stops waiting, so a program that reads again after each key does not flicker. It clears at once when the program exits, another program comes to the front, or the shell is back.

## The project switcher

With side tabs and grouping on, `Ctrl+Alt+P` or the title bar's project button opens the project switcher. With grouping off, or with top tabs, the key opens nothing and there is no button.

The list follows the side column's order. Each row shows how many tabs the project has and how many need you. Type to filter (**Filter projects**). Up and Down move. Enter or a click brings that project's last-focused tab forward and unfolds its header. The other headers keep their fold. `Ctrl+Alt+P` again, or Escape, closes the switcher.

## Jumping and the switcher

With side tabs, `Ctrl+1` to `Ctrl+9` go to that tab in the list's order from the top. Folded projects' tabs are counted. The numbers show while Ctrl is held and the window is active.

`Ctrl+Tab` opens the tab switcher and steps through tabs by recent use while Ctrl is held. Releasing Ctrl goes to the selected tab. `Ctrl+Shift+Tab` steps back. Escape closes the switcher.

## Renaming a tab

`Ctrl+Shift+R` anywhere, F2 on a side-tab row, two clicks on a tab's title, or **Rename tab** in the tab's menu or the palette puts a field in the title's place. Enter saves. Escape cancels. A click elsewhere saves only a changed text. An empty name goes back to the automatic title. **Use automatic name** in the tab's menu does the same.

The session server stores the name. With the side tabs folded to icons, nothing opens and the status line says: `Side tabs are too narrow to rename here; widen them.` In a terminal pane, F2 goes to the program. In the editor, F2 renames a symbol.

## Worktree tabs

The arrow beside **New tab**, in the title bar and the side tabs, opens a menu:

- **New tab**
- **New worktree tab...**
- **Start an agent in a new worktree...** (hidden with AI features off)
- **Worktrees of <name>...**

The palette has the same entries. Outside a repository the worktree rows are disabled and the menu says `This folder is not in a git repository.` With no git on the PATH it says `Worktrees need git, which is not on the PATH.`

The New worktree dialog is filled from the focused pane: Branch, From, Folder and, for an agent, Task. The folder starts from `worktree_folder`, which defaults to `{repository}.worktrees/{branch}`. `{repository}` is the repository's main folder. `{branch}` is the branch with `/` made `-`. A folder that already exists is refused. A name or a task that starts with `-` is refused.

The command is shown before it runs. After Create it runs in the new tab's own shell, quoted for that shell: `git worktree add`, then a move into the folder, then the agent, each only if the one before succeeded. Nothing is created while the dialog is open. Enter creates. Escape closes.

**Worktrees of <name>** reads the repository's own records each time it opens. Each row shows the branch, folder, uncommitted changes and how its commits stand against the main folder's branch, with **Open tab** and **Remove...**. Remove is held for the main folder, a locked worktree, uncommitted or untracked changes, a folder a tab is open in, and a folder another program runs in. The question names the ignored files the removal deletes, with their sizes. Keep it has the keyboard. **Remove folder** looks again first, then runs `git worktree remove` in a new tab of the main folder. Boltty never deletes a branch, never forces a removal, and closing a tab never touches its folder.

## Putting tabs together

Boltty groups tabs by the folder they work in. When work that belongs together runs in different folders, put it together
yourself: drag a tab onto another project, on its header (which lights up) or between its tabs. On a folded project's
header it goes to the end. It stays there when its program changes folder, after an update and after a restart of the
computer.

**New group**: while you drag a tab, a place for a new group shows below the list. Drop the tab there and type the group's
name in its header; Enter keeps it and Esc leaves the tab where it was. A group is there as long as it has a tab, and two
groups cannot have the same name. Right-click its header for **Rename group…** and **Break up group**, which puts its tabs
back with their folders' projects.

Without the mouse: **Move to project…** in a tab's menu, or **Move tab to project…** in the palette, lists the other
projects and groups. **Back to its folder's project** undoes the move.

Only the place in the list changes. The folder, the Git branch, the files and the changes are those of the folder the tab
works in, which its second line shows, with the whole path and the branch in its tooltip. The panes of a split stay
together. A tab opened from a moved one joins the same project or group, and moving a project or group to another window
takes every tab shown in it. A tab cannot be put in Other. With a session server from before 2.11.0 the menu entry is
greyed until the server is updated.

## Moving tabs and projects

Drag a tab's row in the side tabs to move it within its project or into another one, or a project's header to move the
whole project. A press that moves more than 4 px is a drag, and less is a click. A 2 px line shows where it will land. The
tabs outside any repository (Other) stay last. Esc cancels a drag.

`Ctrl+Shift+PageUp` and `Ctrl+Shift+PageDown` do the same moves one place at a time: from a side tab row that tab, from a
project's header that project, and from a pane the shown tab. While the side tabs are on, a program in a pane does not get
these two keys. The palette has Move tab up, Move tab down, Move project up and Move project down. The order is the
session server's tab order, so every window shows it and it survives closing the window. The full rules are in
[moving tabs and projects](terminal.md#moving-tabs-and-projects).

## Side tab menu

A side tab's menu has **Copy attach command**, which puts `boltty-cli attach NAME` on the clipboard, and **Detach other
clients**, which covers the session in the other windows that show it. A side tab counts the other windows that show it. See
[sessions](terminal.md#sessions).

## Side panels

Settings > General > Layout also sets where the panels sit. Each change applies at once.

| Row | Key | Default |
| --- | --- | --- |
| Tabs | `tab_style` | Top (`horizontal`) |
| Side tabs | `side_tabs_side` | Left |
| Tools panel | `tools_panel_side` | Auto: right with side tabs, left with top tabs |
| On the same side | `side_panel_order` | Tabs at the edge (`tabs-outside`) |
| Group by project | `tab_groups` | On (`project`) |
| Change counts | `change_counts` | On |

**On the same side** is dimmed while the panels sit on different sides. Its other choice is **Tools at the edge** (`tools-outside`).

The tools panel itself is on by default (`tools_panel` `on` or `off`). Settings > Appearance > Panels turns it off, and turns each tool on or off.

## The tools panel

The panel offers four tools, in this order: **Files**, **Changes**, **Recent** and **Agents** (`tools`). With AI features off there is no Agents switch. **Reset to default** on the first switch, and **Reset page to defaults**, turn all four on again.

**Files** is a tree of the shown pane's folder, with the same line styles as the side tabs except Cards. **Changes** lists that folder's work tree against the last commit. A click opens the file in the editor as a review. See [the editor](editor.md).

## Narrow windows

A pane keeps at least 60 columns while the panels can give way. The tools panel hides first. If that is still not enough, the side tabs fold to their icon column. Both come back as soon as the window is wide enough. This is not a setting: your own fold of the side column, and `tools_panel`, are left as they are. The help panel does not give way.

<!-- sources: crates/boltty-state/src/config.rs (tab_style, tab_groups, side_tab_lines, files_tree_lines, side_tabs_side, tools_panel_side, side_panel_order, tools, change_counts, worktree_folder, CLOSE defaults), crates/boltty-state/src/project.rs (project_of, worktree_of), crates/boltty/src/main_window/side_tabs.rs, crates/boltty/src/main_window/project_switcher.rs, crates/boltty/src/main_window/tab_rename.rs, crates/boltty/src/main_window/worktree_tabs.rs, crates/boltty/src/main_window/line_style_menu.rs, crates/boltty/src/main_window/give_way.rs, crates/boltty/src/tree_lines.rs, crates/boltty/src/tokens.rs (TREE_LINE_*), crates/boltty/src/settings/pages/general.rs, crates/boltty-state/src/platform.rs (state_folder) -->
