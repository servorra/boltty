"""The fixed output corpora of the CPU 2.2 gate (gate_cpu_22.py): what a pane prints, byte for byte.

Every corpus is built here from code, the same bytes on every run, so the golden files recorded from one build can be
compared with another. Nothing in them is a real credential: the secrets of the masking corpus are made up from fixed
words and repeated letters.
"""

from __future__ import annotations

import base64
import struct
import zlib

ESC = "\x1b"
BEL = "\x07"
ST = ESC + "\\"

# The made-up secrets of the masking corpus. The password is the value of a variable named like a password in the
# server's environment, so the server masks it wherever it is printed.
TOKEN = "ghp_" + "Q" * 36
PASSWORD_VARIABLE = "GATE_DB_PASSWORD"
PASSWORD = "corpus-pass-" + "x" * 20
KEY_BODY = [("GATEKEYBODY" + "A" * 53)[:64] for _ in range(6)]


def png(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    """A small PNG of one colour: the iTerm2 image's file."""

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    row = b"\x00" + bytes(rgb) * width
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(row * height, 9))
        + chunk(b"IEND", b"")
    )


def osc7(path: str, end: str = BEL) -> str:
    # No host: a terminal takes OSC 7 only for its own machine, and an empty host is this machine.
    return f"{ESC}]7;file://{path}{end}"


def bash_block(cwd: str, command: str, output: str, code: int) -> str:
    """A bash prompt with OSC 133 marks ended by BEL, the command, its output and its exit code."""
    return (
        osc7(cwd)
        + f"{ESC}]133;A{BEL}gate@host:{cwd}$ {ESC}]133;B{BEL}{command}{ESC}]133;C{BEL}\r\n"
        + output
        + f"{ESC}]133;D;{code}{BEL}"
    )


def fish_block(cwd: str, command: str, output: str, code: int) -> str:
    """A fish prompt: marks ended by ST, the extra fields fish sends, OSC 7 ended by ST."""
    url = command.replace(" ", "%20")
    return (
        osc7(cwd, ST)
        + f"{ESC}]133;A;click_events=1{ST}{ESC}[1;32mgate{ESC}[0m {cwd}> {ESC}]133;B{ST}{command}"
        + f"{ESC}]133;C;cmdline_url={url}{ST}\r\n"
        + output
        + f"{ESC}]133;D;{code}{ST}"
    )


def lines(texts: list[str]) -> str:
    return "".join(text + "\r\n" for text in texts)


def states() -> bytes:
    """The P2 corpus: shell marks of bash and fish, OSC 7, notifications (OSC 9 and 777), a clipboard write (OSC 52),
    a 10,000-line scroll, the alternate screen, a clear, kitty and iTerm2 images, a scroll region, and colours
    and wide characters on the last screen, ending at an open prompt."""
    parts = [
        bash_block("/home/gate", "echo hello", lines(["hello"]), 0),
        # Notifications: OSC 9 and OSC 777 notify.
        bash_block("/home/gate", "notify", f"{ESC}]9;build finished{BEL}{ESC}]777;notify;Tests;all 12 passed{ST}", 0),
        # A clipboard write.
        bash_block("/home/gate", "copy", f"{ESC}]52;c;{base64.b64encode(b'copied by the corpus').decode()}{BEL}", 0),
        # The 10,000-line scroll, inside a block.
        bash_block("/home/gate/src", "seq 10000", lines([f"line {n:05d}" for n in range(1, 10001)]), 0),
        # A full-screen program on the alternate screen, which leaves the normal screen as it was.
        bash_block(
            "/home/gate/src",
            "vim",
            f"{ESC}[?1049h{ESC}[H{ESC}[2J{ESC}[5;10Hon the alternate screen{ESC}[24;1H-- INSERT --{ESC}[?1049l",
            0,
        ),
        # A clear of the visible screen, then a block on the cleared screen.
        f"{ESC}[H{ESC}[2J",
        bash_block("/home/gate/src", "echo after clear", lines(["after clear"]), 0),
        # A kitty image (raw RGB, 2 x 2) placed at the cursor, then text after it.
        bash_block(
            "/home/gate/src",
            "icat",
            f"{ESC}_Gf=24,s=2,v=2,a=T,i=7;{base64.b64encode(bytes([255, 0, 0] * 4)).decode()}{ST}after kitty\r\n",
            0,
        ),
        # An iTerm2 inline image (a PNG, 4 x 2).
        bash_block(
            "/home/gate/src",
            "imgcat",
            f"{ESC}]1337;File=name={base64.b64encode(b'dot.png').decode()};inline=1;"
            f"size={len(png(4, 2, (0, 0, 255)))}:{base64.b64encode(png(4, 2, (0, 0, 255))).decode()}{BEL}"
            "after iterm\r\n",
            0,
        ),
        # A scroll region: lines scroll inside rows 3 to 8 only, then the region is reset.
        bash_block(
            "/home/gate/src",
            "region",
            f"{ESC}[3;8r{ESC}[8;1H" + "".join(f"\nregion line {n}" for n in range(12)) + f"{ESC}[r{ESC}[24;1H\r\n",
            0,
        ),
        # Colours: 16, 256 and true colour, bold, inverse, underline; wide and combining characters.
        bash_block(
            "/home/gate/src",
            "ls --color",
            lines(
                [
                    f"{ESC}[31mred{ESC}[0m {ESC}[1;34mbold blue{ESC}[0m {ESC}[7minverse{ESC}[27m {ESC}[4munder{ESC}[24m",
                    f"{ESC}[38;5;208mindexed 208{ESC}[0m {ESC}[38;2;10;200;30;48;2;40;0;80mtrue colour{ESC}[0m",
                    "wide: 漢字かな 🙂 combining: é ä",
                ]
            ),
            2,
        ),
        # Fish in another folder; a failed command.
        fish_block("/home/gate/fish", "ls -la", lines(["total 0", "drwx------ 2 gate gate 40 ."]), 0),
        fish_block("/home/gate/fish", "false", "", 1),
        # Bracketed paste and cursor keys modes on, an open prompt with no command yet.
        f"{ESC}[?2004h{ESC}[?1h"
        + osc7("/home/gate/fish", ST)
        + f"{ESC}]133;A{ST}gate /home/gate/fish> {ESC}]133;B{ST}",
    ]
    return "".join(parts).encode("utf-8")


