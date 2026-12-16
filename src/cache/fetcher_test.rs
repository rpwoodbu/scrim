use fetcher::{cached_binary_path, fetch_tool, fetch_tool_with_status, tool_cache_dir, tool_url_file};
use std::fs;
use std::path::{Path, PathBuf};
use sha2::{Digest, Sha256, Sha512};
use tempfile::tempdir;

fn sha256_bytes(bytes: &[u8]) -> String {
    hashing::encode_hex(&Sha256::digest(bytes))
}

fn sha256_file(path: &Path) -> String {
    sha256_bytes(&fs::read(path).unwrap())
}

fn sha512_file(path: &Path) -> String {
    hashing::encode_hex(&Sha512::digest(fs::read(path).unwrap()))
}

#[test]
fn test_tool_cache_dir() {
    let base = Path::new("/home/user/.cache/scrim");
    assert_eq!(
        tool_cache_dir(base, "go", "sha256", "abc12345"),
        PathBuf::from("/home/user/.cache/scrim/tools/go/sha256:abc12345")
    );
    assert_eq!(
        tool_cache_dir(base, "node", "sha512", "def67890"),
        PathBuf::from("/home/user/.cache/scrim/tools/node/sha512:def67890")
    );
}

#[test]
fn test_cached_binary_path_archive_and_binary() {
    let dir = Path::new("/cache");
    // Non-archive
    let p1 = cached_binary_path("mytool", "mytool", "https://example.com/bin", "sha256", "1234", None, dir).unwrap();
    assert_eq!(p1, PathBuf::from("/cache/tools/mytool/sha256:1234/mytool"));

    // Archive with custom path
    let p2 = cached_binary_path("mytool", "mytool", "https://example.com/bin.tar.gz", "sha256", "1234", Some("sub/bin"), dir).unwrap();
    assert_eq!(p2, PathBuf::from("/cache/tools/mytool/sha256:1234/sub/bin"));

    // Archive with default path
    let p3 = cached_binary_path("mytool", "mytool", "https://example.com/bin.tar.gz", "sha256", "1234", None, dir).unwrap();
    assert_eq!(p3, PathBuf::from("/cache/tools/mytool/sha256:1234/mytool"));

    // AppImage default path
    let p4 = cached_binary_path("mytool", "mytool", "https://example.com/pkg.AppImage", "sha256", "1234", None, dir).unwrap();
    assert_eq!(p4, PathBuf::from("/cache/tools/mytool/sha256:1234/AppRun"));

    // Templated tool uses template cache directory
    let p5 = cached_binary_path("gofmt", "go", "https://example.com/go.tar.gz", "sha256", "1234", Some("go/bin/gofmt"), dir).unwrap();
    assert_eq!(p5, PathBuf::from("/cache/tools/go/sha256:1234/go/bin/gofmt"));

    // Invalid archive paths
    assert!(cached_binary_path("mytool", "mytool", "https://example.com/bin.tar.gz", "sha256", "1234", Some("/abs/path"), dir).is_err());
    assert!(cached_binary_path("mytool", "mytool", "https://example.com/bin.tar.gz", "sha256", "1234", Some("sub/../bad"), dir).is_err());
    // Invalid cache_tool_name
    assert!(cached_binary_path("mytool", "", "https://example.com/bin", "sha256", "1234", None, dir).is_err());
    assert!(cached_binary_path("mytool", "..", "https://example.com/bin", "sha256", "1234", None, dir).is_err());
    assert!(cached_binary_path("mytool", "a/b", "https://example.com/bin", "sha256", "1234", None, dir).is_err());
}

