//! Best-effort local history. No project operation depends on reading an event.
use crate::json::digest;
use serde_json::Value;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use time::OffsetDateTime;

const MAX_BYTES: u64 = 96 * 1024;
pub(super) const MAX_PER_GROUP: usize = 256;
const KEEP_SECONDS: u64 = 30 * 24 * 3600;

pub(super) fn project_key(root: &Path) -> String {
    digest(root.as_os_str().as_encoded_bytes())
}

fn directory(root: &Path) -> Result<PathBuf, &'static str> {
    let base = env::var_os("ETRA_LOG_DIR")
        .or_else(|| env::var_os("ENGTRACE_LOG_DIR"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("XDG_STATE_HOME").map(PathBuf::from))
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))
        .ok_or("missing-location")?;
    if !base.is_absolute() || base.components().any(|c| c == Component::ParentDir) {
        return Err("invalid-path");
    }
    // The chosen base can be an alias. Do not follow links within private state.
    let parent = base
        .ancestors()
        .find(|p| p.exists() || p.is_symlink())
        .ok_or("invalid-path")?;
    if !parent.is_dir() {
        return Err("not-directory");
    }
    let mut real = parent
        .canonicalize()
        .map_err(|_| "invalid-path")?
        .join(base.strip_prefix(parent).unwrap());
    // Keep existing activity histories at their original path.
    for part in ["engtrace", "activity-v1", &project_key(root)] {
        real.push(part);
        if real.is_symlink() {
            return Err("unsafe-link");
        }
    }
    if real.starts_with(root)
        || real
            .ancestors()
            .any(|p| p.join(".git").exists() || p.join(".engtrace/project.json").is_file())
    {
        return Err("inside-project");
    }
    Ok(real)
}

pub(super) enum Location {
    Off,
    Unavailable(&'static str),
    Local(PathBuf),
}

#[derive(Default)]
pub(super) struct History {
    pub status: &'static str,
    pub issue: Option<&'static str>,
    pub events: Vec<Value>,
    pub invalid: usize,
}

impl Location {
    pub fn at(root: &Path) -> Self {
        if env::var_os("ETRA_LOG")
            .or_else(|| env::var_os("ENGTRACE_LOG"))
            .is_some_and(|value| value == "off")
        {
            return Self::Off;
        }
        match directory(root) {
            Ok(dir) => Self::Local(dir),
            Err(reason) => Self::Unavailable(reason),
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

    pub fn read(&self) -> History {
        let empty = |status, issue| History {
            status,
            issue,
            ..History::default()
        };
        let dir = match self {
            Self::Off => return empty("disabled", None),
            Self::Unavailable(issue) => return empty("unavailable", Some(*issue)),
            Self::Local(dir) => dir,
        };
        let now = OffsetDateTime::now_utc();
        expire_inactive(dir, now);
        let paths = match prune(dir, now) {
            Ok(paths) => paths,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return empty("not-started", None),
            Err(_) => return empty("unavailable", Some("unreadable")),
        };
        let mut history = if dir.metadata().is_ok_and(|m| m.permissions().readonly()) {
            empty("unavailable", Some("read-only"))
        } else {
            empty("enabled", None)
        };
        for path in paths {
            if let Some(data) = read_event(&path) {
                history.events.push(data);
            } else if path.exists() {
                history.invalid += 1;
            }
        }
        history
    }
}

// A removed worktree may never receive another command. Only inspect sibling
// log directories that have been idle for the full retention interval.
fn expire_inactive(dir: &Path, now: OffsetDateTime) {
    let Ok(siblings) = fs::read_dir(dir.parent().unwrap()) else {
        return;
    };
    for entry in siblings.flatten() {
        let name = entry.file_name();
        if name.len() != 64
            || !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)
            || entry.path() == dir
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir()
            && meta
                .modified()
                .and_then(|t| t.elapsed().map_err(io::Error::other))
                .is_ok_and(|elapsed| elapsed.as_secs() > KEEP_SECONDS)
            && !entry.path().join(".git").exists()
            && !entry.path().join(".engtrace").exists()
        {
            let _ = prune(&entry.path(), now);
        }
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
    let mut counts = [0usize; 4];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name
            .strip_prefix(".pending-")
            .is_some_and(|s| s.len() == 12 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        {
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
            "finding.json" => 3,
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
