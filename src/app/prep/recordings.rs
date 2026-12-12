//! Use the old mirror only as a map of where to look. The disposable file
//! contains fresh source bytes and holes, and never becomes the library mirror.
use super::live::LiveState;
use super::RecordingReadError;
use crate::app::scheduled::{read_scheduled_index, ScheduledIndex};
use rusqlite::{Connection, OpenFlags};
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

const TABLES: [&str; 3] = [
    "media_grabs",
    "media_subscriptions",
    "metadata_subscription_desired_items",
];
const MAX_READ: u64 = 32 * 1024 * 1024;
// set_len may reserve actual storage on filesystems without sparse files.
const MAX_SCRATCH: u64 = 2 * 1024 * 1024 * 1024;

// Uncopied B-tree pages appear corrupt when SQLite follows an outdated map.
// A busy file or failed read does not justify a second, much larger transfer.
impl From<rusqlite::Error> for RecordingReadError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase, SchemaChanged};
        match error.sqlite_error_code() {
            Some(DatabaseCorrupt | NotADatabase | SchemaChanged) => Self::Layout(error.to_string()),
            _ => Self::Unavailable(io::Error::other(error)),
        }
    }
}

fn over_budget(reason: &'static str) -> RecordingReadError {
    io::Error::new(io::ErrorKind::FileTooLarge, reason).into()
}

fn recording_pages(db: &Connection, page_size: u64) -> Result<HashSet<u32>, RecordingReadError> {
    let actual_size: u64 = db.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if actual_size != page_size {
        return Err(RecordingReadError::Layout(
            "Library page size changed".into(),
        ));
    }
    let mut trees = db.prepare(
        "SELECT 'sqlite_schema', 1, 'table'
         UNION ALL
         SELECT name, rootpage, type FROM main.sqlite_schema
         WHERE type IN ('table', 'index')
           AND (tbl_name IN (?1, ?2, ?3) OR tbl_name GLOB 'sqlite_stat*')",
    )?;
    // A single name constraint lets dbstat walk just this tree, including
    // overflow pages. A full dbstat scan would also walk the holes.
    let mut stat = db.prepare("SELECT pageno, pagetype FROM main.dbstat('main') WHERE name=?1")?;
    let mut trees = trees.query(TABLES)?;
    let mut tables = HashSet::new();
    let mut pages = HashSet::new();
    while let Some(tree) = trees.next()? {
        let name: String = tree.get(0)?;
        let root: u32 = tree.get(1)?;
        let mut rows = stat.query([&name])?;
        let mut found_root = false;
        while let Some(row) = rows.next()? {
            let page: u32 = row.get(0)?;
            let kind: String = row.get(1)?;
            if page == 0
                || u64::from(page) * page_size > MAX_SCRATCH
                || !pages.insert(page)
                || !matches!(kind.as_str(), "internal" | "leaf" | "overflow")
            {
                return Err(RecordingReadError::Layout(format!(
                    "Invalid {name} page {page} ({kind})"
                )));
            }
            found_root |= page == root && kind != "overflow";
            if pages.len() as u64 * page_size > MAX_READ {
                return Err(over_budget(
                    "Recording data exceeds the selective read limit",
                ));
            }
        }
        if !found_root {
            return Err(RecordingReadError::Layout(
                "Missing recording tree root".into(),
            ));
        }
        if tree.get::<_, String>(2)? == "table" {
            tables.insert(name);
        }
    }
    if !TABLES.iter().all(|name| tables.contains(*name)) {
        return Err(RecordingReadError::Layout(
            "Missing recording tables".into(),
        ));
    }
    Ok(pages)
}