#[test]
fn test_fetch_tool_success() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("mock_src");
    fs::write(&mock_src, "echo 'hello'").unwrap();

    let sha256 = sha256_file(&mock_src);

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let file_url = format!("file://{}", mock_src.to_str().unwrap());
    let result = fetch_tool("my_test_tool", "my_test_tool", &file_url, "sha256", &sha256, None, &base_cache);

    assert!(result.is_ok());
    let target_path = result.unwrap();
    assert!(target_path.exists());
    assert!(target_path.to_str().unwrap().contains("fake_home/.cache/scrim/tools/my_test_tool/"));
    assert!(target_path.to_str().unwrap().ends_with("my_test_tool"));

    let url_file = tool_url_file(&base_cache, "my_test_tool", "sha256", &sha256);
    assert!(url_file.exists());
    assert_eq!(fs::read_to_string(&url_file).unwrap().trim(), file_url.trim());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::metadata(&target_path).unwrap();
        let mode = metadata.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "File is not executable!");
    }
}

#[test]
fn test_fetch_tool_sha_mismatch() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("mock_src");
    fs::write(&mock_src, "echo 'hello'").unwrap();

    let actual_sha256 = sha256_file(&mock_src);

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let file_url = format!("file://{}", mock_src.to_str().unwrap());
    let result = fetch_tool("my_test_tool", "my_test_tool", &file_url, "sha256", "incorrect_sha_hash", None, &base_cache);

    assert!(result.is_err());
    let err_msg = result.err().unwrap().to_string();
    assert!(err_msg.contains("SHA256 verification failed for my_test_tool."));
    assert!(err_msg.contains("Expected: incorrect_sha_hash"));
    assert!(err_msg.contains(&format!("Actual:   {}", actual_sha256)));
}

#[test]
fn test_fetch_tool_sha512_success_and_mismatch() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("mock_src_sha512");
    fs::write(&mock_src, "echo 'hello sha512'").unwrap();

    let sha512 = sha512_file(&mock_src);

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let file_url = format!("file://{}", mock_src.to_str().unwrap());
    let result = fetch_tool("my_sha512_tool", "my_sha512_tool", &file_url, "sha512", &sha512, None, &base_cache);

    assert!(result.is_ok());
    let target_path = result.unwrap();
    assert!(target_path.exists());
    assert!(target_path.to_str().unwrap().contains("fake_home/.cache/scrim/tools/my_sha512_tool/"));

    let url_file = tool_url_file(&base_cache, "my_sha512_tool", "sha512", &sha512);
    assert!(url_file.exists());
    assert_eq!(fs::read_to_string(&url_file).unwrap().trim(), file_url.trim());

    // Now test mismatch with sha512
    let result_bad = fetch_tool("my_sha512_tool", "my_sha512_tool", &file_url, "sha512", "bad_hash", None, &base_cache);
    assert!(result_bad.is_err());
    let err_msg = result_bad.err().unwrap().to_string();
    assert!(err_msg.contains("SHA512 verification failed for my_sha512_tool."));
    assert!(err_msg.contains("Expected: bad_hash"));
    assert!(err_msg.contains(&format!("Actual:   {}", sha512)));
}

#[test]
fn test_fetch_tool_download_failure() {
    let temp = tempdir().unwrap();
    let fake_home = temp.path().join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let file_url = "file:///tmp/this_file_does_not_exist_scrim_test_12345";
    let result = fetch_tool("my_test_tool", "my_test_tool", file_url, "sha256", "any_sha256", None, &base_cache);

    assert!(result.is_err());
    let err_msg = result.err().unwrap().to_string();
    assert!(err_msg.contains("Failed to download tool"));
    assert!(err_msg.contains("does not exist"));
}

#[test]
fn test_fetch_tool_http_404_failure() {
    let temp = tempdir().unwrap();
    let fake_home = temp.path().join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            use std::io::{Read, Write};
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found";
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let url = format!("http://127.0.0.1:{}/not_found", port);
    let result = fetch_tool("my_test_tool", "my_test_tool", &url, "sha256", "any_sha256", None, &base_cache);

    assert!(result.is_err());
    let err_msg = result.err().unwrap().to_string();
    assert!(err_msg.contains("404"), "Expected HTTP 404 error, got: {}", err_msg);
}

#[test]
fn test_fetch_tool_network_error() {
    let temp = tempdir().unwrap();
    let fake_home = temp.path().join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let url = "http://127.0.0.1:1";
    let result = fetch_tool("my_test_tool", "my_test_tool", url, "sha256", "any_sha256", None, &base_cache);

    assert!(result.is_err());
    let err_msg = result.err().unwrap().to_string();
    assert!(err_msg.contains("Failed to download tool:"), "Got: {}", err_msg);
    assert!(!err_msg.ends_with("Failed to download tool"), "Underlying error was swallowed");
}

