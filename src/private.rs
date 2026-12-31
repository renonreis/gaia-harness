//! The state folder is only for its owner: what `gaia` creates there, and what was already there.
use crate::{Result, cmd};
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// For every command, before it opens the record: SQLite loses its locks when its own process closes the same file.
pub fn state(path: &Path) {
    // What is above it is not of `gaia`, so it is created as any other folder. An error comes back when it is used.
    if path.parent().is_none_or(|above| fs::create_dir_all(above).is_ok()) {
        let _ = folder(path);
    }
    // The person may have put a link in its place, to another disk. The links inside it are not followed.
    if let Ok(path) = path.canonicalize() {
        fix(&path);
    }
}

pub fn folder(path: &Path) -> Result<()> {
    Ok(DirBuilder::new().recursive(true).mode(0o700).create(path)?)
}

/// Options that create a file only for the owner. One that exists keeps its permissions.
pub fn options() -> OpenOptions {
    let mut options = File::options();
    options.create(true).mode(0o600);
    options
}

/// Like `fs::write`.
pub fn write(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    Ok(options().write(true).truncate(true).open(path)?.write_all(content.as_ref())?)
}

/// Takes the permissions of everyone else from this and from all that is inside. The owner keeps the ones they had. What
/// cannot be changed is said, and does not stop the rest. Never for a file that this process has open in SQLite.
pub fn fix(path: &Path) {
    let Ok(found) = path.symlink_metadata() else { return };
    // The target of a link may be outside.
    if !found.is_dir() && !found.is_file() {
        return;
    }
    if found.mode() & 0o077 != 0 {
        said(path, close(path, &found));
    }
    if found.is_dir() {
        match fs::read_dir(path) {
            Ok(inside) => inside.flatten().for_each(|one| fix(&one.path())),
            Err(why) => said(path, Err(why)),
        }
    }
}

/// Through the open file, because another `gaia` may put a link in its place in the meantime.
fn close(path: &Path, found: &fs::Metadata) -> io::Result<()> {
    let file = File::open(path)?;
    let now = file.metadata()?;
    if (now.dev(), now.ino()) != (found.dev(), found.ino()) {
        return Ok(());
    }
    file.set_permissions(Permissions::from_mode(now.mode() & 0o7700))
}

/// Another `gaia` at work may have just removed it, and that is not an error.
fn said(path: &Path, result: io::Result<()>) {
    if let Err(why) = result
        && why.kind() != ErrorKind::NotFound
    {
        let name = cmd::name(&path.to_string_lossy());
        eprintln!("gaia: other users of this computer may still have access to {name}: {why}");
    }
}
