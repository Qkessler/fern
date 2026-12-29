//! Where the browser's copy of the data comes from. It lives in memory only for now.

use anyhow::Result;
use fern_core::Store;

pub fn open() -> Result<Store> {
    #[cfg(feature = "test-hooks")]
    if let Some(database) = crate::test_hooks::seed() {
        return Store::open_from_bytes(&database);
    }
    Store::open_in_memory()
}