#[test]
fn test_fetch_tool_tar_gz_success() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src_dir = temp_path.join("mock_src_dir");
    fs::create_dir_all(mock_src_dir.join("bin")).unwrap();
    fs::write(mock_src_dir.join("bin").join("mytool"), "echo 'hello archive'").unwrap();
    
    let tar_gz_path = temp_path.join("mytool.tar.gz");
    let tar_gz = fs::File::create(&tar_gz_path).unwrap();
    let enc = flate2::write::GzEncoder::new(tar_gz, flate2::Compression::default());
    let mut builder = tar::Builder::new(enc);
    builder.append_dir_all(".", &mock_src_dir).unwrap();
    builder.into_inner().unwrap().finish().unwrap();

    let sha256 = sha256_file(&tar_gz_path);

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let file_url = format!("file://{}", tar_gz_path.to_str().unwrap());
    let result = fetch_tool("my_test_tool", "my_test_tool", &file_url, "sha256", &sha256, Some("bin/mytool"), &base_cache);

    assert!(result.is_ok());
    let target_path = result.unwrap();
    assert!(target_path.exists());
    assert!(target_path.to_str().unwrap().contains("fake_home/.cache/scrim/tools/my_test_tool/"));
    assert!(target_path.to_str().unwrap().ends_with("bin/mytool"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::metadata(&target_path).unwrap();
        let mode = metadata.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "File is not executable!");
    }
}

#[test]
fn test_fetch_tool_archive_path_validation() {
    let temp = tempdir().unwrap();
    let fake_home = temp.path().join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let url = "https://example.com/tool.tar.gz";

    // Test absolute path
    let res_absolute = fetch_tool("my_tool", "my_tool", url, "sha256", "any_sha", Some("/absolute/path"), &base_cache);
    assert!(res_absolute.is_err());
    assert!(res_absolute.err().unwrap().to_string().contains("must be a relative path"));

    // Test '..' traversal
    let res_traversal = fetch_tool("my_tool", "my_tool", url, "sha256", "any_sha", Some("bin/../secret"), &base_cache);
    assert!(res_traversal.is_err());
    assert!(res_traversal.err().unwrap().to_string().contains("without '..'"));
}

#[test]
fn test_fetch_tool_http_streaming_success() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let content = b"echo 'hello from http server'";
    let sha256 = sha256_bytes(content);

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            use std::io::{Read, Write};
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                content.len(),
                std::str::from_utf8(content).unwrap()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let url = format!("http://127.0.0.1:{}/binary", port);
    let result = fetch_tool("http_tool", "http_tool", &url, "sha256", &sha256, None, &base_cache);

    assert!(result.is_ok());
    let target_path = result.unwrap();
    assert!(target_path.exists());
    assert_eq!(fs::read(&target_path).unwrap(), content);
}

#[test]
fn test_fetch_tool_http_ipv6_streaming_success() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let content = b"echo 'hello from ipv6 http server'";
    let sha256 = sha256_bytes(content);

    let listener = match std::net::TcpListener::bind("[::1]:0") {
        Ok(l) => l,
        Err(_) => return, // Gracefully skip if IPv6 loopback is unavailable in environment
    };
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            use std::io::{Read, Write};
            let mut buf = [0; 1024];
            let _ = stream.read(&mut buf);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                content.len(),
                std::str::from_utf8(content).unwrap()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let url = format!("http://[::1]:{}/binary", port);
    let result = fetch_tool("http_tool_ipv6", "http_tool_ipv6", &url, "sha256", &sha256, None, &base_cache);

    assert!(result.is_ok(), "Failed IPv6 fetch: {:?}", result.err());
    let target_path = result.unwrap();
    assert!(target_path.exists());
    assert_eq!(fs::read(&target_path).unwrap(), content);
}

