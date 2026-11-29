//! Gate D6 for the Document on ropey (the editor plan, sections 3 and 12): binary files and text that is not UTF-8.
//!
//! `Document::open` stays strict; `Document::open_with(path, Open { non_utf8 })` carries the editor's setting (Y78 A),
//! `NonUtf8::ReadOnly` or `NonUtf8::Refuse`. Expected values, fixed before the run:
//!
//! - `binary.bin` (an ELF header, then NULs): `Error::Binary` from `open` and from `open_with` under both settings.
//! - A NUL is binary only within the first 8,000 bytes: 7,999 bytes of `a` then a NUL is `Error::Binary`; 8,000 bytes
//!   of `a` then a NUL opens.
//! - `latin1.txt` (`caf\xe9\n`): `open` gives `Error::InvalidUtf8`; `open_with` under `Refuse` gives the same;
//!   under `ReadOnly` it opens with the text `caf\u{fffd}\n`, `save` gives `Error::ReadOnly`, and the file's bytes
//!   stay `caf\xe9\n`.

use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use boltty_edit::{Document, Error, NonUtf8, Open};

fn corpora() -> PathBuf {
    PathBuf::from(
        env::var_os("BOLTTY_EDITOR_CORPORA")
            .expect("BOLTTY_EDITOR_CORPORA is not set: run scripts/editor/gate_document.py"),
    )
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            env::temp_dir().join(format!("boltty-doc-gate-d6-{}-{stamp}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_only() -> Open {
    Open {
        non_utf8: NonUtf8::ReadOnly,
    }
}

fn refuse() -> Open {
    Open {
        non_utf8: NonUtf8::Refuse,
    }
}

#[test]
fn d6_binary_and_utf8() {
    let scratch = Scratch::new();
    let binary = scratch.file(
        "binary.bin",
        &fs::read(corpora().join("binary.bin")).unwrap(),
    );
    assert!(
        matches!(Document::open(&binary), Err(Error::Binary)),
        "D6: open(binary.bin)"
    );
    assert!(
        matches!(
            Document::open_with(&binary, read_only()),
            Err(Error::Binary)
        ),
        "D6: open_with(binary.bin, ReadOnly)"
    );
    assert!(
        matches!(Document::open_with(&binary, refuse()), Err(Error::Binary)),
        "D6: open_with(binary.bin, Refuse)"
    );

    let mut early = vec![b'a'; 7_999];
    early.push(0);
    let early = scratch.file("nul-at-7999", &early);
    assert!(
        matches!(Document::open(&early), Err(Error::Binary)),
        "D6: a NUL at byte 7,999 is binary"
    );
    let mut late = vec![b'a'; 8_000];
    late.push(0);
    let late = scratch.file("nul-at-8000", &late);
    assert!(
        Document::open(&late).is_ok(),
        "D6: a NUL at byte 8,000 is not looked for"
    );

    let latin1 = scratch.file(
        "latin1.txt",
        &fs::read(corpora().join("latin1.txt")).unwrap(),
    );
    assert!(
        matches!(Document::open(&latin1), Err(Error::InvalidUtf8)),
        "D6: open stays strict"
    );
    assert!(
        matches!(
            Document::open_with(&latin1, refuse()),
            Err(Error::InvalidUtf8)
        ),
        "D6: Refuse behaves as open"
    );
    let mut doc = Document::open_with(&latin1, read_only()).unwrap();
    assert_eq!(
        doc.text(),
        "caf\u{fffd}\n",
        "D6: the text, with U+FFFD for the byte that is not UTF-8"
    );
    let saved = doc.save();
    assert!(
        matches!(saved, Err(Error::ReadOnly)),
        "D6: expected Err(ReadOnly) from save, observed {saved:?}"
    );
    assert_eq!(
        fs::read(&latin1).unwrap(),
        b"caf\xe9\n",
        "D6: the file's bytes are unchanged"
    );
}
