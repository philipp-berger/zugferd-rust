//! Locate the schemas directory at runtime.
//!
//! Resolution order:
//!   1. `ZUGFERD_SCHEMAS_DIR` env var
//!   2. `<exe_dir>/schemas`
//!   3. `./assets/schemas`  (cwd — useful during `cargo test`)
//!   4. Walk up from cwd looking for `assets/schemas`

use crate::error::ValidationError;
use std::path::PathBuf;

/// Returns the path to the schemas root directory.
pub fn resolve_schemas_dir() -> Result<PathBuf, ValidationError> {
    // 1. Explicit override via environment variable.
    if let Ok(dir) = std::env::var("ZUGFERD_SCHEMAS_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Ok(p);
        }
    }

    // 2. Next to the executable (for installed / release binaries).
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let candidate = exe_dir.join("schemas");
            if candidate.is_dir() {
                return Ok(candidate);
            }
        }
    }

    // 3. `./assets/schemas` relative to the current working directory
    //    (the normal `cargo test` / development case).
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("assets").join("schemas");
        if candidate.is_dir() {
            return Ok(candidate);
        }

        // 4. Walk up the directory tree looking for `assets/schemas`.
        let mut dir = cwd.as_path().to_path_buf();
        loop {
            let candidate = dir.join("assets").join("schemas");
            if candidate.is_dir() {
                return Ok(candidate);
            }
            match dir.parent() {
                Some(p) => dir = p.to_path_buf(),
                None => break,
            }
        }
    }

    Err(ValidationError::SchemasDirNotFound)
}
