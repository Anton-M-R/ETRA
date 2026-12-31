use crate::{OBJECTS, Project, STAGING, paths};
use anyhow::{Context, Result, ensure};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, mkdirat, openat, statat};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const READ: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOFOLLOW);

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Entry {
    path: String,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Kind {
    Directory,
    File {
        sha256: String,
        size: u64,
        execute: u32,
    },
}

fn copy_hashed(mut input: &File, mut output: impl Write) -> Result<(String, u64)> {
    let mut sha = Sha256::new();
    let mut size = 0;
    let mut buffer = [0; 65536];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
        size += n as u64;
    }
    Ok((format!("{:x}", sha.finalize()), size))
}

fn check_file(file: &File) -> Result<fs::Metadata> {
    let meta = file.metadata()?;
    ensure!(meta.nlink() != 0, "file removed while open");
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "unsafe file type or hard link"
    );
    Ok(meta)
}

fn verify(input: &File, sha256: &str, size: u64, output: impl Write) -> Result<()> {
    ensure!(check_file(input)?.len() == size, "wrong object size");
    let (digest, n) = copy_hashed(input, output)?;
    ensure!(
        digest == sha256 && n == size,
        "object digest or size mismatch"
    );
    Ok(())
}

fn open_object(path: &Path) -> rustix::io::Result<File> {
    openat(CWD, path, READ, Mode::empty()).map(File::from)
}

fn object_path(root: &Path, sha256: &str) -> Result<PathBuf> {
    ensure!(
        sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid object address"
    );
    Ok(root.join(OBJECTS).join(sha256))
}

pub(crate) fn read_object(root: &Path, sha256: &str, size: u64, output: impl Write) -> Result<()> {
    let object = open_object(&object_path(root, sha256)?)?;
    verify(&object, sha256, size, output)
}

fn stage(
    project: &Project,
    sha256: &str,
    size: u64,
    open_input: impl FnOnce() -> Result<File>,
) -> Result<()> {
    let root = &project.root;
    let destination = object_path(root, sha256)?;
    match open_object(&destination) {
        Ok(object) => {
            return verify(&object, sha256, size, io::sink()).context("object integrity failure");
        }
        Err(rustix::io::Errno::NOENT) => (),
        Err(e) => return Err(e).context("object integrity failure"),
    }

    let mut input = open_input()?;
    let mut tmp = tempfile::Builder::new()
        .prefix(&project.staging_name())
        .rand_bytes(0)
        .tempfile_in(root.join(STAGING))?;
    // Verify the staged copy against the first read, even if the source changed.
    io::copy(&mut input, &mut tmp)?;
    tmp.as_file()
        .set_permissions(Permissions::from_mode(0o400))?;
    tmp.as_file().sync_all()?;
    tmp.rewind()?;
    verify(tmp.as_file(), sha256, size, io::sink()).context("staging integrity failure")?;
    match paths::install(tmp.path(), &destination) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            read_object(root, sha256, size, io::sink()).context("object integrity failure")?;
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn valid_path(path: &str) -> bool {
    !path.contains(['\\', '\0']) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

fn child_directory(parent: &File, name: &str) -> Result<File> {
    Ok(File::from(openat(
        parent,
        name,
        READ | OFlags::DIRECTORY,
        Mode::empty(),
    )?))
}

fn walk(
    directory: &File,
    prefix: &str,
    store: Option<&Project>,
    entries: &mut Vec<Entry>,
) -> Result<()> {
    let path = prefix.strip_suffix('/').unwrap_or(".");
    let read_error = || format!("cannot read directory {path:?}");
    for entry in Dir::read_from(directory).with_context(read_error)? {
        let entry = entry.with_context(read_error)?;
        let name = entry
            .file_name()
            .to_str()
            .context("unsafe non-UTF-8 name")?;
        if matches!(name, "." | "..") {
            continue;
        }
        let path = format!("{prefix}{name}");
        ensure!(valid_path(name), "unsafe name: {path:?}");
        let context = || format!("cannot capture {path:?}");
        let stat = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW).with_context(context)?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => {
                let child = child_directory(directory, name).with_context(context)?;
                walk(&child, &format!("{path}/"), store, entries)?;
                Kind::Directory
            }
            FileType::RegularFile => {
                let mut input =
                    File::from(openat(directory, name, READ, Mode::empty()).with_context(context)?);
                let meta = check_file(&input).with_context(context)?;
                let (sha256, size) = copy_hashed(&input, io::sink()).with_context(context)?;
                ensure!(size == meta.len(), "file changed during capture: {path}");
                if let Some(project) = store {
                    stage(project, &sha256, size, || {
                        input.rewind()?;
                        Ok(input)
                    })
                    .with_context(context)?;
                }
                Kind::File {
                    sha256,
                    size,
                    execute: meta.mode() & 0o111,
                }
            }
            _ => anyhow::bail!("unsafe link or special file: {path}"),
        };
        entries.push(Entry { path, kind });
    }
    Ok(())
}

