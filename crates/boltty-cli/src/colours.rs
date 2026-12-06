//! `boltty-cli import-colors` and `boltty-cli terminal-colors`: another terminal's colour file as Boltty's terminal colours.

use std::path::{Path, PathBuf};

/// `boltty-cli import-colors [--config PATH] FILE`: another terminal's colour file becomes terminal_colors
/// in the config file; a running window picks it up as it does hand edits. Returns the exit status.
pub fn import_colors(args: &[String]) -> i32 {
    const USAGE: &str = "boltty-cli import-colors [--config PATH] FILE: use another terminal's colours (iTerm2, Windows Terminal, Alacritty, Kitty, Ghostty, WezTerm, Konsole, Xresources, Ptyxis)";
    let (config, file) = match args {
        [flag, path, file] if flag == "--config" => (Some(PathBuf::from(path)), file),
        [file] if !file.starts_with('-') => (None, file),
        _ => {
            eprintln!("{USAGE}");
            return 2;
        }
    };
    let Some(config) = config.or_else(crate::platform::settings_path) else {
        eprintln!("boltty-cli import-colors: no config file path (set HOME or pass --config)");
        return 1;
    };
    let source = Path::new(file);
    let result = crate::terminal_schemes::import_file(source).and_then(|colors| {
        crate::settings::Settings::open(&config)?
            .set("terminal_colors", colors.clone())
            .map(|_| colors)
    });
    match result {
        Ok(colors) => {
            // Kept next to the config file too, so Settings lists it with the built-in schemes.
            match crate::terminal_schemes::keep_imported(&config, source, &colors) {
                Ok(name) => println!(
                    "{name}: terminal colours saved in {}; Settings > Terminal lists it",
                    config.display()
                ),
                Err(error) => println!(
                    "{file}: terminal colours saved in {} (not kept in the scheme list: {error})",
                    config.display()
                ),
            }
            0
        }
        Err(error) => {
            eprintln!("boltty-cli import-colors: {error}");
            1
        }
    }
}

/// `boltty-cli terminal-colors import FILE.palette`: print a Ptyxis palette's colours as config JSON. Returns the exit
/// status.
pub fn terminal_colors(args: &[String]) -> i32 {
    match args {
        [import, path] if import == "import" => match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| crate::config::import_ptyxis_palette(&text))
        {
            Ok(colors) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&colors).unwrap_or_default()
                );
                0
            }
            Err(error) => {
                eprintln!("boltty-cli terminal-colors: {path}: {error}");
                1
            }
        },
        _ => {
            eprintln!(
                "boltty-cli terminal-colors import FILE.palette: print a Ptyxis palette's [Dark] colours as \"terminal_colors\" JSON"
            );
            2
        }
    }
}
