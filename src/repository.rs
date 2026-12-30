//! Read committed blobs directly. Do not run checkout filters or touch the Git index.

use crate::error::{Error, Result, ensure};
use crate::fields::names;
use crate::json::fingerprint;
use crate::sources::{self, relative};
use crate::store::Store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub const POLICY: &str = ".engtrace/project.json";

fn command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("--no-replace-objects").arg("-C").arg(root);
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = command(root)
        .args(args)
        .output()
        .map_err(|e| Error::new("git", format!("Cannot run Git: {e}")))?;
    ensure!(
        output.status.success(),
        "git",
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}
fn utf8(data: &[u8]) -> Result<&str> {
    std::str::from_utf8(data).map_err(|_| Error::new("git", "Expected UTF-8 paths in the Git tree"))
}

fn resolve(root: &Path, reference: &str) -> Result<String> {
    ensure!(
        !reference.trim().is_empty(),
        "git",
        "Specify a Git revision"
    );
    let raw = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{reference}^{{commit}}"),
        ],
    )
    .map_err(|e| {
        Error::new(
            "git",
            format!("Cannot resolve {reference} to a commit. {e}"),
        )
    })?;
    let commit = utf8(&raw)?.trim();
    ensure!(
        matches!(commit.len(), 40 | 64) && commit.bytes().all(|c| c.is_ascii_hexdigit()),
        "git",
        "Expected one Git commit"
    );
    Ok(commit.into())
}

/// Freeze all tips before reading any tree. If the caller supplies the base,
/// it must itself be a common ancestor of HEAD and each published tip.
pub(crate) fn common_base(
    root: &Path,
    base: Option<&str>,
    refs: &[String],
) -> Result<(String, Vec<String>)> {
    let tips = std::iter::once("HEAD")
        .chain(refs.iter().map(String::as_str))
        .map(|r| resolve(root, r))
        .collect::<Result<Vec<_>>>()?;
    let supplied = base.map(|r| resolve(root, r)).transpose()?;
    let mut args = vec!["merge-base", "--all", "--octopus"];
    args.extend(tips.iter().chain(&supplied).map(String::as_str));
    let result = git(root, &args).map_err(|e| {
        if e.message.is_empty() {
            Error::new(
                "git",
                "No common ancestor. Check that the histories are available locally.",
            )
        } else {
            e
        }
    })?;
    let common = utf8(&result)?.trim();
    ensure!(
        !common.is_empty() && !common.contains('\n'),
        "git",
        "Expected a unique common ancestor. Supply --base explicitly."
    );
    ensure!(
        supplied.as_deref().is_none_or(|s| s == common),
        "git",
        "The base must be an ancestor of HEAD and every named revision"
    );
    Ok((common.to_owned(), tips))
}

pub struct Entry {
    pub oid: String,
    pub regular: bool,
}

pub struct Tree {
    pub commit: String,
    pub project_path: String,
    pub entries: BTreeMap<String, Entry>,
    root: PathBuf,
}

impl Tree {
    /// A rewritten commit can still be readable until Git prunes it. Count
    /// detached HEAD for CI, but do not rely on reflogs or the stash.
    pub(crate) fn retained(&self) -> Result<bool> {
        Ok(git(
            &self.root,
            &[
                "rev-list",
                "-1",
                &self.commit,
                "--not",
                "--ignore-missing", // HEAD can be unborn on an orphan branch.
                "HEAD",
                "--branches",
                "--tags",
                "--remotes",
                "--",
            ],
        )?
        .is_empty())
    }

    pub fn read(root: &Path, reference: &str) -> Result<Self> {
        Self::read_at(root, reference, None)
    }