#[test]
fn test_fetch_tool_http_ipv6_network_error() {
    let temp = tempdir().unwrap();
    let fake_home = temp.path().join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    // Port 1 on IPv6 loopback is not listening
    let url = "http://[::1]:1";
    let result = fetch_tool("ipv6_error_tool", "ipv6_error_tool", url, "sha256", "any_sha256", None, &base_cache);

    assert!(result.is_err());
    let err_msg = result.err().unwrap().to_string();
    assert!(err_msg.contains("Failed to download tool:"), "Got: {}", err_msg);
}

#[test]
fn test_fetch_tool_existing_cache_fast_path() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let sha256 = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";
    let cache_dir = tool_cache_dir(&base_cache, "cached_tool", "sha256", sha256);
    fs::create_dir_all(&cache_dir).unwrap();
    let cached_bin = cache_dir.join("cached_tool");
    fs::write(&cached_bin, b"already cached").unwrap();

    let url_file = tool_url_file(&base_cache, "cached_tool", "sha256", sha256);
    fs::write(&url_file, "http://invalid.invalid/never_called\n").unwrap();

    let result = fetch_tool("cached_tool", "cached_tool", "http://invalid.invalid/never_called", "sha256", sha256, None, &base_cache);

    assert!(result.is_ok());
    assert_eq!(result.unwrap(), cached_bin);
}

#[test]
fn test_fetch_tool_existing_cache_missing_url_file_downloads() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let sha256 = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";
    let cache_dir = tool_cache_dir(&base_cache, "cached_tool", "sha256", sha256);
    fs::create_dir_all(&cache_dir).unwrap();
    let cached_bin = cache_dir.join("cached_tool");
    fs::write(&cached_bin, b"already cached").unwrap();

    // Without <sha256>.url, fetch_tool must not return the cached binary and must attempt download
    let result = fetch_tool("cached_tool", "cached_tool", "http://invalid.invalid/never_called", "sha256", sha256, None, &base_cache);

    assert!(result.is_err());
    assert!(result.err().unwrap().to_string().contains("Failed to download tool"));
}

#[test]
fn test_fetch_tool_existing_cache_mismatched_url_downloads() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let sha256 = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";
    let cache_dir = tool_cache_dir(&base_cache, "cached_tool", "sha256", sha256);
    fs::create_dir_all(&cache_dir).unwrap();
    let cached_bin = cache_dir.join("cached_tool");
    fs::write(&cached_bin, b"already cached").unwrap();

    let url_file = tool_url_file(&base_cache, "cached_tool", "sha256", sha256);
    fs::write(&url_file, "http://previously.downloaded/tool\n").unwrap();

    // With mismatched URL in <sha256>.url, fetch_tool must not use cache and must attempt download
    let result = fetch_tool("cached_tool", "cached_tool", "http://invalid.invalid/never_called", "sha256", sha256, None, &base_cache);

    assert!(result.is_err());
    assert!(result.err().unwrap().to_string().contains("Failed to download tool"));
}

#[test]
fn test_fetch_tool_url_updated_hash_mismatch_facilitates_update() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    // 1. Initial cached version (v1)
    let old_src = temp_path.join("v1_tool");
    fs::write(&old_src, b"version 1 binary").unwrap();
    let old_sha256 = sha256_bytes(b"version 1 binary");
    let old_url = format!("file://{}", old_src.to_str().unwrap());

    let res_v1 = fetch_tool("my_tool", "my_tool", &old_url, "sha256", &old_sha256, None, &base_cache);
    assert!(res_v1.is_ok());

    // 2. User updates URL to v2 but leaves sha256 as old_sha256
    let new_src = temp_path.join("v2_tool");
    fs::write(&new_src, b"version 2 binary with different content").unwrap();
    let new_sha256 = sha256_bytes(b"version 2 binary with different content");
    let new_url = format!("file://{}", new_src.to_str().unwrap());

    let res_v2 = fetch_tool("my_tool", "my_tool", &new_url, "sha256", &old_sha256, None, &base_cache);
    assert!(res_v2.is_err());
    let err_msg = res_v2.err().unwrap().to_string();
    assert!(err_msg.contains("SHA256 verification failed for my_tool."));
    assert!(err_msg.contains(&format!("Expected: {}", old_sha256)));
    assert!(err_msg.contains(&format!("Actual:   {}", new_sha256)));
}

