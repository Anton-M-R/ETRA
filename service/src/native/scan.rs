use super::{analysis, git};
use crate::{Project, paths, tree};
use anyhow::{Context, Result, ensure};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, openat, statat};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

const READ: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOFOLLOW);
const MAX_TEXT: u64 = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Scan {
    pub entries: BTreeMap<String, Value>,
    pub texts: BTreeMap<String, String>,
    pub excluded: Vec<Value>,
    pub gaps: Vec<String>,
    pub repositories: Vec<Value>,
    git_roots: Vec<String>,
    remaining: u64,
}

fn policy(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let lower = lower.as_str();
    if lower == ".git" {
        return Some("Git metadata");
    }
    if matches!(
        lower,
        ".venv"
            | "node_modules"
            | ".cache"
            | "__pycache__"
            | ".ruff_cache"
            | ".ds_store"
            | ".pytest_cache"
            | "target"
    ) {
        return Some("cache or tool directory");
    }
    if matches!(
        lower,
        ".ssh"
            | ".aws"
            | ".gnupg"
            | ".netrc"
            | ".npmrc"
            | ".pypirc"
            | "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | ".env"
            | ".git-credentials"
            | ".docker"
            | ".kube"
    ) || lower.starts_with(".env.")
        || ["secret", "credential", "password", "private_key"]
            .iter()
            .any(|k| lower.contains(k))
        || [".pem", ".key", ".p12", ".pfx", ".jks"]
            .iter()
            .any(|s| lower.ends_with(s))
    {
        return Some("sensitive name");
    }
    None
}

pub(super) fn regular(root: &Path, path: &str) -> Result<File> {
    let mut parent = File::open(root)?;
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        ensure!(
            !matches!(name, "" | "." | "..") && !name.contains('\\'),
            "invalid path"
        );
        if parts.peek().is_none() {
            let file = File::from(openat(&parent, name, READ, Mode::empty())?);
            let meta = file.metadata()?;
            ensure!(meta.is_file() && meta.nlink() == 1, "unsafe file");
            return Ok(file);
        }
        parent = File::from(openat(
            &parent,
            name,
            READ | OFlags::DIRECTORY,
            Mode::empty(),
        )?);
    }
    anyhow::bail!("missing file")
}

impl Scan {
    pub fn read(
        project: &Project,
        root: &Path,
        previous: Option<&BTreeMap<String, Value>>,
    ) -> Result<Self> {
        paths::ensure_outside(root, &project.root)?;
        paths::ensure_outside(&project.root, root)?;
        let mut scan = Self {
            remaining: 96 * 1024 * 1024,
            ..Self::default()
        };
        let dir = File::open(root)?;
        scan.walk(&dir, "", dir.metadata()?.dev(), previous)?;
        scan.excluded
            .sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        scan.git_roots.sort();
        if previous.is_none() {
            for prefix in &scan.git_roots {
                let repo = git::repository(project, root, prefix, &scan.entries, &scan.excluded);
                scan.repositories.push(repo);
            }
        }
        scan.gaps.sort();
        Ok(scan)
    }

    pub fn checkpoint(project: &Project, checkpoint: &str) -> Result<Self> {
        let mut scan = Self {
            remaining: 96 * 1024 * 1024,
            ..Self::default()
        };
        let show = project.show(checkpoint)?;
        for entry in show["entries"].as_array().context("missing manifest")? {
            let path = entry["path"].as_str().context("missing path")?;
            if entry["kind"] == "file" {
                let size = entry["size"].as_u64().context("missing size")?;
                let sha = entry["sha256"].as_str().context("missing digest")?;
                if scan.want_text(path, size) {
                    let mut data = Vec::new();
                    tree::read_object(&project.root, sha, size, &mut data)?;
                    scan.text(path, data);
                } else {
                    tree::read_object(&project.root, sha, size, io::sink())?;
                }
            }
            scan.entries.insert(path.to_owned(), entry.clone());
        }
        Ok(scan)
    }

    fn want_text(&mut self, path: &str, size: u64) -> bool {
        if size > 1024
            && matches!(
                analysis::format(path),
                "unknown" | "firmware-image" | "mesh" | "native-cad" | "raw"
            )
        {
            return false;
        }
        if size > MAX_TEXT || size > self.remaining {
            self.gaps.push(format!("{path}: text reader limit"));
            return false;
        }
        self.remaining -= size;
        true
    }

    fn text(&mut self, path: &str, data: Vec<u8>) {
        if matches!(
            analysis::format(path),
            "unknown" | "firmware-image" | "mesh" | "native-cad" | "raw"
        ) && !data.starts_with(b"version https://git-lfs.github.com/spec/v1")
        {
            return;
        }
        match String::from_utf8(data) {
            Ok(text) if !text.contains('\0') => {
                if text.starts_with("version https://git-lfs.github.com/spec/v1") {
                    self.gaps
                        .push(format!("{path}: LFS pointer only, object unavailable"));
                } else {
                    self.texts.insert(path.into(), text);
                }
            }
            _ => self.gaps.push(format!("{path}: unreadable text")),
        }
    }

