//! Gate for the masker's speed on long unbroken words, and for its results staying exactly as they were.
//!
//! ```text
//!   masker-speed-gate --record FILE        writes the results of today's masker (M2's golden file)
//!   masker-speed-gate --check FILE         runs M2 against FILE and M3; prints PASS or FAIL per check
//! ```
//!
//! M2 same-results: every corpus below, through `Masker::new` and `Masker::new_fixed_width` (pushed whole and in
//! pieces of 1, 7, 4,096 and 16,384 bytes, then finished) and through `Masker::mask_display`, gives exactly the bytes
//! today's masker gave: each output's length and FNV-1a hash equal the golden file's line for that case.
//! M3 per-MiB: the masker's CPU time (this thread's own clock, /proc/thread-self/schedstat) for 64 MiB pushed in
//! 16,384-byte pieces through `new_fixed_width`, as the session server pushes a pane's output, median of 5, at most
//! 20 ms per MiB for each of: lines of 79 x's (a flood; 157.5 ms per MiB before), one unbroken word of x's, and one
//! unbroken word of base64 letters.
//! The masking gate (`masking-gate`) keeps passing beside this one; it holds the masker's fixed expectations.
//!
//! Every corpus is made here from fixed patterns; the token-like strings are made-up, never credentials. Nothing of
//! a corpus or an output is printed: only names, lengths, hashes and times.

use boltty_mask::Masker;
use std::{fmt::Write as _, time::Instant};

const MIB: usize = 1 << 20;
const PIECES: [usize; 4] = [1, 7, 4096, 16384];
const SPEED_MIB: usize = 64;
const LIMIT_MS_PER_MIB: f64 = 20.0;

/// The made-up literal the masker is given as a configured secret (as an environment value would be).
const LITERAL: &str = "gate-literal-value-0123456789abcdef";

fn fnv(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A repeating pattern of `alphabet`, `n` bytes long.
fn pattern(alphabet: &[u8], n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| alphabet[(i * 7 + i / 3) % alphabet.len()])
        .collect()
}

/// Lines of 79 x's, `n` bytes long: a program printing without pause.
fn flood(n: usize) -> Vec<u8> {
    let mut line = vec![b'x'; 79];
    line.push(b'\n');
    line.iter().copied().cycle().take(n).collect()
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const HEX: &[u8] = b"0123456789abcdef";

/// The corpora of M2: long words and long tokens, around and inside each other.
fn corpora() -> Vec<(&'static str, Vec<u8>)> {
    let token = |prefix: &str, n: usize| -> Vec<u8> {
        let mut t = prefix.as_bytes().to_vec();
        t.extend(pattern(b"QWERTYUIOPasdfghjkl0123456789", n));
        t
    };
    let mut c: Vec<(&'static str, Vec<u8>)> = vec![
        ("word-x-1mib", vec![b'x'; MIB]),
        ("lines-x79", flood(MIB)),
        ("word-base64-256k", pattern(B64, 256 * 1024)),
        ("word-hex-256k", pattern(HEX, 256 * 1024)),
    ];
    for (name, prefix, n) in [
        ("ghp", "ghp_", 36),
        ("ghp-short", "ghp_", 35),
        ("ghp-long", "ghp_", 80),
        ("openai", "sk-proj-", 48),
        ("aws", "AKIA", 16),
        ("hf", "hf_", 34),
        ("slack", "xoxb-", 40),
    ] {
        let t = token(prefix, n);
        // The token alone, after a long word with a space, glued to the end of a long word, glued in front of one,
        // between two long words, and repeated without spaces.
        c.push((leak(format!("{name}-alone")), t.clone()));
        c.push((
            leak(format!("{name}-after-word")),
            [vec![b'x'; 100_000], b" ".to_vec(), t.clone()].concat(),
        ));
        c.push((
            leak(format!("{name}-glued-end")),
            [vec![b'x'; 100_000], t.clone()].concat(),
        ));
        c.push((
            leak(format!("{name}-glued-start")),
            [t.clone(), vec![b'x'; 100_000]].concat(),
        ));
        c.push((
            leak(format!("{name}-between")),
            [pattern(B64, 50_000), t.clone(), pattern(B64, 50_000)].concat(),
        ));
        c.push((leak(format!("{name}-repeated")), t.repeat(2000)));
    }
    c.push((
        "literal-in-word",
        [
            vec![b'y'; 70_000],
            LITERAL.as_bytes().to_vec(),
            vec![b'y'; 70_000],
        ]
        .concat(),
    ));
    c.push((
        "literal-lines",
        format!("{LITERAL}\n").repeat(3000).into_bytes(),
    ));
    let key = |body: usize| -> Vec<u8> {
        let mut k = b"-----BEGIN OPENSSH PRIVATE KEY-----\n".to_vec();
        for _ in 0..body {
            k.extend(pattern(B64, 64));
            k.push(b'\n');
        }
        k.extend(b"-----END OPENSSH PRIVATE KEY-----\n");
        k
    };
    c.push(("key-small", key(6)));
    c.push((
        "key-after-word",
        [vec![b'x'; 200_000], b"\n".to_vec(), key(40)].concat(),
    ));
    c.push((
        "key-no-end",
        [
            b"-----BEGIN RSA PRIVATE KEY-----\n".to_vec(),
            pattern(B64, 300_000),
        ]
        .concat(),
    ));
    c.push(("utf8-word", "雪🙂é".repeat(40_000).into_bytes()));
    c
}

/// A name made once for the run: corpora live until the process ends.
fn leak(name: String) -> &'static str {
    Box::leak(name.into_boxed_str())
}