#[test]
fn test_fetch_tool_multiple_urls_for_same_hash() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");

    let content = b"identical tool payload";
    let sha256 = sha256_bytes(content);

    let src1 = temp_path.join("src1");
    fs::write(&src1, content).unwrap();
    let url1 = format!("file://{}", src1.to_str().unwrap());

    let src2 = temp_path.join("src2");
    fs::write(&src2, content).unwrap();
    let url2 = format!("file://{}", src2.to_str().unwrap());

    // Fetch from url1
    let res1 = fetch_tool("multi_tool", "multi_tool", &url1, "sha256", &sha256, None, &base_cache);
    assert!(res1.is_ok());

    let url_file = tool_url_file(&base_cache, "multi_tool", "sha256", &sha256);
    assert!(url_file.exists());
    let file_content = fs::read_to_string(&url_file).unwrap();
    assert!(file_content.contains(&url1));

    // Fetch from url2 (mirror)
    let res2 = fetch_tool("multi_tool", "multi_tool", &url2, "sha256", &sha256, None, &base_cache);
    assert!(res2.is_ok());

    let updated_content = fs::read_to_string(&url_file).unwrap();
    assert!(updated_content.contains(&url1));
    assert!(updated_content.contains(&url2));

    // Now remove src1 and src2 from disk to guarantee both URLs hit the cache without downloading
    fs::remove_file(&src1).unwrap();
    fs::remove_file(&src2).unwrap();

    assert!(fetch_tool("multi_tool", "multi_tool", &url1, "sha256", &sha256, None, &base_cache).is_ok());
    assert!(fetch_tool("multi_tool", "multi_tool", &url2, "sha256", &sha256, None, &base_cache).is_ok());
}

#[test]
fn test_fetch_tool_template_shares_cache_dir_without_redownload() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src_dir = temp_path.join("go_archive_src");
    fs::create_dir_all(mock_src_dir.join("go/bin")).unwrap();
    fs::write(mock_src_dir.join("go/bin/go"), "go binary").unwrap();
    fs::write(mock_src_dir.join("go/bin/gofmt"), "gofmt binary").unwrap();

    let tar_gz_path = temp_path.join("go.tar.gz");
    let tar_gz = fs::File::create(&tar_gz_path).unwrap();
    let enc = flate2::write::GzEncoder::new(tar_gz, flate2::Compression::default());
    let mut builder = tar::Builder::new(enc);
    builder.append_dir_all(".", &mock_src_dir).unwrap();
    builder.into_inner().unwrap().finish().unwrap();

    let sha256 = sha256_file(&tar_gz_path);

    let fake_home = temp_path.join("fake_home");
    let base_cache = fake_home.join(".cache/scrim");
    let file_url = format!("file://{}", tar_gz_path.to_str().unwrap());

    let go_bin = fetch_tool("go", "go", &file_url, "sha256", &sha256, Some("go/bin/go"), &base_cache).unwrap();
    assert_eq!(go_bin, tool_cache_dir(&base_cache, "go", "sha256", &sha256).join("go/bin/go"));

    // Remove the source archive so gofmt must hit the cached go directory without downloading.
    fs::remove_file(&tar_gz_path).unwrap();

    let gofmt_bin = fetch_tool("gofmt", "go", &file_url, "sha256", &sha256, Some("go/bin/gofmt"), &base_cache).unwrap();
    assert_eq!(gofmt_bin, tool_cache_dir(&base_cache, "go", "sha256", &sha256).join("go/bin/gofmt"));
    assert!(gofmt_bin.exists());
    assert!(!base_cache.join("tools/gofmt").exists());
}