    fn walk(
        &mut self,
        dir: &File,
        prefix: &str,
        dev: u64,
        previous: Option<&BTreeMap<String, Value>>,
    ) -> Result<()> {
        ensure!(prefix.matches('/').count() < 128, "directory too deep");
        let mut names = BTreeSet::new();
        for entry in Dir::read_from(dir)? {
            let entry = entry?;
            match entry.file_name().to_str(){
                Ok("."|"..")=>(),
                Ok(name) if !name.contains('\\')=>{names.insert(name.to_owned());}
                _=>self.excluded.push(json!({"path":format!("{prefix}{:?}",entry.file_name()),"reason":"unsupported name"})),
            }
        }
        for name in names {
            let path = format!("{prefix}{name}");
            let stat = statat(dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
            let kind = FileType::from_raw_mode(stat.st_mode);
            if name == ".git" {
                if kind == FileType::Directory {
                    self.git_roots.push(prefix.to_owned());
                } else {
                    self.gaps
                        .push(format!("{path}: external Git directory not followed"));
                }
            }
            let retained = previous.is_some_and(|p| p.contains_key(&path));
            // An explicit selection overrides name exclusions only. It never
            // authorizes following a link, crossing a mount or reading a device.
            let reason = if i128::from(stat.st_dev) != i128::from(dev) {
                Some("other filesystem")
            } else {
                match kind {
                    FileType::RegularFile if stat.st_nlink != 1 => Some("hard link"),
                    FileType::RegularFile
                        if previous.is_some() && !retained && name == ".DS_Store" =>
                    {
                        continue;
                    }
                    FileType::Directory | FileType::RegularFile if retained => None,
                    FileType::Directory | FileType::RegularFile => policy(&name),
                    _ => Some("link or special file"),
                }
            };
            if let Some(reason) = reason {
                self.excluded.push(json!({"path":path,"reason":reason}));
                continue;
            }
            let flags = if kind == FileType::Directory {
                READ | OFlags::DIRECTORY
            } else {
                READ
            };
            let file = File::from(openat(dir, name.as_str(), flags, Mode::empty())?);
            let meta = file.metadata()?;
            ensure!(
                meta.dev() == dev && i128::from(meta.ino()) == i128::from(stat.st_ino),
                "path changed: {path}"
            );
            let entry = if kind == FileType::Directory {
                self.walk(&file, &format!("{path}/"), dev, previous)?;
                json!({"path":path,"kind":"directory"})
            } else {
                ensure!(meta.is_file() && meta.nlink() == 1, "unsafe file");
                let mut sha = Sha256::new();
                if self.want_text(&path, meta.len()) {
                    let mut data = Vec::new();
                    file.take(meta.len() + 1).read_to_end(&mut data)?;
                    ensure!(data.len() as u64 == meta.len(), "changed length");
                    sha.update(&data);
                    self.text(&path, data);
                } else {
                    ensure!(
                        io::copy(&mut &file, &mut sha)? == meta.len(),
                        "changed length"
                    );
                }
                json!({"path":path,"kind":"file","size":meta.len(),"execute":meta.mode()&0o111,"sha256":format!("{:x}",sha.finalize())})
            };
            self.entries.insert(path, entry);
        }
        Ok(())
    }

    pub fn select(&self, include: &[String]) -> Result<BTreeMap<String, Value>> {
        ensure!(!include.is_empty(), "empty selection");
        for item in include {
            ensure!(
                item == "." || self.entries.contains_key(item),
                "missing or excluded path: {item}"
            );
        }
        Ok(self
            .entries
            .iter()
            .filter(|(p, _)| {
                include
                    .iter()
                    .any(|i| i == "." || Path::new(p).starts_with(i) || Path::new(i).starts_with(p))
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }

    pub fn copy(
        root: &Path,
        stage: &Path,
        selected: &BTreeMap<String, Value>,
        publish: bool,
    ) -> Result<()> {
        for (name, entry) in selected {
            let path = stage.join(name);
            if entry["kind"] == "directory" {
                fs::create_dir(path)?;
            } else {
                let mut input = regular(root, name)?;
                let mut output = File::create_new(path)?;
                io::copy(&mut input, &mut output)?;
                output.set_permissions(Permissions::from_mode(
                    0o600 | entry["execute"].as_u64().unwrap() as u32,
                ))?;
                if publish {
                    output.sync_all()?;
                }
            }
        }
        if publish {
            for (name, entry) in selected.iter().rev() {
                if entry["kind"] == "directory" {
                    File::open(stage.join(name))?.sync_all()?;
                }
            }
        }
        Ok(())
    }

    pub fn token(&self) -> Result<String> {
        Ok(crate::digest(&serde_json::to_vec(&(
            &self.entries,
            &self.repositories,
            &self.excluded,
        ))?))
    }
}
