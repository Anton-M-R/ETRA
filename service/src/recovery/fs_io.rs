use crate::recovery::model::is_valid_sha256;
use crate::{APPLICATION_ID, OBJECTS, Project, SCHEMA_VERSION, STAGING, paths};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};
use rustix::fs::{CWD, Mode, OFlags, openat};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

pub(crate) const READ_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK)
    .union(OFlags::NOFOLLOW);

pub(crate) const WRITE_EXCL_FLAGS: OFlags = OFlags::WRONLY
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

pub(crate) fn open_regular_nofollow(path: &Path) -> Result<(File, fs::Metadata)> {
    let file = File::from(
        openat(CWD, path, READ_FLAGS, Mode::empty())
            .with_context(|| format!("cannot open regular file {}", path.display()))?,
    );
    let meta = file.metadata()?;
    ensure!(meta.nlink() != 0, "file removed while open");
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "unsafe file type or hard link: {}",
        path.display()
    );
    Ok((file, meta))
}

pub(crate) fn copy_hashed(mut input: &File, mut output: impl Write) -> Result<(String, u64)> {
    let mut sha = Sha256::new();
    let mut size = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
        output.write_all(&buf[..n])?;
        size += n as u64;
    }
    Ok((format!("{:x}", sha.finalize()), size))
}

pub(crate) fn read_bounded_regular_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let (file, meta) = open_regular_nofollow(path)?;
    ensure!(
        meta.len() <= max_bytes,
        "metadata file exceeds limit: {}",
        path.display()
    );
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    let n = file.take(max_bytes + 1).read_to_end(&mut bytes)? as u64;
    ensure!(n == meta.len(), "file changed while reading");
    Ok(bytes)
}

pub(crate) fn verify_regular_file(
    path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<()> {
    ensure!(
        is_valid_sha256(expected_sha256),
        "invalid expected digest: {expected_sha256}"
    );
    let (file, meta) = open_regular_nofollow(path)?;
    ensure!(
        meta.len() == expected_size,
        "wrong file size for {}",
        path.display()
    );
    let (digest, size) = copy_hashed(&file, io::sink())?;
    ensure!(
        digest == expected_sha256 && size == expected_size,
        "integrity mismatch for {}",
        path.display()
    );
    Ok(())
}

pub(crate) fn copy_and_verify_file(
    src: &Path,
    dst: &Path,
    expected_sha256: Option<&str>,
    expected_size: Option<u64>,
    final_mode: u32,
) -> Result<(String, u64)> {
    let (src_file, src_meta) = open_regular_nofollow(src)?;
    if let Some(size) = expected_size {
        ensure!(
            src_meta.len() == size,
            "wrong source file size: {}",
            src.display()
        );
    }
    let out = File::from(
        openat(CWD, dst, WRITE_EXCL_FLAGS, Mode::RUSR | Mode::WUSR)
            .with_context(|| format!("cannot create {}", dst.display()))?,
    );
    let (digest, written) = copy_hashed(&src_file, &out)?;
    ensure!(written == src_meta.len(), "source file changed during copy");
    if let Some(size) = expected_size {
        ensure!(written == size, "copied size mismatch");
    }
    if let Some(expected) = expected_sha256 {
        ensure!(
            digest == expected,
            "object integrity failure: digest mismatch for {}",
            src.display()
        );
    }
    out.set_permissions(Permissions::from_mode(final_mode))?;
    out.sync_all()?;
    drop(out);
    verify_regular_file(dst, &digest, written).context("destination verification failed")?;
    Ok((digest, written))
}

pub(crate) fn write_verified_file(dst: &Path, bytes: &[u8], final_mode: u32) -> Result<String> {
    let mut out = File::from(
        openat(CWD, dst, WRITE_EXCL_FLAGS, Mode::RUSR | Mode::WUSR)
            .with_context(|| format!("cannot create {}", dst.display()))?,
    );
    out.write_all(bytes)?;
    out.set_permissions(Permissions::from_mode(final_mode))?;
    out.sync_all()?;
    drop(out);
    let digest = format!("{:x}", Sha256::digest(bytes));
    verify_regular_file(dst, &digest, bytes.len() as u64)
        .context("written file verification failed")?;
    Ok(digest)
}

pub(crate) fn stage_object_into_store(
    project: &Project,
    src_path: &Path,
    expected_sha256: &str,
    expected_size: u64,
) -> Result<()> {
    ensure!(
        is_valid_sha256(expected_sha256),
        "invalid object address: {expected_sha256}"
    );
    let (src_file, src_meta) = open_regular_nofollow(src_path)?;
    ensure!(
        src_meta.len() == expected_size,
        "object integrity failure: wrong size for {expected_sha256}"
    );
    let staging_name = format!(".etrad-{}.part", project.id);
    let mut tmp = tempfile::Builder::new()
        .prefix(&staging_name)
        .rand_bytes(0)
        .tempfile_in(project.root.join(STAGING))?;
    let (digest, written) = copy_hashed(&src_file, &mut tmp)?;
    ensure!(
        digest == expected_sha256 && written == expected_size && written == src_meta.len(),
        "object integrity failure: digest or size mismatch for {expected_sha256}"
    );
    tmp.as_file()
        .set_permissions(Permissions::from_mode(0o400))?;
    tmp.as_file().sync_all()?;
    tmp.rewind()?;
    let (recheck_digest, recheck_size) = copy_hashed(tmp.as_file(), io::sink())?;
    ensure!(
        recheck_digest == expected_sha256 && recheck_size == expected_size,
        "staging integrity failure"
    );

    let dest = project.root.join(OBJECTS).join(expected_sha256);
    match paths::install(tmp.path(), &dest) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            verify_regular_file(&dest, expected_sha256, expected_size)
                .context("object integrity failure: existing object mismatch")
        }
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn inspect_dir_entries(dir: &Path) -> Result<BTreeMap<String, fs::Metadata>> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("unsafe non-UTF-8 entry in {}", dir.display()))?;
        let meta = fs::symlink_metadata(entry.path())?;
        ensure!(
            !meta.is_symlink(),
            "unsafe symlink: {}",
            entry.path().display()
        );
        entries.insert(name, meta);
    }
    Ok(entries)
}

