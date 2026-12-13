//! The organization's SQLite database.
//!
//! On ICP the database file lives in its own stable-memory region (ic-wasi-polyfill
//! mounts it as a file), so it survives upgrades without being copied. Native builds
//! use an in-memory database so the same code is unit-tested on a laptop.
//!
//! Stable memory layout (ic-stable-structures memory manager): ids 101 to 118 hold the
//! polyfill's file system and id 120 holds the database file. Ids 0 to 100 are free
//! for other stable structures.

pub use bos_core::rusqlite;

use rusqlite::Connection;

/// SQLite page cache in KiB (negative `cache_size` means KiB). Bounded so a large
/// database never pushes the heap toward its limit (pre-production review S5):
/// 64 MiB, well under the 512 MiB staging and 3 GiB production heap limits.
pub const PAGE_CACHE_KIB: i64 = 64 * 1024;

#[cfg(target_arch = "wasm32")]
mod icp {
    use super::{Connection, PAGE_CACHE_KIB};
    use ic_stable_structures::memory_manager::{MemoryId, MemoryManager};
    use ic_stable_structures::DefaultMemoryImpl;
    use std::cell::RefCell;

    /// Memory ids for the polyfill's file system.
    const FS_MEMORY_RANGE: std::ops::Range<u8> = 101..119;
    /// Memory id dedicated to the database file.
    const DB_MEMORY_ID: u8 = 120;
    const DB_FILE: &str = "db/main.db";

    thread_local! {
        static MEMORY_MANAGER: RefCell<Option<MemoryManager<DefaultMemoryImpl>>> =
            const { RefCell::new(None) };
        static CONN: RefCell<Option<Connection>> = const { RefCell::new(None) };
    }

    fn open() -> Connection {
        MEMORY_MANAGER.with_borrow_mut(|mm| {
            let m = mm.get_or_insert_with(|| MemoryManager::init(DefaultMemoryImpl::default()));
            // Fixed seed: SQLite asks the file system for randomness only for temporary
            // names, and temp storage is kept in memory below.
            ic_wasi_polyfill::init_with_memory_manager(&[0u8; 32], &[], m, FS_MEMORY_RANGE);
            let _ = std::fs::create_dir_all("db");
            // A lock left by the connection before an upgrade is stale: this canister
            // is the only process that ever opens the file.
            let _ = std::fs::remove_dir_all(format!("{DB_FILE}.lock"));
            ic_wasi_polyfill::unmount_memory_file(DB_FILE);
            let rc = ic_wasi_polyfill::mount_memory_file(
                DB_FILE,
                Box::new(m.get(MemoryId::new(DB_MEMORY_ID))),
                ic_wasi_polyfill::MountedFileSizePolicy::MemoryPages,
            );
            assert!(rc == 0, "mounting the database file failed ({rc})");
        });
        let conn = Connection::open(DB_FILE).expect("open database");
        // Every ICP message is atomic and traps roll back stable memory, so SQLite
        // needs no fsync, file locks or temp files. The page cache stays bounded.
        conn.execute_batch(&format!(
            "PRAGMA journal_mode = PERSIST;
             PRAGMA synchronous = OFF;
             PRAGMA locking_mode = EXCLUSIVE;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -{PAGE_CACHE_KIB};
             PRAGMA foreign_keys = ON;"
        ))
        .expect("set database pragmas");
        conn
    }

    pub fn with_conn<R>(f: impl FnOnce(&mut Connection) -> R) -> R {
        CONN.with_borrow_mut(|c| f(c.get_or_insert_with(open)))
    }
}

/// Runs `f` with the canister's database connection.
#[cfg(target_arch = "wasm32")]
pub fn with_conn<R>(f: impl FnOnce(&mut Connection) -> R) -> R {
    icp::with_conn(f)
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static NATIVE: std::cell::RefCell<Connection> =
        std::cell::RefCell::new(Connection::open_in_memory().expect("open in-memory database"));
}

/// Runs `f` with the canister's database connection.
#[cfg(not(target_arch = "wasm32"))]
pub fn with_conn<R>(f: impl FnOnce(&mut Connection) -> R) -> R {
    NATIVE.with(|c| f(&mut c.borrow_mut()))
}

