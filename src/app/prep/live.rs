//! The only SQLite connection is to a private local copy. Cache the original
//! bytes separately because SQLite replay and the PEX origin stamp change them.
use super::{
    install_snapshot, source_guard, source_state, sqlite_sidecar_path, wal, FileState, MirrorOrigin,
};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::NamedTempFile;

const BLOCK: usize = 1024 * 1024;
const SCHEDULE_LOG_LIMIT: u64 = 32 * 1024 * 1024;
const MAGIC: &[u8] = b"PEX library base v1\n";

pub(super) fn cache_path(dst: &Path) -> PathBuf {
    sqlite_sidecar_path(dst, "pex-base")
}

pub(super) struct LiveState {
    pub(super) main: FileState,
    identity: (u64, u64, u64),
    log: Option<FileState>,
}

impl LiveState {
    pub(super) fn read(src: &Path) -> io::Result<Self> {
        let identity = source_guard::identity(src)?;
        let (main, log) = source_state(src)?;
        if main.header.len() != 100 || !main.header.starts_with(b"SQLite format 3\0") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Not a Plex SQLite database",
            ));
        }
        Ok(Self {
            main,
            identity,
            log: log.filter(|s| s.len > 0),
        })
    }

    fn generation(&self) -> Option<&[u8]> {
        self.log.as_ref().map(|s| s.header.as_slice())
    }

    fn verify_base(&self, current: &Self) -> io::Result<()> {
        if self.main != current.main
            || self.identity != current.identity
            || self.generation() != current.generation()
        {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Plex changed the main database or reset its log during the read",
            ));
        }
        Ok(())
    }

    pub(super) fn capture_schedule_log(&self, src: &Path, staged: &Path) -> io::Result<u64> {
        self.capture_log(src, staged, SCHEDULE_LOG_LIMIT)
    }

    // A normal Plex write changes the WAL while the large main file is in
    // flight. Only the much shorter log capture needs to be stable in that case.
    fn capture_log(&self, src: &Path, staged: &Path, mut budget: u64) -> io::Result<u64> {
        let mut current = Self::read(src)?;
        for _ in 0..3 {
            self.verify_base(&current)?;
            let Some(log) = &current.log else {
                return Ok(0);
            };
            if log.header.len() != 32 || self.main.header[18..20] != [2, 2] {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Incomplete or incompatible SQLite WAL",
                ));
            }
            let db_page = u16::from_be_bytes([self.main.header[16], self.main.header[17]]);
            let page_size = if db_page == 1 {
                65536
            } else {
                u32::from(db_page)
            };
            if log.header[8..12] != page_size.to_be_bytes() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "WAL page size differs from the library",
                ));
            }
            let result = wal::capture(
                &sqlite_sidecar_path(src, "wal"),
                &sqlite_sidecar_path(staged, "wal"),
                &log.header,
                log.len,
                &mut budget,
            );
            if result
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::FileTooLarge)
            {
                return result;
            }
            let after = Self::read(src)?;
            self.verify_base(&after)?;
            if after.log == current.log {
                return result;
            }
            current = after;
        }
        Err(io::Error::other(
            "Plex was still updating the log after three short reads",
        ))
    }

    // The cache is a single atomically replaced file: source key, exact main
    // bytes, digest. It is never opened by SQLite or patched in place.
    fn cache_key(&self, src: &Path) -> Option<Vec<u8>> {
        if self.identity.1 == 0 || (self.generation().is_none() && self.main.header[18] == 2) {
            return None;
        }
        let mut key = MAGIC.to_vec();
        serde_json::to_writer(
            &mut key,
            &(src, self.identity, &self.main, self.generation()),
        )
        .ok()?;
        key.push(b'\n');
        Some(key)
    }
}

enum TransferError {
    Read(io::Error),
    Write(io::Error),
}

impl From<TransferError> for io::Error {
    fn from(error: TransferError) -> Self {
        match error {
            TransferError::Read(e) | TransferError::Write(e) => e,
        }
    }
}

fn transfer(
    input: &mut File,
    output: &mut File,
    length: u64,
    mut progress: impl FnMut(u64),
) -> Result<[u8; 16], TransferError> {
    let mut buffer = vec![0; BLOCK];
    let mut digest = md5::Context::new();
    let mut done = 0;
    while done < length {
        let n = (length - done).min(BLOCK as u64) as usize;
        input
            .read_exact(&mut buffer[..n])
            .map_err(TransferError::Read)?;
        output
            .write_all(&buffer[..n])
            .map_err(TransferError::Write)?;
        digest.consume(&buffer[..n]);
        done += n as u64;
        progress(done);
    }
    Ok(digest.compute().0)
}

fn restore(path: &Path, key: &[u8], length: u64, staged: &Path) -> io::Result<bool> {
    // A cache read failure can be remedied by fetching the source again.
    // A failed local write would also fail after a long network transfer.
    let Ok(mut cache) = File::open(path) else {
        return Ok(false);
    };
    if !cache
        .metadata()
        .is_ok_and(|m| m.len() == length + key.len() as u64 + 16)
    {
        return Ok(false);
    }
    let mut header = vec![0; key.len()];
    if cache.read_exact(&mut header).is_err() || header != key {
        return Ok(false);
    }
    let digest = match transfer(&mut cache, &mut File::create(staged)?, length, |_| {}) {
        Ok(digest) => digest,
        Err(TransferError::Read(_)) => return Ok(false),
        Err(TransferError::Write(e)) => return Err(e),
    };
    let mut expected = [0; 16];
    Ok(cache.read_exact(&mut expected).is_ok() && digest == expected)
}

