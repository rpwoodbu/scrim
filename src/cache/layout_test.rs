use layout::{tool_cache_dir, tool_cache_root, tool_url_file, validate_cache_tool_name};
use std::path::{Path, PathBuf};

#[test]
fn test_validate_cache_tool_name() {
    assert!(validate_cache_tool_name("go").is_ok());
    assert!(validate_cache_tool_name("my-tool_1.2").is_ok());

    assert!(validate_cache_tool_name("").is_err());
    assert!(validate_cache_tool_name(".").is_err());
    assert!(validate_cache_tool_name("..").is_err());
    assert!(validate_cache_tool_name("a/b").is_err());
    assert!(validate_cache_tool_name("foo/").is_err());
    assert!(validate_cache_tool_name("/abs").is_err());
    assert!(validate_cache_tool_name("a\\b").is_err());
    assert!(validate_cache_tool_name("foo\0bar").is_err());
}

#[test]
fn test_tool_cache_paths() {
    let base = Path::new("/home/user/.cache/scrim");
    assert_eq!(
        tool_cache_root(base, "go"),
        PathBuf::from("/home/user/.cache/scrim/tools/go")
    );
    assert_eq!(
        tool_cache_dir(base, "go", "sha256", "abc12345"),
        PathBuf::from("/home/user/.cache/scrim/tools/go/sha256:abc12345")
    );
    assert_eq!(
        tool_cache_dir(base, "node", "sha512", "def67890"),
        PathBuf::from("/home/user/.cache/scrim/tools/node/sha512:def67890")
    );
    assert_eq!(
        tool_url_file(base, "go", "sha256", "abc12345"),
        PathBuf::from("/home/user/.cache/scrim/tools/go/sha256:abc12345.url")
    );
}
