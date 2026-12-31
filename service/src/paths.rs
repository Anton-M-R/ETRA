use anyhow::{Context, Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

pub fn absolute(path: &Path) -> Result<PathBuf> {
    ensure!(
        !path.components().any(|c| c == Component::ParentDir),
        "unsafe path containing '..'"
    );
    Ok(std::path::absolute(path)?.components().collect())
}

// The owner controls the parent directories. Reject aliases before canonicalizing.
pub fn directory(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component);
        let meta = fs::symlink_metadata(&prefix)
            .with_context(|| format!("cannot inspect {}", prefix.display()))?;
        ensure!(!meta.is_symlink(), "unsafe symlink: {}", prefix.display());
        ensure!(meta.is_dir(), "expected directory: {}", prefix.display());
    }
    Ok(path.canonicalize()?)
}

pub fn ensure_outside(path: &Path, other: &Path) -> Result<()> {
    // Two canonical paths can refer to the same directory through different mounts.
    let other = fs::metadata(other)?;
    for ancestor in path.ancestors() {
        let meta = fs::metadata(ancestor)?;
        ensure!(
            (meta.dev(), meta.ino()) != (other.dev(), other.ino()),
            "unsafe overlap with project store"
        );
    }
    Ok(())
}

pub fn install(from: &Path, to: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

/// Build privately on the destination volume. A failed build never exposes a partial tree.
pub fn publish_directory<T>(
    destination: &Path,
    store: Option<&Path>,
    build: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let dest = absolute(destination)?;
    let parent = directory(dest.parent().context("missing parent")?)?;
    let dest = parent.join(dest.file_name().context("missing directory name")?);
    if let Some(store) = store {
        ensure_outside(&parent, store)?;
    }
    ensure!(
        fs::symlink_metadata(&dest).is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
        "destination exists or is inaccessible: {}",
        dest.display()
    );
    let stage = tempfile::Builder::new()
        .prefix(".etrad-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(&parent)?;
    let result = build(stage.path())?;
    File::open(stage.path())?.sync_all()?;
    install(stage.path(), &dest)?;
    let _ = stage.keep();
    File::open(parent)?
        .sync_all()
        .context("directory published, parent sync failed")?;
    Ok(result)
}