pub(super) fn read(src: &Path, mirror: &Path) -> Result<(ScheduledIndex, u64), RecordingReadError> {
    let initial = LiveState::read(src)?;
    let length = initial.main.len;
    let raw = u16::from_be_bytes([initial.main.header[16], initial.main.header[17]]);
    let page_size = if raw == 1 { 65536 } else { u64::from(raw) };
    if length > MAX_SCRATCH {
        return Err(over_budget(
            "The library exceeds the selective read size limit",
        ));
    }
    if page_size < 512
        || !page_size.is_power_of_two()
        || length < page_size
        || !length.is_multiple_of(page_size)
    {
        return Err(RecordingReadError::Layout(
            "Unsupported library page layout".into(),
        ));
    }
    let previous = Connection::open_with_flags(mirror, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // PEX's local origin table can extend its copy by several pages.
    // Its layout is only a hint. Read no further than the current file.
    let block_size = page_size.max(32 * 1024);
    let block = |page: u32| (u64::from(page - 1) * page_size / block_size) * block_size;
    let blocks: BTreeSet<_> = recording_pages(&previous, page_size)?
        .into_iter()
        .map(block)
        .filter(|&offset| offset < length)
        .collect();
    if blocks.len() as u64 * block_size > MAX_READ {
        return Err(over_budget("Recording pages are too widely scattered"));
    }
    drop(previous);

    let dir = tempfile::tempdir()?;
    let staged = dir.path().join("recordings.db");
    let mut output = File::create_new(&staged)?;
    output.set_len(length)?;
    let mut input = File::open(src)?;
    let mut buffer = vec![0; block_size as usize];
    let mut copied = 0;
    for offset in &blocks {
        let count = (length - offset).min(buffer.len() as u64) as usize;
        input.seek(SeekFrom::Start(*offset))?;
        input.read_exact(&mut buffer[..count])?;
        output.seek(SeekFrom::Start(*offset))?;
        output.write_all(&buffer[..count])?;
        copied += count as u64;
    }
    drop(output);
    drop(input);
    let wal_bytes = initial.capture_schedule_log(src, &staged)?;
    let db = Connection::open_with_flags(&staged, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // A missing final overflow page can look like valid zero-filled data.
    // Require coverage even when SQLite can traverse the whole tree.
    let mut missing = recording_pages(&db, page_size)?;
    missing.retain(|&page| u64::from(page) * page_size > length || !blocks.contains(&block(page)));
    if !missing.is_empty() && wal_bytes > 0 {
        // New bookings can allocate pages that exist only in this WAL.
        super::wal::remove_covered(&super::sqlite_sidecar_path(&staged, "wal"), &mut missing)?;
    }
    if !missing.is_empty() {
        return Err(RecordingReadError::Layout(
            "Recording pages moved outside the copied ranges".into(),
        ));
    }
    for table in TABLES {
        let result: String =
            db.query_row(&format!("PRAGMA main.quick_check({table})"), [], |row| {
                row.get(0)
            })?;
        if result != "ok" {
            return Err(RecordingReadError::Layout(
                "Recording table failed SQLite validation".into(),
            ));
        }
    }
    let index =
        read_scheduled_index(&db, chrono::Utc::now().timestamp()).map_err(io::Error::other)?;
    Ok((index, copied + wal_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(src: &Path, mirror: &Path) {
        let db = Connection::open(src).unwrap();
        db.execute_batch(
            "PRAGMA page_size=4096;
             CREATE TABLE media_grabs(status INTEGER, extra_data TEXT);
             CREATE TABLE media_subscriptions(id INTEGER PRIMARY KEY, extra_data TEXT);
             CREATE TABLE metadata_subscription_desired_items(sub_id INTEGER, remote_id TEXT);
             CREATE INDEX desired_by_sub ON metadata_subscription_desired_items(sub_id);
             CREATE TABLE artwork(image BLOB);
             ANALYZE;
             INSERT INTO artwork VALUES(zeroblob(1048576));",
        )
        .unwrap();
        drop(db);
        fs::copy(src, mirror).unwrap();
    }

    #[test]
    fn selective_read_follows_wal_then_checkpoint_and_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("library.db");
        let mirror = dir.path().join("mirror.db");
        fixture(&src, &mirror);
        let old = fs::read(&mirror).unwrap();
        let writer = Connection::open(&src).unwrap();
        writer
            .execute_batch(
                r#"PRAGMA journal_mode=WAL;
               PRAGMA wal_autocheckpoint=0;
               INSERT INTO media_subscriptions VALUES(1, '{"hi:guid":"plex://movie/example"}');"#,
            )
            .unwrap();
        let (index, with_log) = read(&src, &mirror).unwrap();
        assert!(!index.is_empty());
        assert!(with_log < old.len() as u64 / 2);
        writer
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .unwrap();
        let (index, without_log) = read(&src, &mirror).unwrap();
        assert!(!index.is_empty());
        assert!(without_log < with_log);
        writer
            .execute("DELETE FROM media_subscriptions", [])
            .unwrap();
        assert!(read(&src, &mirror).unwrap().0.is_empty());
        assert_eq!(fs::read(&mirror).unwrap(), old);
    }

    #[test]
    fn uncovered_overflow_page_requires_a_full_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("library.db");
        let mirror = dir.path().join("mirror.db");
        fixture(&src, &mirror);
        let request =
            serde_json::json!({"hi:guid":"plex://movie/example", "data":"x".repeat(5000)});
        let writer = Connection::open(&src).unwrap();
        writer
            .execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
            .unwrap();
        writer
            .execute(
                "INSERT INTO media_subscriptions VALUES(1, ?1)",
                [request.to_string()],
            )
            .unwrap();
        assert!(!read(&src, &mirror).unwrap().0.is_empty());
        drop(writer);
        assert!(matches!(
            read(&src, &mirror),
            Err(RecordingReadError::Layout(_))
        ));
        fs::copy(&src, &mirror).unwrap();
        assert!(!read(&src, &mirror).unwrap().0.is_empty());
        fs::remove_file(&src).unwrap();
        assert!(matches!(
            read(&src, &mirror),
            Err(RecordingReadError::Unavailable(_))
        ));
    }
}
