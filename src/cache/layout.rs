use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// Validates that a cache tool directory name is a safe, single path component.
pub fn validate_cache_tool_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(format!(
            "Invalid tool name '{}': must be a single non-empty directory name without path separators",
            name
        ));
    }
    let components: Vec<Component<'_>> = Path::new(name).components().collect();
    if components.len() != 1 || components[0] != Component::Normal(OsStr::new(name)) {
        return Err(format!(
            "Invalid tool name '{}': must be a normal path segment",
            name
        ));
    }
    Ok(())
}

/// Returns `<base_cache_dir>/tools/<cache_tool_name>`.
pub fn tool_cache_root(base_cache_dir: &Path, cache_tool_name: &str) -> PathBuf {
    base_cache_dir.join("tools").join(cache_tool_name)
}

/// Returns `<base_cache_dir>/tools/<cache_tool_name>/<digest_algorithm>:<digest_value>`.
pub fn tool_cache_dir(
    base_cache_dir: &Path,
    cache_tool_name: &str,
    digest_algorithm: &str,
    digest_value: &str,
) -> PathBuf {
    tool_cache_root(base_cache_dir, cache_tool_name)
        .join(format!("{}:{}", digest_algorithm, digest_value))
}

/// Returns `<base_cache_dir>/tools/<cache_tool_name>/<digest_algorithm>:<digest_value>.url`.
pub fn tool_url_file(
    base_cache_dir: &Path,
    cache_tool_name: &str,
    digest_algorithm: &str,
    digest_value: &str,
) -> PathBuf {
    tool_cache_root(base_cache_dir, cache_tool_name)
        .join(format!("{}:{}.url", digest_algorithm, digest_value))
}

/// Refreshes the modification time (`mtime`) of a cached tool's `.url` file to the current time
/// without altering its contents.
pub fn refresh_url_mtime(url_file: &Path) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(url_file)?;
    file.set_modified(SystemTime::now())
}
