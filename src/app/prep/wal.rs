//! Read a live WAL as a bounded byte stream. Only SQLite on the local machine
//! will open the staged database and replay the committed frames.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

const HEADER_SIZE: usize = 32;
const FRAME_HEADER_SIZE: usize = 24;
const BUFFER_SIZE: usize = 256 * 1024;

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

// SQLite stores all checksum results in big-endian order. The magic number
// controls the byte order of the input words, independently of this machine.
fn update_checksum(sum: &mut [u32; 2], data: &[u8], big_endian: bool) {
    let read = |bytes: &[u8]| {
        let n = word(bytes);
        if big_endian {
            n
        } else {
            n.swap_bytes()
        }
    };
    for pair in data.chunks_exact(8) {
        sum[0] = sum[0].wrapping_add(read(pair)).wrapping_add(sum[1]);
        sum[1] = sum[1].wrapping_add(read(&pair[4..])).wrapping_add(sum[0]);
    }
}

/// Copy through the last verified commit, skipping the preallocated tail
/// from earlier checkpoints. The caller checks the source again before use.
pub(super) fn capture(
    src_wal: &Path,
    dst_wal: &Path,
    expected_header: &[u8],
    max_len: u64,
    budget: &mut u64,
) -> io::Result<u64> {
    // Limit bytes below the buffer to count read-ahead, uncommitted frames
    // and abandoned attempts. An old preallocated tail need never be read.
    let limit = max_len.min(*budget);
    let mut input = BufReader::with_capacity(BUFFER_SIZE, File::open(src_wal)?.take(limit));
    let result = copy_commits(&mut input, dst_wal, expected_header, max_len);
    *budget -= limit - input.get_ref().limit();
    if limit < max_len
        && *budget == 0
        && result
            .as_ref()
            .is_err_and(|err| err.kind() == io::ErrorKind::UnexpectedEof)
    {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "Plex log exceeded the recording refresh read limit",
        ));
    }
    result
}

fn copy_commits(
    input: &mut impl Read,
    dst_wal: &Path,
    expected_header: &[u8],
    max_len: u64,
) -> io::Result<u64> {
    let mut output = BufWriter::with_capacity(BUFFER_SIZE, File::create(dst_wal)?);
    if max_len == 0 && expected_header.is_empty() {
        return Ok(0);
    }

    let mut header = [0; HEADER_SIZE];
    input.read_exact(&mut header)?;
    if header != expected_header {
        return Err(invalid("Plex WAL changed before capture"));
    }
    let big_endian = match word(&header) {
        0x377f_0682 => false,
        0x377f_0683 => true,
        _ => return Err(invalid("Invalid SQLite WAL signature")),
    };
    if word(&header[4..]) != 3_007_000 {
        return Err(invalid("Unsupported SQLite WAL format"));
    }
    let page_size = word(&header[8..]) as usize;
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(invalid("Invalid SQLite WAL page size"));
    }
    let mut sum = [0, 0];
    update_checksum(&mut sum, &header[..24], big_endian);
    if sum != [word(&header[24..]), word(&header[28..])] {
        return Err(invalid("Invalid SQLite WAL header checksum"));
    }

    output.write_all(&header)?;
    let mut frame = vec![0; FRAME_HEADER_SIZE + page_size];
    let mut consumed = HEADER_SIZE as u64;
    let mut committed = 0;
    while consumed < max_len {
        input.read_exact(&mut frame)?;
        if frame[8..16] != header[16..24] {
            // A reset changes both salts. The old frames can still occupy
            // hundreds of megabytes after the end of the current log.
            break;
        }
        let page = word(&frame);
        let db_pages = word(&frame[4..]);
        if page == 0 || page == u32::MAX || db_pages == u32::MAX {
            return Err(invalid("Invalid SQLite WAL page number"));
        }
        update_checksum(&mut sum, &frame[..8], big_endian);
        update_checksum(&mut sum, &frame[FRAME_HEADER_SIZE..], big_endian);
        if sum != [word(&frame[16..]), word(&frame[20..])] {
            return Err(invalid("Invalid SQLite WAL frame checksum"));
        }
        output.write_all(&frame)?;
        consumed += frame.len() as u64;
        if db_pages != 0 {
            committed = consumed;
        }
    }
    output.flush()?;
    if consumed != committed {
        output.get_ref().set_len(committed)?;
    }
    Ok(committed)
}

