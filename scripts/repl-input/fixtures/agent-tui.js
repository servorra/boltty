// A stand-in for an inline agent TUI (Claude Code, Codex): node running a script, the terminal raw, a few lines
// drawn inline without the alternate screen, one key read and named.
"use strict";

process.stdin.setRawMode(true);
process.stdout.write("╭─ agent ─╮\r\n│ ready   │\r\n╰─────────╯\r\n");
const quit = setTimeout(() => process.exit(2), 20000);
process.stdin.once("data", (data) => {
  clearTimeout(quit);
  process.stdin.setRawMode(false);
  process.stdout.write(`agent got ${data.toString()}\r\n`);
  process.exit(0);
});
