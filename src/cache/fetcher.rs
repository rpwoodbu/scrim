use std::path::{Path, PathBuf};
use std::fs::{self, File};
use std::io::{self, Write};
use archive::{ArchiveFormat, extract_and_prepare_archive, resolve_relative_bin_path};
use hashing::HashingWriter;
use ureq::Agent;
use ureq::tls::{Certificate, PemItem, RootCerts, TlsConfig, parse_pem};

fn cached_urls_contain(url_file: &Path, url: &str) -> bool {
    if let Ok(content) = fs::read_to_string(url_file) {
        content.lines().any(|line| line.trim() == url.trim())
    } else {
        false
    }
}

fn record_cached_url(url_file: &Path, url: &str) -> io::Result<()> {
    if cached_urls_contain(url_file, url) {
        let _ = refresh_url_mtime(url_file);
        return Ok(());
    }
    let needs_leading_newline = if let Ok(content) = fs::read_to_string(url_file) {
        !content.is_empty() && !content.ends_with('\n')
    } else {
        false
    };

    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(url_file)?;
    if needs_leading_newline {
        writeln!(file)?;
    }
    writeln!(file, "{}", url.trim())?;
    file.flush()?;
    Ok(())
}

pub use layout::{refresh_url_mtime, tool_cache_dir, tool_url_file};

pub fn cached_binary_path(
    tool_name: &str,
    cache_tool_name: &str,
    url: &str,
    digest_algorithm: &str,
    digest_value: &str,
    archive_path: Option<&str>,
    base_cache_dir: &Path,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    layout::validate_cache_tool_name(tool_name)?;
    layout::validate_cache_tool_name(cache_tool_name)?;
    let cache_dir = tool_cache_dir(base_cache_dir, cache_tool_name, digest_algorithm, digest_value);
    Ok(cache_dir.join(resolve_relative_bin_path(tool_name, url, archive_path)?))
}

/// Outcome of a `fetch_tool_with_status` call, indicating whether the binary was newly downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchOutcome {
    pub path: PathBuf,
    pub fetched: bool,
}

fn resolve_root_certs(ssl_cert_file: Option<&Path>) -> Result<RootCerts, Box<dyn std::error::Error>> {
    match ssl_cert_file {
        Some(path) => {
            let pem_bytes = fs::read(path).map_err(|e| {
                format!("Failed to read SSL_CERT_FILE '{}': {}", path.display(), e)
            })?;
            let mut certs: Vec<Certificate<'static>> = Vec::new();
            for item in parse_pem(&pem_bytes) {
                if let PemItem::Certificate(cert) = item.map_err(|e| {
                    format!(
                        "Failed to parse PEM certificate from SSL_CERT_FILE '{}': {}",
                        path.display(),
                        e
                    )
                })? {
                    certs.push(cert);
                }
            }
            if certs.is_empty() {
                return Err(format!(
                    "SSL_CERT_FILE '{}' contains no PEM certificates",
                    path.display()
                )
                .into());
            }
            Ok(RootCerts::new_with_certs(&certs))
        }
        None => Ok(RootCerts::PlatformVerifier),
    }
}