/// The local WAL produced by capture ends exactly on a verified commit.
/// Only check its page numbers if the main-file map missed pages.
pub(super) fn remove_covered(path: &Path, missing: &mut HashSet<u32>) -> io::Result<()> {
    let mut input = BufReader::with_capacity(BUFFER_SIZE, File::open(path)?);
    let length = input.get_ref().metadata()?.len();
    let mut header = [0; HEADER_SIZE];
    input.read_exact(&mut header)?;
    let page_size = word(&header[8..]) as usize;
    if !(512..=65_536).contains(&page_size) || !page_size.is_power_of_two() {
        return Err(invalid("Invalid local WAL page size"));
    }
    let mut frame = vec![0; FRAME_HEADER_SIZE + page_size];
    let mut offset = HEADER_SIZE as u64;
    while !missing.is_empty() && offset < length {
        input.read_exact(&mut frame)?;
        missing.remove(&word(&frame));
        offset += frame.len() as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::fs;

    #[test]
    fn sqlite_replays_the_new_generation_without_the_old_tail() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("live.db");
        let src_wal = dir.path().join("live.db-wal");
        let local = dir.path().join("local.db");
        let dst_wal = dir.path().join("local.db-wal");
        let writer = Connection::open(&source).unwrap();
        writer
            .execute_batch(
                "PRAGMA page_size=1024;
             PRAGMA journal_mode=WAL;
             PRAGMA wal_autocheckpoint=0;
             CREATE TABLE movies(title TEXT);
             INSERT INTO movies VALUES ('Old title');
             CREATE TABLE artwork(image BLOB);
             INSERT INTO artwork VALUES (zeroblob(1048576));
             PRAGMA wal_checkpoint(RESTART);
             UPDATE movies SET title='New title';",
            )
            .unwrap();
        fs::copy(&source, &local).unwrap();
        let wal = fs::read(&src_wal).unwrap();
        let mut budget = BUFFER_SIZE as u64 + 512;
        let bytes = capture(
            &src_wal,
            &dst_wal,
            &wal[..HEADER_SIZE],
            wal.len() as u64,
            &mut budget,
        )
        .unwrap();
        assert!(bytes > 0 && bytes < BUFFER_SIZE as u64);
        assert_eq!(budget, 512);
        assert_eq!(fs::read(&dst_wal).unwrap(), wal[..bytes as usize]);
        let reader = Connection::open(&local).unwrap();
        let title: String = reader
            .query_row("SELECT title FROM movies", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "New title");
        // A retry shares the read budget, even though very little of the
        // prefetched data was ultimately committed.
        let error = capture(
            &src_wal,
            &dir.path().join("retry"),
            &wal[..HEADER_SIZE],
            wal.len() as u64,
            &mut budget,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(budget, 0);
    }

    #[test]
    fn ignores_new_appends_and_discards_verified_uncommitted_frames() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("live.db-wal");
        let dst = dir.path().join("local.db-wal");
        let writer = Connection::open(dir.path().join("live.db")).unwrap();
        writer
            .execute_batch(
                "PRAGMA page_size=1024;
             PRAGMA journal_mode=WAL;
             PRAGMA wal_autocheckpoint=0;
             CREATE TABLE movies(data BLOB);",
            )
            .unwrap();
        let initial = fs::read(&src).unwrap();
        let header = &initial[..HEADER_SIZE];
        let frame_size = (FRAME_HEADER_SIZE + 1024) as u64;
        writer
            .execute("INSERT INTO movies VALUES(zeroblob(65536))", [])
            .unwrap();
        let prefix = initial.len() as u64 + frame_size;
        let mut budget = u64::MAX;
        assert_eq!(
            capture(&src, &dst, header, prefix, &mut budget).unwrap(),
            initial.len() as u64
        );
        assert_eq!(fs::read(&dst).unwrap(), initial);
        let first = HEADER_SIZE as u64 + frame_size;
        assert_eq!(capture(&src, &dst, header, first, &mut budget).unwrap(), 0);
        assert_eq!(fs::metadata(&dst).unwrap().len(), 0);
        let err = capture(&src, &dst, header, first - 1, &mut budget).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn accepts_big_endian_checksums_and_rejects_damaged_or_changed_wals() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("input");
        let dst = dir.path().join("output");
        // One committed 512-byte page of zeros, with big-endian input words.
        let words: [u32; 14] = [
            0x377f_0683,
            3_007_000,
            512,
            0,
            123,
            456,
            0x1604_cb52,
            0xbcdd_a6d3,
            1,
            1,
            123,
            456,
            0x33f8_eab0,
            0x205f_63f2,
        ];
        let mut bytes: Vec<_> = words.into_iter().flat_map(u32::to_be_bytes).collect();
        bytes.resize(bytes.len() + 512, 0);
        let size = bytes.len() as u64;
        let mut budget = u64::MAX;
        fs::write(&src, &bytes).unwrap();
        assert_eq!(
            capture(&src, &dst, &bytes[..HEADER_SIZE], size, &mut budget).unwrap(),
            size
        );
        assert!(capture(&src, &dst, &[0; HEADER_SIZE], size, &mut budget).is_err());
        for at in [0, 4, 8, 24, 35, 56] {
            let mut damaged = bytes.clone();
            damaged[at] ^= 1;
            fs::write(&src, &damaged).unwrap();
            assert!(capture(&src, &dst, &damaged[..HEADER_SIZE], size, &mut budget).is_err());
        }
    }
}