#[test]
fn test_fetch_tool_distinct_tools_same_payload_use_separate_dirs() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("shared_payload");
    fs::write(&mock_src, "#!/bin/sh\necho ok\n").unwrap();
    let sha256 = sha256_file(&mock_src);
    let file_url = format!("file://{}", mock_src.to_str().unwrap());

    let base_cache = temp_path.join("fake_home/.cache/scrim");

    let path_a = fetch_tool("tool_a", "tool_a", &file_url, "sha256", &sha256, None, &base_cache).unwrap();
    let path_b = fetch_tool("tool_b", "tool_b", &file_url, "sha256", &sha256, None, &base_cache).unwrap();

    assert_eq!(path_a, tool_cache_dir(&base_cache, "tool_a", "sha256", &sha256).join("tool_a"));
    assert_eq!(path_b, tool_cache_dir(&base_cache, "tool_b", "sha256", &sha256).join("tool_b"));
    assert!(path_a.exists());
    assert!(path_b.exists());
    assert!(tool_url_file(&base_cache, "tool_a", "sha256", &sha256).exists());
    assert!(tool_url_file(&base_cache, "tool_b", "sha256", &sha256).exists());
}

#[test]
fn test_fetch_tool_invalid_cache_tool_name_rejected() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("fake_home/.cache/scrim");

    for bad_name in ["", ".", "..", "a/b", "foo/", "/abs", "a\\b", "foo\0bar"] {
        let res = fetch_tool("mytool", bad_name, "https://example.com/bin", "sha256", "abc", None, &base_cache);
        assert!(res.is_err(), "Expected error for invalid cache_tool_name {:?}", bad_name);

        // Even with a valid template cache_tool_name, an invalid tool_name must not escape cache_dir
        let res_tool = fetch_tool(bad_name, "go", "https://example.com/bin", "sha256", "abc", None, &base_cache);
        assert!(res_tool.is_err(), "Expected error for invalid tool_name {:?}", bad_name);

        let res_which = cached_binary_path(bad_name, "go", "https://example.com/bin", "sha256", "abc", None, &base_cache);
        assert!(res_which.is_err(), "Expected cached_binary_path error for invalid tool_name {:?}", bad_name);
    }
}

#[test]
fn test_fetch_tool_with_status_reports_fetched_then_cache_hit() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("status_src");
    fs::write(&mock_src, "#!/bin/sh\necho ok\n").unwrap();
    let sha256 = sha256_file(&mock_src);
    let file_url = format!("file://{}", mock_src.to_str().unwrap());
    let base_cache = temp_path.join("fake_home/.cache/scrim");

    let first = fetch_tool_with_status(
        "status_tool",
        "status_tool",
        &file_url,
        "sha256",
        &sha256,
        None,
        &base_cache,
        None,
    )
    .unwrap();
    assert!(first.fetched, "First fetch should report fetched = true");
    assert!(first.path.exists());

    // Remove source file so the second call proves cache hit without touching source
    fs::remove_file(&mock_src).unwrap();

    let second = fetch_tool_with_status(
        "status_tool",
        "status_tool",
        &file_url,
        "sha256",
        &sha256,
        None,
        &base_cache,
        None,
    )
    .unwrap();
    assert!(!second.fetched, "Cache hit should report fetched = false");
    assert_eq!(second.path, first.path);
}

#[test]
fn test_fetch_tool_with_status_refreshes_stale_url_mtime_when_url_present() {
    use std::time::{Duration, SystemTime};

    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let mock_src = temp_path.join("stale_url_src");
    fs::write(&mock_src, "#!/bin/sh\necho ok\n").unwrap();
    let sha256 = sha256_file(&mock_src);
    let file_url = format!("file://{}", mock_src.to_str().unwrap());
    let base_cache = temp_path.join("fake_home/.cache/scrim");

    let url_file = tool_url_file(&base_cache, "stale_tool", "sha256", &sha256);
    fs::create_dir_all(url_file.parent().unwrap()).unwrap();
    let url_content = format!("{}\n", file_url);
    fs::write(&url_file, &url_content).unwrap();

    let past = SystemTime::now() - Duration::from_secs(3600);
    fs::OpenOptions::new()
        .write(true)
        .open(&url_file)
        .unwrap()
        .set_modified(past)
        .unwrap();
    let backdated = fs::metadata(&url_file).unwrap().modified().unwrap();

    let outcome = fetch_tool_with_status(
        "stale_tool",
        "stale_tool",
        &file_url,
        "sha256",
        &sha256,
        None,
        &base_cache,
        None,
    )
    .unwrap();

    assert!(outcome.fetched);
    assert!(outcome.path.exists());
    assert_eq!(fs::read_to_string(&url_file).unwrap(), url_content);
    let refreshed = fs::metadata(&url_file).unwrap().modified().unwrap();
    assert!(
        refreshed > backdated,
        "Fresh fetch must advance pre-existing stale .url mtime"
    );
}

