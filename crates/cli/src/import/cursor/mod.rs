//! Durable import cursor: strict schema plus a private, locked directory.

mod dir;
mod schema;

pub use dir::CursorDir;
pub use schema::Cursor;

pub const SCHEMA: &str = "qoredb.import-cursor/v1";
pub const CURSOR_FILE: &str = "cursor.json";
pub const LOCK_FILE: &str = "lock";
pub const TEMP_FILE: &str = ".cursor.json.tmp";
pub const SPOOL_PREFIX: &str = "qoredb-import-spool-";
pub(crate) const MAX_CURSOR_BYTES: u64 = 64 * 1024;
