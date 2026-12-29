//! Best-effort local history. No project operation depends on reading an event.
use crate::json::digest;
use serde_json::Value;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use time::OffsetDateTime;

const MAX_BYTES: u64 = 96 * 1024;
const MAX_PER_GROUP: usize = 256;
const KEEP_SECONDS: u64 = 30 * 24 * 3600;

pub(super) fn project_key(root: &Path) -> String {
    digest(root.as_os_str().as_encoded_bytes())
}

fn directory(root: &Path) -> Option<PathBuf> {
    let base = env::var_os("ENGTRACE_LOG_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("XDG_STATE_HOME").map(PathBuf::from))
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))?;
    if !base.is_absolute() || base.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let path = base.join("engtrace/activity-v1").join(project_key(root));
    // Resolve existing ancestors before creating anything. An override may be a symlink.
    let parent = path.ancestors().find(|p| p.exists() || p.is_symlink())?;
    let real = parent
        .canonicalize()
        .ok()?
        .join(path.strip_prefix(parent).ok()?);
    if real.starts_with(root)
        || real
            .ancestors()
            .any(|p| p.join(".git").exists() || p.join(".engtrace/project.json").is_file())
    {
        return None;
    }
    Some(real)
}

pub(super) enum Location {
    Off,
    Unavailable,
    Local(PathBuf),
}

impl Location {
    pub fn at(root: &Path) -> Self {
        if env::var("ENGTRACE_LOG").as_deref() == Ok("off") {
            return Self::Off;
        }
        match directory(root) {
            Some(dir) => Self::Local(dir),
            None => Self::Unavailable,
        }
    }

    pub fn write(&self, data: &mut Value, group: &str, started: OffsetDateTime) -> io::Result<()> {
        let Self::Local(dir) = self else {
            return Ok(());
        };
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(dir)?;
        if dir.canonicalize()? != *dir {
            return Err(io::Error::other("Activity directory moved"));
        }
        let mut tmp = tempfile::Builder::new()
            .prefix(".pending-")
            .rand_bytes(12)
            .tempfile_in(dir)?;
        if data.get("id").is_none() {
            let suffix = tmp.path().file_name().unwrap().to_string_lossy();
            data["id"] = Value::String(format!(
                "{:020}-{}-{group}",
                started.unix_timestamp_nanos(),
                &suffix[9..]
            ));
        }
        let bytes = serde_json::to_vec(&data)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("Event exceeds the limit"));
        }
        tmp.write_all(&bytes)?;
        let name = format!("{}.json", data["id"].as_str().unwrap());
        tmp.persist(dir.join(name)).map_err(|e| e.error)?;
        // A busy check loop must not displace a failed run or a design change.
        prune(dir, OffsetDateTime::now_utc())?;
        Ok(())
    }

    pub fn read(&self) -> (&'static str, Vec<Value>, usize) {
        let Self::Local(dir) = self else {
            return (
                if matches!(self, Self::Off) {
                    "disabled"
                } else {
                    "unavailable"
                },
                vec![],
                0,
            );
        };
        let Ok(paths) = prune(dir, OffsetDateTime::now_utc()) else {
            return ("unavailable", vec![], 0);
        };
        let mut rows = Vec::new();
        let mut invalid = 0;
        for path in paths {
            if let Some(data) = read_event(&path) {
                rows.push(data);
            } else if path.exists() {
                invalid += 1;
            }
        }
        let status = if dir.metadata().is_ok_and(|m| m.permissions().readonly()) {
            "unavailable"
        } else {
            "enabled"
        };
        (status, rows, invalid)
    }
}

fn read_event(path: &Path) -> Option<Value> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let data: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (data["format"] == 1
        && data["id"].as_str() == path.file_stem()?.to_str()
        && data["operation"].is_string()
        && data["outcome"].is_string()
        && data["diagnostics"].is_array())
    .then_some(data)
}

fn prune(dir: &Path, now: OffsetDateTime) -> io::Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    let mut counts = [0usize; 3];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with(".pending-") {
            if entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 3600))
            {
                let _ = fs::remove_file(entry.path());
            }
            continue;
        }
        let Some((id, suffix)) = name.rsplit_once('-') else {
            continue;
        };
        let group = match suffix {
            "run.json" => 0,
            "check.json" => 1,
            "change.json" => 2,
            _ => continue,
        };
        let Some((stamp, random)) = id.split_once('-') else {
            continue;
        };
        if stamp.len() != 20
            || random.len() != 12
            || !random.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            continue;
        }
        let Ok(stamp) = stamp.parse::<i128>() else {
            continue;
        };
        if now.unix_timestamp_nanos() - stamp > i128::from(KEEP_SECONDS) * 1_000_000_000 {
            let _ = fs::remove_file(entry.path());
        } else {
            entries.push((entry.path(), group));
        }
    }
    entries.sort_unstable();
    let mut paths = Vec::new();
    for (path, group) in entries.into_iter().rev() {
        counts[group] += 1;
        if counts[group] > MAX_PER_GROUP {
            let _ = fs::remove_file(path);
        } else {
            paths.push(path);
        }
    }
    paths.reverse();
    Ok(paths)
}