/// Ensures the requested tool is cached, returning its path and whether a network/file fetch occurred.
pub fn fetch_tool_with_status(
    tool_name: &str,
    cache_tool_name: &str,
    url: &str,
    digest_algorithm: &str,
    digest_value: &str,
    archive_path: Option<&str>,
    base_cache_dir: &Path,
    ssl_cert_file: Option<&Path>,
) -> Result<FetchOutcome, Box<dyn std::error::Error>> {
    layout::validate_cache_tool_name(tool_name)?;
    layout::validate_cache_tool_name(cache_tool_name)?;
    let tool_dir = layout::tool_cache_root(base_cache_dir, cache_tool_name);
    let cache_dir = tool_cache_dir(base_cache_dir, cache_tool_name, digest_algorithm, digest_value);
    let url_file = tool_url_file(base_cache_dir, cache_tool_name, digest_algorithm, digest_value);

    let rel_bin_path = resolve_relative_bin_path(tool_name, url, archive_path)?;
    let target_path = cache_dir.join(&rel_bin_path);

    if target_path.exists() && cached_urls_contain(&url_file, url) {
        return Ok(FetchOutcome {
            path: target_path,
            fetched: false,
        });
    }

    let archive_format = ArchiveFormat::from_url(url);

    fs::create_dir_all(&tool_dir)?;

    // Download to a temporary file in the tool's cache directory
    let mut temp_file = tempfile::NamedTempFile::new_in(&tool_dir)?;
    let mut hw = HashingWriter::new(&mut temp_file, digest_algorithm)?;

    if let Some(local_path) = url.strip_prefix("file://") {
        let local_path = local_path.split('?').next().unwrap_or(local_path);
        if !Path::new(local_path).exists() {
            return Err(format!("Failed to download tool: local file {} does not exist", local_path).into());
        }
        let mut file = File::open(local_path)?;
        io::copy(&mut file, &mut hw)?;
    } else {
        let root_certs = resolve_root_certs(ssl_cert_file)?;
        logger::scrim_progress!("Downloading {}...", tool_name);
        let agent: Agent = Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .root_certs(root_certs)
                    .build(),
            )
            .build()
            .into();
        let response = match agent.get(url).call() {
            Ok(resp) => {
                if !resp.status().is_success() {
                    return Err(format!("Failed to download tool: HTTP status {}", resp.status()).into());
                }
                resp
            },
            Err(e) => return Err(format!("Failed to download tool: {}", e).into()),
        };
        let mut reader = response.into_body().into_reader();
        io::copy(&mut reader, &mut hw)?;
    }

    hw.verify_digest(tool_name, digest_algorithm, digest_value)?;

    if let Some(format) = archive_format {
        logger::scrim_progress!("Unpacking {} archive...", tool_name);

        // Extract to a TempDir first to ensure atomicity
        let unpack_dir = tempfile::TempDir::new_in(&tool_dir)?;
        let archive_file = temp_file.reopen()?;
        extract_and_prepare_archive(
            format,
            archive_file,
            &tool_dir,
            unpack_dir.path(),
            &rel_bin_path,
        )?;

        // Atomically move the extracted directory into place
        if let Err(e) = fs::rename(unpack_dir.path(), &cache_dir) {
            // If the rename failed because the directory isn't empty, another process already populated the cache.
            // On Unix, this is typically ENOTEMPTY or EEXIST.
            if target_path.exists() {
                // Someone else succeeded, ignore the error
            } else {
                return Err(format!("Failed to persist extracted archive to cache: {}", e).into());
            }
        } else {
            // Rename succeeded, prevent the TempDir destructor from trying to delete the old path
            let _ = unpack_dir.keep();
        }
        record_cached_url(&url_file, url)?;
    } else {
        fs::create_dir_all(&cache_dir)?;

        // Ensure the binary is executable BEFORE exposing it
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = fs::symlink_metadata(temp_file.path())?;
            if metadata.file_type().is_symlink() {
                return Err(format!("Downloaded executable {} is a symlink, which is not allowed", temp_file.path().display()).into());
            }
            let mut perms = metadata.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(temp_file.path(), perms)?;
        }

        if let Err(e) = temp_file.persist(&target_path) {
            if target_path.exists() {
                // Someone else succeeded
            } else {
                return Err(format!("Failed to persist single binary to cache: {}", e).into());
            }
        }
        record_cached_url(&url_file, url)?;
    }

    Ok(FetchOutcome {
        path: target_path,
        fetched: true,
    })
}

/// Ensures the requested tool is cached using the host system trust store (`ssl_cert_file = None`).
pub fn fetch_tool(
    tool_name: &str,
    cache_tool_name: &str,
    url: &str,
    digest_algorithm: &str,
    digest_value: &str,
    archive_path: Option<&str>,
    base_cache_dir: &Path,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    fetch_tool_with_status(
        tool_name,
        cache_tool_name,
        url,
        digest_algorithm,
        digest_value,
        archive_path,
        base_cache_dir,
        None,
    )
    .map(|outcome| outcome.path)
}

