use layout::{
    refresh_url_mtime, tool_cache_dir, tool_cache_root, tool_url_file, validate_cache_tool_name,
};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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

#[test]
fn test_refresh_url_mtime_updates_timestamp_without_modifying_content() {
    let dir = std::env::temp_dir().join(format!(
        "scrim_layout_test_mtime_{}_{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let url_file = dir.join("sha256:abc.url");
    let original_content = "https://example.com/tool.tar.gz\nhttps://mirror.example.com/tool.tar.gz\n";
    fs::write(&url_file, original_content).unwrap();

    let past = SystemTime::now() - Duration::from_secs(3600);
    OpenOptions::new()
        .write(true)
        .open(&url_file)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let old_mtime = fs::metadata(&url_file).unwrap().modified().unwrap();

    refresh_url_mtime(&url_file).unwrap();

    let new_mtime = fs::metadata(&url_file).unwrap().modified().unwrap();
    assert!(new_mtime > old_mtime, "Expected mtime to advance");
    assert_eq!(fs::read_to_string(&url_file).unwrap(), original_content);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_refresh_url_mtime_missing_and_readonly_files_return_err() {
    let dir = std::env::temp_dir().join(format!(
        "scrim_layout_test_err_{}_{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir_all(&dir).unwrap();

    let missing = dir.join("missing.url");
    assert!(refresh_url_mtime(&missing).is_err());
    assert!(!missing.exists(), "refresh_url_mtime must not create missing files");

    let readonly_file = dir.join("readonly.url");
    fs::write(&readonly_file, "https://example.com/tool\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&readonly_file).unwrap().permissions();
        perms.set_mode(0o444);
        let _ = fs::set_permissions(&readonly_file, perms);
        if OpenOptions::new().write(true).open(&readonly_file).is_err() {
            assert!(refresh_url_mtime(&readonly_file).is_err());
        }
        let mut rw_perms = fs::metadata(&readonly_file).unwrap().permissions();
        rw_perms.set_mode(0o644);
        let _ = fs::set_permissions(&readonly_file, rw_perms);
    }

    let _ = fs::remove_dir_all(&dir);
}
