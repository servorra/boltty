//! What fontconfig says about the terminal's fonts: the system's monospace face for a terminal with no
//! `font_family`, and the face to draw a character the terminal font lacks (a Nerd Font icon, a symbol) with.
//!
//! The answers come from libfontconfig, which gpui's text system already links, so the same configuration every
//! other program reads (and a gate's FONTCONFIG_FILE) decides them. Each character's answer is looked up once and
//! kept. When fontconfig cannot load its configuration the window says so once on stderr and goes without it: no
//! system monospace, and only the fixed fallback faces of [`FIXED_FALLBACKS`].

use std::{
    collections::HashMap,
    ffi::{CStr, CString},
    os::raw::c_int,
    ptr,
    sync::{Mutex, OnceLock},
};

use fontconfig_sys::{
    FcCharSetAddChar, FcCharSetCreate, FcCharSetDestroy, FcCharSetHasChar, FcConfig,
    FcConfigSubstitute, FcDefaultSubstitute, FcFontMatch, FcFontSetDestroy, FcFontSort,
    FcInitLoadConfigAndFonts, FcMatchPattern, FcPattern, FcPatternAddCharSet, FcPatternAddString,
    FcPatternCreate, FcPatternDestroy, FcPatternGetCharSet, FcPatternGetInteger,
    FcPatternGetString, FcResultMatch,
    constants::{FC_CHARSET, FC_FAMILY, FC_MONO, FC_SPACING},
};

/// Nerd Fonts' symbols, bundled with the window (assets/fonts, NOTICE): always the first fallback face.
pub const BUNDLED_SYMBOLS: &str = "Symbols Nerd Font Mono";

/// Faces for symbols and icons tried after the terminal font and the bundled symbols, where they are installed.
pub const FIXED_FALLBACKS: &[&str] = &[
    "Symbols Nerd Font",
    "Noto Sans Symbols 2",
    "Noto Color Emoji",
];

/// fontconfig's configuration, loaded once; None when it could not be (said once on stderr).
struct Fontconfig(*mut FcConfig);

// The configuration is only used under `LOOKUPS`' lock, one call at a time.
unsafe impl Send for Fontconfig {}

fn config() -> &'static Mutex<Option<Fontconfig>> {
    static CONFIG: OnceLock<Mutex<Option<Fontconfig>>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        // SAFETY: loads the default configuration (FONTCONFIG_FILE when set); null on failure.
        let loaded = unsafe { FcInitLoadConfigAndFonts() };
        if loaded.is_null() {
            eprintln!(
                "boltty: fontconfig could not load its configuration, so the terminal uses its own fonts and the \
                 fixed fallback faces only"
            );
            return Mutex::new(None);
        }
        Mutex::new(Some(Fontconfig(loaded)))
    })
}

/// A pattern for `family` (or none) and `ch` (or none), substituted as fontconfig does before matching.
///
/// # Safety
/// `config` is a loaded configuration; the caller destroys the returned pattern.
unsafe fn pattern(
    config: *mut FcConfig,
    family: Option<&CStr>,
    ch: Option<char>,
) -> *mut FcPattern {
    unsafe {
        let pattern = FcPatternCreate();
        if let Some(family) = family {
            FcPatternAddString(pattern, FC_FAMILY.as_ptr(), family.as_ptr().cast());
        }
        if let Some(ch) = ch {
            let charset = FcCharSetCreate();
            FcCharSetAddChar(charset, u32::from(ch));
            FcPatternAddCharSet(pattern, FC_CHARSET.as_ptr(), charset);
            FcCharSetDestroy(charset);
        }
        FcConfigSubstitute(config, pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);
        pattern
    }
}

/// A matched pattern's first family name.
///
/// # Safety
/// `pattern` is a valid pattern.
unsafe fn family_of(pattern: *mut FcPattern) -> Option<String> {
    let mut name: *mut u8 = ptr::null_mut();
    // SAFETY: fontconfig owns the string, valid while the pattern lives; it is copied before that ends.
    unsafe {
        if FcPatternGetString(pattern, FC_FAMILY.as_ptr(), 0, &mut name) != FcResultMatch
            || name.is_null()
        {
            return None;
        }
        Some(CStr::from_ptr(name.cast()).to_string_lossy().into_owned())
    }
}

/// The face fontconfig gives for `monospace`, when it is one: a proportional face there (a misconfigured alias) is
/// not a terminal font.
pub fn system_monospace() -> Option<String> {
    let guard = config().lock().ok()?;
    let config = guard.as_ref()?.0;
    let monospace = CString::new("monospace").ok()?;
    // SAFETY: the pattern and the match are created and destroyed here, under the lock.
    unsafe {
        let wanted = pattern(config, Some(&monospace), None);
        let mut result = FcResultMatch;
        let matched = FcFontMatch(config, wanted, &mut result);
        FcPatternDestroy(wanted);
        if matched.is_null() {
            return None;
        }
        let mut spacing: c_int = -1;
        let mono = FcPatternGetInteger(matched, FC_SPACING.as_ptr(), 0, &mut spacing)
            == FcResultMatch
            && spacing >= FC_MONO;
        let family = family_of(matched);
        FcPatternDestroy(matched);
        family.filter(|_| mono)
    }
}

/// The face fontconfig would draw `ch` with: the best match whose character set holds it. None when no installed
/// face has it (the terminal then shows its box). Each character is asked once.
pub fn family_for(ch: char) -> Option<String> {
    static LOOKUPS: OnceLock<Mutex<HashMap<char, Option<String>>>> = OnceLock::new();
    let lookups = LOOKUPS.get_or_init(Mutex::default);
    if let Some(found) = lookups.lock().ok()?.get(&ch) {
        return found.clone();
    }
    let found = lookup(ch);
    if let Ok(mut lookups) = lookups.lock() {
        lookups.insert(ch, found.clone());
    }
    found
}

fn lookup(ch: char) -> Option<String> {
    let guard = config().lock().ok()?;
    let config = guard.as_ref()?.0;
    // SAFETY: the pattern and the sorted set are created and destroyed here, under the lock; the set's patterns
    // are only read while it lives.
    unsafe {
        let wanted = pattern(config, None, Some(ch));
        let mut result = FcResultMatch;
        let sorted = FcFontSort(config, wanted, 1, ptr::null_mut(), &mut result);
        FcPatternDestroy(wanted);
        if sorted.is_null() {
            return None;
        }
        let set = &*sorted;
        let fonts = if set.fonts.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(set.fonts, set.nfont.max(0) as usize)
        };
        let found = fonts.iter().find_map(|&font| {
            let mut charset = ptr::null_mut();
            let holds = FcPatternGetCharSet(font, FC_CHARSET.as_ptr(), 0, &mut charset)
                == FcResultMatch
                && !charset.is_null()
                && FcCharSetHasChar(charset, u32::from(ch)) != 0;
            if holds { family_of(font) } else { None }
        });
        FcFontSetDestroy(sorted);
        found
    }
}