pub(crate) fn ensure_exact_dir_names(
    dir: &Path,
    expected: &BTreeSet<String>,
) -> Result<BTreeMap<String, fs::Metadata>> {
    let actual = inspect_dir_entries(dir)?;
    for name in actual.keys() {
        ensure!(
            expected.contains(name),
            "unexpected entry in {}: {name}",
            dir.display()
        );
    }
    for name in expected {
        ensure!(
            actual.contains_key(name),
            "missing expected entry in {}: {name}",
            dir.display()
        );
    }
    Ok(actual)
}

pub(crate) fn check_sqlite_header(path: &Path, expected_schema: Option<i32>) -> Result<i32> {
    let (mut file, meta) = open_regular_nofollow(path)?;
    ensure!(meta.len() >= 100, "not an ETRA SQLite database");
    let mut header = [0u8; 72];
    file.read_exact(&mut header)
        .context("not an ETRA SQLite database")?;
    ensure!(
        &header[..16] == b"SQLite format 3\0" && header[68..72] == APPLICATION_ID.to_be_bytes(),
        "not an ETRA store database"
    );
    let version = i32::from_be_bytes([header[60], header[61], header[62], header[63]]);
    ensure!(version == SCHEMA_VERSION, "unsupported store schema");
    if let Some(expected) = expected_schema {
        ensure!(version == expected, "schema version mismatch");
    }
    Ok(version)
}

pub(crate) fn sqlite_immutable_uri(path: &Path) -> Result<String> {
    let raw = path
        .to_str()
        .context("non-UTF-8 path cannot be opened as SQLite URI")?;
    let mut encoded = String::with_capacity(raw.len() + 24);
    encoded.push_str("file:");
    for b in raw.bytes() {
        match b {
            b'%' => encoded.push_str("%25"),
            b'?' => encoded.push_str("%3f"),
            b'#' => encoded.push_str("%23"),
            _ => encoded.push(b as char),
        }
    }
    encoded.push_str("?immutable=1");
    Ok(encoded)
}

pub(crate) fn open_sqlite_immutable(path: &Path) -> Result<Connection> {
    ensure!(
        rusqlite::version_number() == 3_053_002,
        "unexpected SQLite version"
    );
    let uri = sqlite_immutable_uri(path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Connection::open_with_flags(uri, flags)?;
    db.pragma_update(None, "trusted_schema", false)?;
    db.pragma_update(None, "query_only", true)?;
    Ok(db)
}

pub(crate) fn verify_sqlite_integrity(db: &Connection) -> Result<()> {
    let mut stmt = db.prepare("PRAGMA integrity_check")?;
    let results: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ensure!(
        results.len() == 1 && results[0] == "ok",
        "SQLite integrity check failed: {results:?}"
    );
    let mut fk_stmt = db.prepare("PRAGMA foreign_key_check")?;
    let fk_rows = fk_stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut violations = Vec::new();
    for row in fk_rows {
        violations.push(row?);
    }
    ensure!(
        violations.is_empty(),
        "SQLite foreign key check failed in tables: {violations:?}"
    );
    Ok(())
}