fn scan(tree: &Path, store: Option<&Project>) -> Result<Vec<Entry>> {
    let dir = File::from(openat(CWD, tree, READ | OFlags::DIRECTORY, Mode::empty())?);
    let mut entries = Vec::new();
    walk(&dir, "", store, &mut entries)?;
    entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

pub fn capture(project: &Project, tree: &Path) -> Result<Vec<Entry>> {
    let entries = scan(tree, Some(project))?;
    ensure!(entries == scan(tree, None)?, "tree changed during capture");
    sync_objects(project)?;
    Ok(entries)
}

/// Use the native scan as the first read. The caller must scan the writer again before commit.
pub fn stage_selection(
    project: &Project,
    entries: &[Entry],
    open_input: impl Fn(&str) -> Result<File>,
) -> Result<()> {
    for Entry { path, kind } in entries {
        if let Kind::File { sha256, size, .. } = kind {
            stage(project, sha256, *size, || open_input(path))
                .with_context(|| format!("cannot capture {path:?}"))?;
        }
    }
    sync_objects(project)
}

fn sync_objects(project: &Project) -> Result<()> {
    File::open(project.root.join(OBJECTS))?.sync_all()?;
    File::open(project.root.join(STAGING))?.sync_all()?;
    Ok(())
}

// Walk each validated component just as capture does. The full path may exceed PATH_MAX.
fn descend(root: &File, path: &str) -> Result<File> {
    let mut dir = root.try_clone()?;
    for name in path.split_terminator('/') {
        dir = child_directory(&dir, name)?;
    }
    Ok(dir)
}

/// A branch verifies the same objects as a restore, without writing a working copy.
pub fn materialize(root: &Path, entries: &[Entry], stage: Option<&Path>) -> Result<()> {
    let stage = stage.map(File::open).transpose()?;
    for Entry { path, kind } in entries {
        ensure!(valid_path(path), "unsafe manifest path");
        let (prefix, name) = path.rsplit_once('/').unwrap_or(("", path));
        let parent = stage.as_ref().map(|dir| descend(dir, prefix)).transpose()?;
        match kind {
            Kind::Directory => {
                if let Some(parent) = parent {
                    mkdirat(&parent, name, Mode::RWXU)?;
                }
            }
            Kind::File {
                sha256,
                size,
                execute,
            } => {
                ensure!(execute & !0o111 == 0, "unsafe execute bits");
                if let Some(parent) = parent {
                    let flags = OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::CLOEXEC
                        | OFlags::NOFOLLOW;
                    let file = File::from(openat(&parent, name, flags, Mode::RUSR | Mode::WUSR)?);
                    read_object(root, sha256, *size, &file).context("object integrity failure")?;
                    file.set_permissions(Permissions::from_mode(0o600 | execute))?;
                    file.sync_all()?;
                } else {
                    read_object(root, sha256, *size, io::sink())
                        .context("object integrity failure")?;
                }
            }
        }
    }
    if let Some(stage) = stage {
        for entry in entries.iter().rev() {
            if matches!(entry.kind, Kind::Directory) {
                descend(&stage, &entry.path)?.sync_all()?;
            }
        }
    }
    Ok(())
}