fn prepare_cache(
    staged: &Path,
    path: &Path,
    key: &[u8],
    digest: [u8; 16],
) -> io::Result<NamedTempFile> {
    if path.try_exists()? {
        let mut magic = vec![0; MAGIC.len()];
        File::open(path)?.read_exact(&mut magic)?;
        if magic != MAGIC {
            return Err(io::Error::other(
                "The library cache path contains an unrelated file",
            ));
        }
    }
    let mut candidate = NamedTempFile::new_in(staged.parent().unwrap())?;
    candidate.write_all(key)?;
    io::copy(&mut File::open(staged)?, &mut candidate)?;
    candidate.write_all(&digest)?;
    candidate.as_file().sync_all()?;
    Ok(candidate)
}

pub(super) fn refresh(src: &Path, dst: &Path, report: &impl Fn(String)) -> io::Result<String> {
    let result = attempt(src, dst, report, || {});
    if result
        .as_ref()
        .is_err_and(|err| err.kind() == io::ErrorKind::WouldBlock)
    {
        report("Plex changed the library during the read. Retrying once…".into());
        return attempt(src, dst, report, || {});
    }
    result
}

pub(super) fn attempt(
    src: &Path,
    dst: &Path,
    report: &impl Fn(String),
    after_main: impl FnOnce(),
) -> io::Result<String> {
    let state = LiveState::read(src)?;
    let parent = dst.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let scratch = tempfile::tempdir_in(parent)?;
    let staged = NamedTempFile::new_in(scratch.path())?.into_temp_path();
    let path = cache_path(dst);
    let key = state.cache_key(src);
    let length = state.main.len;
    let reused = match &key {
        Some(key) => restore(&path, key, length, &staged)?,
        None => false,
    };
    let digest = if reused {
        report("Reused the verified library base. Reading Plex changes…".into());
        None
    } else {
        let mut last = Instant::now();
        let digest = transfer(
            &mut File::open(src)?,
            &mut File::create(&staged)?,
            length,
            |done| {
                if last.elapsed().as_secs() >= 1 {
                    report(format!(
                        "Reading library — {} of {} MB",
                        done / 1_000_000,
                        length.div_ceil(1_000_000)
                    ));
                    last = Instant::now();
                }
            },
        )?;
        Some(digest)
    };
    after_main();
    let wal_bytes = state.capture_log(src, &staged, u64::MAX)?;
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let mut pending = None;
    if let (Some(key), Some(digest)) = (key, digest) {
        match prepare_cache(&staged, &path, &key, digest) {
            Ok(file) => pending = Some(file),
            Err(e) => report(format!("Could not cache the library base: {e}")),
        }
    }
    let action = if reused {
        "reused local base".to_string()
    } else {
        format!("copied {:.1} MB", length as f64 / 1e6)
    };
    let message = format!(
        "Library snapshot: live source {}, {now} ({action}, {:.2} MB of log changes).",
        src.display(),
        wal_bytes as f64 / 1e6
    );
    report("Validating the library locally…".into());
    install_snapshot(
        staged,
        dst,
        &MirrorOrigin::LiveLibrary {
            source: src.to_path_buf(),
            message: message.clone(),
        },
    )?;
    if let Some(file) = pending {
        if let Err(e) = file.persist(&path) {
            report(format!("Could not save the library base: {e}"));
        }
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{prep::recover_library, test_fixtures::database};
    use rusqlite::Connection;

    #[test]
    fn cache_read_miss_falls_back_but_failed_staging_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let key = b"key";
        assert!(!restore(&cache, key, 1, dir.path()).unwrap());
        fs::write(&cache, [key.as_slice(), b"x", &[0; 16]].concat()).unwrap();
        // Creating a local file over an existing directory must fail.
        assert!(restore(&cache, key, 1, dir.path()).is_err());
    }

    #[test]
    fn cached_base_replays_latest_commits_and_rebuilds_on_damage_reset_and_switch() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("library.db");
        let dst = dir.path().join("mirror.db");
        let other = dir.path().join("other.db");
        database(&src);
        database(&other);
        let writer = Connection::open(&src).unwrap();
        writer
            .execute_batch(
                "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            UPDATE metadata_items SET title='First';",
            )
            .unwrap();
        let refresh = |source: &Path| recover_library(source, &dst, true, |_| {}).unwrap();
        let title = || {
            Connection::open(&dst)
                .unwrap()
                .query_row("SELECT title FROM metadata_items", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap()
        };
        assert!(refresh(&src).contains("copied"));
        let cache = cache_path(&dst);
        let original = fs::read(&cache).unwrap();
        writer
            .execute("UPDATE metadata_items SET title='Second'", [])
            .unwrap();
        assert!(refresh(&src).contains("reused local base"));
        assert_eq!(title(), "Second");
        assert_eq!(fs::read(&cache).unwrap(), original);
        let mut bad = original.clone();
        let offset = bad.len() / 2;
        bad[offset] ^= 1;
        fs::write(&cache, bad).unwrap();
        assert!(refresh(&src).contains("copied"));
        assert_eq!(fs::read(&cache).unwrap(), original);
        writer
            .execute_batch(
                "PRAGMA wal_checkpoint(RESTART);
            UPDATE metadata_items SET title='Third';",
            )
            .unwrap();
        assert!(refresh(&src).contains("copied"));
        assert_eq!(title(), "Third");
        assert!(refresh(&other).contains("copied"));
        assert_eq!(title(), "Fixture Movie");
        assert!(super::super::read_mirror_origin(&src).unwrap().is_none());
    }
}