    /// Use the same literal path in the Git tree for release and verification.
    /// The original directory need not exist in the current checkout.
    pub(crate) fn read_at(root: &Path, reference: &str, original: Option<&str>) -> Result<Self> {
        let commit = resolve(root, reference)?;
        let project_path = match original {
            Some(path) => path.to_owned(),
            None => {
                let prefix = git(root, &["rev-parse", "--show-prefix"])?;
                utf8(&prefix)?.strip_suffix("/\n").unwrap_or(".").to_owned()
            }
        };
        let prefix = if project_path == "." {
            String::new()
        } else {
            ensure!(
                !project_path.contains('\0')
                    && project_path
                        .split('/')
                        .all(|c| !matches!(c, "" | "." | "..")),
                "modified",
                "Invalid project path in release"
            );
            format!("{project_path}/")
        };
        let path = if prefix.is_empty() { "." } else { &prefix };
        let raw = git(
            root,
            &[
                "--literal-pathspecs",
                "ls-tree",
                "--full-tree",
                "-r",
                "-z",
                &commit,
                "--",
                path,
            ],
        )?;
        let mut entries = BTreeMap::new();
        for row in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
            let bad = || Error::new("git", "Invalid ls-tree output");
            let (header, name) = utf8(row)?.split_once('\t').ok_or_else(bad)?;
            let name = name.strip_prefix(&prefix).ok_or_else(bad)?;
            let mut columns = header.split_whitespace();
            let mode = columns.next().ok_or_else(bad)?;
            let kind = columns.next().ok_or_else(bad)?;
            let oid = columns.next().ok_or_else(bad)?.to_owned();
            let regular = kind == "blob" && matches!(mode, "100644" | "100755");
            entries.insert(name.into(), Entry { oid, regular });
        }
        Ok(Self {
            root: root.into(),
            commit,
            project_path,
            entries,
        })
    }

    pub fn blobs(&self) -> Result<Blobs> {
        let mut child = command(&self.root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Ok(Blobs {
            child,
            input: Some(input),
            reader,
        })
    }

    pub fn register(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str).filter(|s| {
            *s == POLICY
                || s.starts_with(".engtrace/records/")
                || s.starts_with(".engtrace/reviews/")
        })
    }

    fn input(&self, name: &str) -> Result<&Entry> {
        relative(name.strip_prefix(".engtrace/").unwrap_or(name))?;
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| Error::new("git", format!("Input missing from Git: {name}")))?;
        ensure!(entry.regular, "git", "Expected a regular Git file: {name}");
        Ok(entry)
    }

    /// Read the register in path order without extracting a copy per branch.
    /// Native checks still need the corresponding files at the supplied root.
    pub(crate) fn load_register(&self, blobs: &mut Blobs, root: &Path) -> Result<Store> {
        let mut bytes = Vec::new();
        let mut read = |path: &Path, entry: &Entry| {
            bytes.clear();
            blobs.copy(entry, &mut bytes)?;
            crate::json::parse_file(path, &bytes)
        };
        let policy = sources::Policy::new(&read(Path::new(POLICY), self.input(POLICY)?)?)?;
        let mut files = Vec::new();
        for name in self.register().filter(|name| *name != POLICY) {
            let entry = self.input(name)?;
            let path = Path::new(name);
            if crate::store::register_file(path)? {
                files.push((path, entry));
            }
        }
        let records = files
            .into_iter()
            .map(|(path, entry)| Ok((path, read(path, entry)?)));
        Store::from_records(root, policy, records)
    }

    pub fn restore<'a>(
        &self,
        blobs: &mut Blobs,
        dest: &Path,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> Result<()> {
        for name in paths {
            let entry = self.input(name)?;
            let output = dest.join(name);
            fs::create_dir_all(output.parent().unwrap())?;
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(output)?;
            blobs.copy(entry, &mut file)?;
        }
        Ok(())
    }

    /// Check attributes for a useful error without invoking any clean or smudge command.
    pub fn mismatch(&self, name: &str) -> Value {
        let attrs = git(
            &self.root,
            &[
                "check-attr",
                "-z",
                "filter",
                "text",
                "eol",
                "working-tree-encoding",
                "--",
                name,
            ],
        )
        .unwrap_or_default();
        let filter = attrs
            .split(|b| *b == 0)
            .skip(2)
            .step_by(3)
            .any(|s| !matches!(s, b"unspecified" | b"unset" | b""));
        if filter && self.entries.contains_key(name) {
            json!({"code":"git-bytes","path":name,"message":"Working bytes differ from the committed blob. Check Git filters, LFS and line endings."})
        } else {
            json!({"code":"uncommitted","path":name,"message":"Commit the selected revisions and native bytes before release"})
        }
    }
}