#[test]
fn test_fetch_tool_https_with_ssl_cert_file() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();

    let payload = b"#!/bin/sh\necho https_ok\n".to_vec();
    let payload_src = temp_path.join("payload");
    fs::write(&payload_src, &payload).unwrap();
    let sha256 = sha256_file(&payload_src);

    let (port, handle) = test_helpers::start_mock_https_server(payload, 2);
    let url = format!("https://127.0.0.1:{}/tool", port);
    let ca_cert_file = temp_path.join("ca.crt");
    fs::write(&ca_cert_file, test_helpers::TEST_CA_CERT_PEM).unwrap();
    let base_cache = temp_path.join("fake_home/.cache/scrim");

    let err = fetch_tool_with_status(
        "https_tool",
        "https_tool",
        &url,
        "sha256",
        &sha256,
        None,
        &base_cache,
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("UnknownIssuer")
            || (cfg!(target_os = "macos") && err.contains("invalid peer certificate")),
        "Expected TLS verification error without ssl_cert_file, got: {}",
        err
    );

    let outcome = fetch_tool_with_status(
        "https_tool",
        "https_tool",
        &url,
        "sha256",
        &sha256,
        None,
        &base_cache,
        Some(&ca_cert_file),
    )
    .unwrap();
    assert!(outcome.fetched);
    assert!(outcome.path.exists());

    let _ = handle.join();
}

#[test]
fn test_fetch_tool_https_invalid_ssl_cert_file() {
    let temp = tempdir().unwrap();
    let temp_path = temp.path();
    let base_cache = temp_path.join("fake_home/.cache/scrim");

    let missing_ca = temp_path.join("missing.crt");
    let err_missing = fetch_tool_with_status(
        "https_tool",
        "https_tool",
        "https://127.0.0.1:1/tool",
        "sha256",
        "0000",
        None,
        &base_cache,
        Some(&missing_ca),
    )
    .unwrap_err()
    .to_string();
    assert!(
        err_missing.contains("Failed to read SSL_CERT_FILE"),
        "Unexpected error for missing SSL_CERT_FILE: {}",
        err_missing
    );

    let empty_ca = temp_path.join("empty.crt");
    fs::write(&empty_ca, "not a pem certificate").unwrap();
    let err_empty = fetch_tool_with_status(
        "https_tool",
        "https_tool",
        "https://127.0.0.1:1/tool",
        "sha256",
        "0000",
        None,
        &base_cache,
        Some(&empty_ca),
    )
    .unwrap_err()
    .to_string();
    assert!(
        err_empty.contains("contains no PEM certificates"),
        "Unexpected error for empty SSL_CERT_FILE: {}",
        err_empty
    );

    let bad_pem_ca = temp_path.join("bad_pem.crt");
    fs::write(
        &bad_pem_ca,
        "-----BEGIN CERTIFICATE-----\n!!!invalid_base64!!!\n-----END CERTIFICATE-----\n",
    )
    .unwrap();
    let err_bad_pem = fetch_tool_with_status(
        "https_tool",
        "https_tool",
        "https://127.0.0.1:1/tool",
        "sha256",
        "0000",
        None,
        &base_cache,
        Some(&bad_pem_ca),
    )
    .unwrap_err()
    .to_string();
    assert!(
        err_bad_pem.contains("Failed to parse PEM certificate from SSL_CERT_FILE"),
        "Unexpected error for malformed PEM SSL_CERT_FILE: {}",
        err_bad_pem
    );
}