/// Opens the database with its settings. Called first in `init` and `post_upgrade`.
pub fn configure() {
    with_conn(|c| {
        c.execute_batch(&format!(
            "PRAGMA cache_size = -{PAGE_CACHE_KIB}; PRAGMA foreign_keys = ON;"
        ))
        .expect("set database pragmas")
    });
}

/// Creates the bookkeeping table for the storage layer itself. Business tables
/// arrive with the schema migrations (issue #66).
pub fn ensure_meta(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS storage_meta (
             key   TEXT PRIMARY KEY NOT NULL,
             value INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO storage_meta (key, value) VALUES ('upgrades', 0);",
    )
}

/// Counts an upgrade, so tests can prove the database survived it.
pub fn record_upgrade(conn: &Connection) -> rusqlite::Result<()> {
    ensure_meta(conn)?;
    conn.execute(
        "UPDATE storage_meta SET value = value + 1 WHERE key = 'upgrades'",
        [],
    )?;
    Ok(())
}

/// Facts about the database for the health report.
pub fn storage_info(conn: &Connection) -> rusqlite::Result<(String, u64)> {
    let version: String = conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
    // An error here (table missing) means storage was never initialized; report it
    // as unavailable rather than as zero upgrades.
    let upgrades: i64 = conn.query_row(
        "SELECT value FROM storage_meta WHERE key = 'upgrades'",
        [],
        |r| r.get(0),
    )?;
    Ok((version, upgrades.max(0) as u64))
}

/// Applies schema migrations as the system actor. Traps on failure, so a bad
/// upgrade is rolled back by ICP.
pub fn migrate(now_ns: u64) {
    with_conn(|c| bos_core::migrate::run(c, &bos_core::Ctx::system(now_ns)))
        .unwrap_or_else(|e| panic!("schema migration failed: {e}"));
}

/// Where the export snapshot lives (#73): a second file in the canister's file
/// system on ICP, a temp file in native tests.
fn snapshot_path() -> std::path::PathBuf {
    #[cfg(target_arch = "wasm32")]
    {
        std::path::PathBuf::from("db/export.db")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::temp_dir().join(format!(
            "bos-export-{}-{:?}.db",
            std::process::id(),
            std::thread::current().id()
        ))
    }
}

/// Copies the database to the export snapshot (one consistent copy, outside
/// any transaction) and returns its size in bytes.
pub fn take_snapshot() -> Result<u64, String> {
    drop_snapshot();
    let path = snapshot_path();
    let p = path.to_str().ok_or("snapshot path")?.to_string();
    with_conn(|c| c.execute("VACUUM INTO ?1", [&p]).map_err(|e| e.to_string()))?;
    // Service keys never leave in an export (#194).
    with_conn(|c| {
        c.execute("ATTACH ?1 AS snap", [&p])
            .map_err(|e| e.to_string())?;
        let scrubbed = bos_core::backup::scrub(c, "snap").map_err(|e| e.to_string());
        let detached = c.execute_batch("DETACH snap").map_err(|e| e.to_string());
        scrubbed.and(detached)
    })
    .inspect_err(|_| drop_snapshot())?;
    std::fs::metadata(&path)
        .map(|m| m.len())
        .map_err(|e| e.to_string())
}

/// Reads `len` bytes of the snapshot from `offset`.
pub fn read_snapshot(offset: u64, len: u64) -> Result<Vec<u8>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(snapshot_path()).map_err(|e| e.to_string())?;
    f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

/// Deletes the export snapshot, if any.
pub fn drop_snapshot() {
    let _ = std::fs::remove_file(snapshot_path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_are_counted() {
        let c = Connection::open_in_memory().unwrap();
        ensure_meta(&c).unwrap();
        assert_eq!(storage_info(&c).unwrap().1, 0);
        record_upgrade(&c).unwrap();
        record_upgrade(&c).unwrap();
        let (version, upgrades) = storage_info(&c).unwrap();
        assert_eq!(upgrades, 2);
        assert!(version.starts_with('3'));
    }

    #[test]
    fn page_cache_is_bounded() {
        configure();
        let size: i64 = with_conn(|c| c.query_row("PRAGMA cache_size", [], |r| r.get(0)).unwrap());
        assert_eq!(size, -PAGE_CACHE_KIB);
    }
}
