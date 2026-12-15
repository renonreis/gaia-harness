//! Puts the workflow skills inside the binary. A repository Gaia works on
//! does not have them, and copying them there would be part of the change.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// Folders to embed, and what each is called in the plugin.
const FOLDERS: [(&str, &str); 2] = [(".claude/skills", "skills"), (".claude/agents", "agents")];

fn main() -> io::Result<()> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let mut files = Vec::new();
    for (folder, name) in FOLDERS {
        println!("cargo::rerun-if-changed={folder}");
        collect(&root.join(folder), name, &mut files)?;
    }
    files.sort();
    let entries: String = files
        .iter()
        .map(|(name, path)| format!("    ({name:?}, include_str!({path:?})),\n"))
        .collect();
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    fs::write(out.join("skills.rs"), format!("[\n{entries}]"))
}

/// The Markdown files under `dir`. The others describe the skills to tools
/// Gaia does not run.
fn collect(dir: &Path, name: &str, files: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(file) = path.file_name().and_then(|file| file.to_str()) else {
            continue;
        };
        let name = format!("{name}/{file}");
        if path.is_dir() {
            collect(&path, &name, files)?;
        } else if file.ends_with(".md") {
            files.push((name, path));
        }
    }
    Ok(())
}