/// One process for the whole tree. Each response has a size-delimited body.
pub struct Blobs {
    child: Child,
    input: Option<ChildStdin>,
    reader: BufReader<ChildStdout>,
}

impl Blobs {
    fn copy(&mut self, entry: &Entry, target: &mut impl Write) -> Result<()> {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{}", entry.oid)?;
        input.flush()?;
        let mut header = String::new();
        self.reader.read_line(&mut header)?;
        let mut words = header.split_whitespace();
        ensure!(
            words.next() == Some(entry.oid.as_str()) && words.next() == Some("blob"),
            "git",
            "Cannot read committed blob {}",
            entry.oid
        );
        let size = words
            .next()
            .and_then(|len| len.parse::<u64>().ok())
            .ok_or_else(|| Error::new("git", "Invalid Git blob length"))?;
        let written = io::copy(&mut self.reader.by_ref().take(size), target)?;
        let mut newline = [0];
        self.reader.read_exact(&mut newline)?;
        ensure!(
            written == size && newline[0] == b'\n',
            "git",
            "Incomplete Git blob"
        );
        Ok(())
    }

    pub fn matches(&mut self, path: &Path, entry: Option<&Entry>) -> Result<bool> {
        let Some(entry) = entry.filter(|e| e.regular) else {
            return Ok(false);
        };
        if path.is_symlink() || !path.is_file() {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        self.copy(entry, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()) == fingerprint(path)?)
    }
}
impl Drop for Blobs {
    fn drop(&mut self) {
        drop(self.input.take());
        // A consumer may return on a failed write with the producer still in a large blob.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn history(
    store: &Store,
    base: &str,
    report: &mut Value,
    diagnostics: &mut Vec<Value>,
    incremental: bool,
) -> Result<()> {
    let tree = Tree::read(&store.root, base)?;
    report["base"] = json!(tree.commit);
    if !tree.entries.contains_key(POLICY) {
        diagnostics.push(json!({"code":"base-project","base":tree.commit,"path":POLICY,
            "message":"The base has no project policy at this location. Review the initial register or directory move and choose a trusted commit that contains it."}));
    }
    let mut blobs = tree.blobs()?;
    for (name, entry) in &tree.entries {
        if name.starts_with(".engtrace/") && !blobs.matches(&store.root.join(name), Some(entry))? {
            let (code, message) = if name == POLICY {
                ("policy", "Review the coverage policy change")
            } else {
                ("history", "Prior record removed or rewritten")
            };
            diagnostics.push(json!({"code":code,"path":name,"base":tree.commit,"message":message}));
        }
    }
    if !incremental {
        return Ok(());
    }
    // The base comparison above protects every prior record. A path stays
    // adopted even if an intermediate revision was its only owner.
    let previous: BTreeSet<_> = store
        .records
        .values()
        .flat_map(|r| r["hashes"].as_object().unwrap().keys().map(String::as_str))
        .collect();
    let mut deferred = BTreeSet::new();
    for name in names(report, "uncovered") {
        if !previous.contains(name)
            && blobs.matches(&sources::path(&store.root, name)?, tree.entries.get(name))?
        {
            deferred.insert(name.to_owned());
        }
    }
    for name in tree.entries.keys().filter(|n| store.policy.controls(n)) {
        if !sources::path(&store.root, name)?.is_file() {
            diagnostics.push(json!({"code":"deleted-controlled","path":name,"base":tree.commit,"message":"Review removal of a controlled file"}));
        }
    }
    diagnostics.retain(|d| {
        d["code"] != "uncovered" || !deferred.contains(d["path"].as_str().unwrap_or_default())
    });
    report["mode"] = json!("incremental");
    report["deferred"] = json!(deferred);
    Ok(())
}
