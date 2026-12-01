use std::fs;
use std::path::Path;

/// Read by credentials.rs through `option_env!`. The environment wins, so CI
/// passes them as secrets and a local checkout keeps them in a gitignored file
/// instead of exporting them by hand before every run.
const KEYS: [&str; 2] = ["KITE_API_ID", "KITE_API_HASH"];

fn main() {
    let env_file = Path::new("../.env");
    println!("cargo:rerun-if-changed={}", env_file.display());

    let local = fs::read_to_string(env_file).unwrap_or_default();

    for key in KEYS {
        println!("cargo:rerun-if-env-changed={key}");
        if std::env::var_os(key).is_some() {
            continue;
        }
        if let Some(value) = find(&local, key) {
            println!("cargo:rustc-env={key}={value}");
        }
    }

    tauri_build::build()
}

/// Enough of the dotenv format to cover what people actually write: an
/// optional `export`, optional quotes, comments and blank lines.
fn find<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let line = line.trim().strip_prefix("export ").unwrap_or(line.trim());
        let (name, value) = line.split_once('=')?;
        if name.trim() != key {
            return None;
        }
        let value = value.trim();
        Some(
            value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value),
        )
    })
}