fn env() -> Vec<(&'static str, &'static str)> {
    vec![("GATE_SERVICE_TOKEN", LITERAL)]
}

/// One output: (length, hash), or the error's text.
fn run(fixed: bool, input: &[u8], piece: usize) -> String {
    let env = env();
    let made = if fixed {
        Masker::new_fixed_width(&env, &[])
    } else {
        Masker::new(&env, &[])
    };
    let mut masker = match made {
        Ok(m) => m,
        Err(_) => return "error new".into(),
    };
    let mut out = Vec::new();
    for part in input.chunks(piece.max(1)) {
        match masker.push(part) {
            Ok(bytes) => out.extend(bytes),
            Err(_) => return "error push".into(),
        }
    }
    match masker.finish() {
        Ok(bytes) => out.extend(bytes),
        Err(_) => return "error finish".into(),
    }
    format!("{} {:016x}", out.len(), fnv(&out))
}

/// Every line of M2's results: "<corpus> <mode> <pieces> <length> <hash>".
fn results() -> Vec<String> {
    let mut lines = Vec::new();
    for (name, input) in corpora() {
        for (mode, fixed) in [("stream", false), ("fixed", true)] {
            lines.push(format!(
                "{name} {mode} whole {}",
                run(fixed, &input, input.len())
            ));
            for piece in PIECES {
                lines.push(format!(
                    "{name} {mode} {piece} {}",
                    run(fixed, &input, piece)
                ));
            }
        }
        let display = match Masker::mask_display(&env(), &[], &input) {
            Ok(out) => format!("{} {:016x}", out.len(), fnv(&out)),
            Err(_) => "error display".into(),
        };
        lines.push(format!("{name} display whole {display}"));
    }
    lines
}

/// This thread's CPU time so far, in nanoseconds.
fn thread_cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|text| text.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

/// M3: ms of CPU per MiB for `input` (SPEED_MIB MiB), median of 5.
fn per_mib(input: &[u8]) -> f64 {
    let mut runs = Vec::new();
    for _ in 0..5 {
        let env = env();
        let mut masker = Masker::new_fixed_width(&env, &[]).expect("a masker");
        let start = thread_cpu_ns();
        let wall = Instant::now();
        for part in input.chunks(16384) {
            std::hint::black_box(masker.push(part).expect("push"));
        }
        std::hint::black_box(masker.finish().expect("finish"));
        let used = thread_cpu_ns().saturating_sub(start);
        let used = if used == 0 {
            wall.elapsed().as_nanos() as u64
        } else {
            used
        };
        runs.push(used as f64 / 1e6 / SPEED_MIB as f64);
    }
    runs.sort_by(f64::total_cmp);
    runs[2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (mode, file) = match (args.get(1).map(String::as_str), args.get(2)) {
        (Some(mode @ ("--record" | "--check")), Some(file)) => (mode, file.clone()),
        _ => {
            eprintln!("usage: masker-speed-gate --record FILE | --check FILE");
            std::process::exit(2);
        }
    };
    let lines = results();
    if mode == "--record" {
        let mut text = String::new();
        for line in &lines {
            let _ = writeln!(text, "{line}");
        }
        std::fs::write(&file, text).expect("write the golden file");
        println!("recorded {} results in {file}", lines.len());
        return;
    }
    let mut ok = true;
    let golden = std::fs::read_to_string(&file).unwrap_or_default();
    let want: Vec<&str> = golden.lines().collect();
    let differ: Vec<String> = lines
        .iter()
        .zip(want.iter().copied().chain(std::iter::repeat("")))
        .filter(|(got, want)| got.as_str() != *want)
        .map(|(got, want)| format!("{got} (want {want:?})"))
        .collect();
    if differ.is_empty() && want.len() == lines.len() {
        println!("PASS M2 same-results ({} results)", lines.len());
    } else {
        ok = false;
        println!(
            "FAIL M2 same-results: {} of {} differ; first: {}",
            differ.len(),
            lines.len(),
            differ
                .first()
                .map_or("the golden file has another count", String::as_str)
        );
    }
    let size = SPEED_MIB * MIB;
    let speed: [(&str, Vec<u8>); 3] = [
        ("lines-x79", flood(size)),
        ("word-x", vec![b'x'; size]),
        ("word-base64", pattern(B64, size)),
    ];
    let mut slow = Vec::new();
    for (name, input) in &speed {
        let ms = per_mib(input);
        println!("measured M3 {name}: {ms:.1} ms per MiB");
        if ms > LIMIT_MS_PER_MIB {
            slow.push(format!("{name} {ms:.1}"));
        }
    }
    if slow.is_empty() {
        println!("PASS M3 per-MiB");
    } else {
        ok = false;
        println!(
            "FAIL M3 per-MiB: {} ms per MiB, want at most {LIMIT_MS_PER_MIB}",
            slow.join(", ")
        );
    }
    println!("{}", if ok { "PASS" } else { "FAIL" });
    std::process::exit(i32::from(!ok));
}