def secrets() -> bytes:
    """The P3 corpus: blocks whose output holds a token, the answer to a password prompt (the value of a password
    variable of the server's environment) and a private key, and a block whose command holds the token."""
    key = lines(["-----BEGIN OPENSSH PRIVATE KEY-----", *KEY_BODY, "-----END OPENSSH PRIVATE KEY-----"])
    parts = [
        bash_block("/home/gate", "cat token.txt", lines([f"token: {TOKEN}", "after token"]), 0),
        bash_block("/home/gate", "./login", lines(["Password: " + PASSWORD, "logged in"]), 0),
        bash_block("/home/gate", "cat ~/.ssh/id_ed25519", key + lines(["after key"]), 0),
        bash_block("/home/gate", f"export GH={TOKEN}", "", 0),
        bash_block("/home/gate", "echo plain", lines(["plain"]), 0),
    ]
    return "".join(parts).encode("utf-8")


def plain(size: int) -> bytes:
    """The P1 corpus: `size` bytes of plain lines (63 letters and a newline), cut to exactly `size`."""
    line = b"a" * 63 + b"\n"
    return (line * (size // len(line) + 1))[:size]


# A block's output is kept up to 1 MiB of its text (one "\n" per line end), and cut there.
BLOCK_LIMIT = 1 << 20
FILLER_LINE = "f" * 63


def filler(tail: int) -> str:
    """The output text that fills a block to `BLOCK_LIMIT - tail` bytes: whole lines of 63 f's, then, when bytes are
    left, f's and one space up to that size (the space keeps what follows a word of its own)."""
    whole = (BLOCK_LIMIT - tail) // 64
    rest = BLOCK_LIMIT - tail - whole * 64
    return "".join(FILLER_LINE + "\n" for _ in range(whole)) + ("f" * (rest - 1) + " " if rest else "")


def as_output(text: str) -> str:
    """Output text as a program prints it: each "\n" as CR LF."""
    return text.replace("\n", "\r\n")


def cut_token() -> bytes:
    """P4a: one finished block whose output is cut at 1 MiB inside a token: its first 10 characters are kept."""
    kept = 10
    return bash_block(
        "/home/gate", "cat big.log", as_output(filler(kept)) + TOKEN + "\r\nafter the token\r\n", 0
    ).encode("utf-8")


def cut_key() -> bytes:
    """P4b: one finished block whose output is cut at 1 MiB inside a private key's first body line."""
    key = "-----BEGIN OPENSSH PRIVATE KEY-----\r\n" + "".join(line + "\r\n" for line in KEY_BODY)
    key += "-----END OPENSSH PRIVATE KEY-----\r\nafter the key\r\n"
    # The filler leaves 64 bytes: the BEGIN line (36 with its line end) and 28 letters of the first body line.
    return bash_block("/home/gate", "cat big.log", as_output(filler(64)) + key, 0).encode("utf-8")


def build_log(size: int) -> bytes:
    """P11's output: `size` bytes of lines like a build log's (crates compiling, warnings with paths and line numbers,
    test results), varied by a fixed pseudo-random sequence, so the masker sees ordinary program output rather than
    one repeated word. One MiB of lines is made and repeated, then cut to exactly `size`."""
    state = 12345
    words = ["parser", "render", "server", "window", "masker", "buffer", "socket", "config", "layout", "history"]
    out: list[str] = []
    length = 0
    while length < 1 << 20:
        state = (state * 1103515245 + 12345) % (1 << 31)
        kind, a, b, c = state % 4, (state >> 4) % 997, (state >> 12) % 89, words[(state >> 20) % len(words)]
        if kind == 0:
            line = f"   Compiling {c}-{a} v0.{b}.{a % 10} (/build/src/{c}-{a})"
        elif kind == 1:
            line = f"warning: unused variable `{c}_{a}`\r\n  --> crates/{c}/src/{c}_{b}.rs:{a}:{b % 40 + 1}"
        elif kind == 2:
            line = f"test {c}::tests::case_{a}_{b} ... ok"
        else:
            line = f"    Finished `release` profile [optimized] target(s) in {a % 60}.{b:02d}s"
        out.append(line + "\r\n")
        length += len(out[-1])
    block = "".join(out).encode("ascii")
    return (block * (size // len(block) + 1))[:size]


# P12's busy program: repaints the whole 80 x 24 screen RATE times a second with coloured, changing text.
REDRAW = r"""
import sys, time
rate = float(sys.argv[1])
out = sys.stdout.buffer
frame = 0
start = time.monotonic()
while True:
    rows = []
    for row in range(24):
        colour = 31 + (row + frame) % 7
        rows.append(f"\x1b[{row + 1};1H\x1b[{colour}m{(f'frame {frame:08d} row {row:02d} ' * 4)[:80]}\x1b[0m")
    out.write(("\x1b[H" + "".join(rows)).encode())
    out.flush()
    frame += 1
    time.sleep(max(0.0, start + frame / rate - time.monotonic()))
"""
