use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use bincode::Options;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CACHE_MAGIC: &[u8; 4] = b"SCMC";
pub const CACHE_SCHEMA_VERSION: u32 = 2;

/// Configuration layer category recorded in cache keys and headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CachedConfigLayer {
    System,
    User,
    Workspace,
}

impl CachedConfigLayer {
    fn cache_tag(self) -> u8 {
        match self {
            CachedConfigLayer::System => 0x01,
            CachedConfigLayer::User => 0x02,
            CachedConfigLayer::Workspace => 0x03,
        }
    }
}

/// Cacheable trust mode recorded in cache keys and headers.
///
/// Excludes `Untrusted` by construction so untrusted configuration files cannot be cached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CachedTrustMode {
    Full,
    Tools,
}

impl CachedTrustMode {
    fn cache_tag(self) -> u8 {
        match self {
            CachedTrustMode::Full => 0x01,
            CachedTrustMode::Tools => 0x02,
        }
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_CHARS[(b >> 4) as usize] as char);
        out.push(HEX_CHARS[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn clean_commit_hash(commit: Option<&str>) -> Option<String> {
    commit
        .map(str::trim)
        .filter(|h| !h.is_empty() && !h.starts_with('{'))
        .map(String::from)
}

/// Computes the cache filename for a `(canonical_path, layer, trust_mode)` tuple.
pub fn cache_file_name_for_key(
    canonical_path: &Path,
    layer: CachedConfigLayer,
    trust_mode: CachedTrustMode,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_path.as_os_str().as_bytes());
    hasher.update([0u8, layer.cache_tag(), trust_mode.cache_tag()]);
    let hash = hasher.finalize();
    format!("{}.bin", encode_hex(&hash))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CachedImportPrecedence {
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedImportEntry {
    pub path: String,
    pub optional: bool,
    pub precedence: CachedImportPrecedence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedFileTelemetryConfig {
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedTelemetryConfig {
    pub file: Vec<CachedFileTelemetryConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedPlatformToolConfig {
    pub system_path: Option<String>,
    pub url: Option<String>,
    pub sha256: Option<String>,
    pub sha512: Option<String>,
    pub archive_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedToolConfig {
    pub template: Option<String>,
    pub archive_path: Option<String>,
    pub platforms: BTreeMap<String, CachedPlatformToolConfig>,
    pub system_path: Option<String>,
    pub url: Option<String>,
    pub sha256: Option<String>,
    pub sha512: Option<String>,
    pub desugar_error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CachedTrustRuleMode {
    Full,
    Tools,
    Untrusted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedTrustRule {
    pub mode: CachedTrustRuleMode,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedTrustConfig {
    pub user: Vec<CachedTrustRule>,
    pub workspace: Vec<CachedTrustRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CachedFileConfig {
    pub trust: CachedTrustConfig,
    pub telemetry: CachedTelemetryConfig,
    pub imports: Vec<CachedImportEntry>,
    pub tools: BTreeMap<String, CachedToolConfig>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheHeader {
    pub magic: [u8; 4],
    pub schema_version: u32,
    pub scrim_version: String,
    pub commit_hash: Option<String>,
    pub layer: CachedConfigLayer,
    pub trust_mode: CachedTrustMode,
    pub source_mtime_secs: u64,
    pub source_mtime_nanos: u32,
    pub source_size: u64,
}

#[derive(Debug, Clone)]
pub struct PendingCacheWrite {
    pub cache_file_path: PathBuf,
    pub layer: CachedConfigLayer,
    pub trust_mode: CachedTrustMode,
    pub source_mtime_secs: u64,
    pub source_mtime_nanos: u32,
    pub source_size: u64,
    pub cached_config: CachedFileConfig,
    pub commit_hash: Option<String>,
}

impl PendingCacheWrite {
    pub fn persist(&self) {
        let _ = self.persist_internal();
    }

    fn persist_internal(&self) -> Result<(), Box<dyn std::error::Error>> {
        let header = CacheHeader {
            magic: *CACHE_MAGIC,
            schema_version: CACHE_SCHEMA_VERSION,
            scrim_version: version::VERSION.to_string(),
            commit_hash: self.commit_hash.clone(),
            layer: self.layer,
            trust_mode: self.trust_mode,
            source_mtime_secs: self.source_mtime_secs,
            source_mtime_nanos: self.source_mtime_nanos,
            source_size: self.source_size,
        };
        let mut buffer = Vec::new();
        let bincode_opts = bincode::DefaultOptions::new().with_fixint_encoding();
        bincode_opts.serialize_into(&mut buffer, &header)?;
        bincode_opts.serialize_into(&mut buffer, &self.cached_config)?;
        atomic_write_cache_file(&self.cache_file_path, &buffer)?;
        Ok(())
    }
}

pub fn atomic_write_cache_file(target_path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = match target_path.parent() {
        Some(p) => p,
        None => return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "No parent directory")),
    };
    fs::create_dir_all(parent)?;

    let pid = std::process::id();
    let thread_id = format!("{:?}", std::thread::current().id());
    let thread_id_clean: String = thread_id
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let temp_name = format!(
        ".{}.tmp.{}.{}",
        target_path.file_name().and_then(|n| n.to_str()).unwrap_or("cache"),
        pid,
        thread_id_clean
    );
    let temp_path = parent.join(temp_name);

    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.flush()?;
    }

    if let Err(e) = fs::rename(&temp_path, target_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    Ok(())
}

pub fn try_read_cache(
    cache_file_path: &Path,
    source_mtime_secs: u64,
    source_mtime_nanos: u32,
    source_size: u64,
    current_commit: Option<&str>,
    expected_layer: CachedConfigLayer,
    expected_trust_mode: CachedTrustMode,
) -> Option<CachedFileConfig> {
    let bytes = fs::read(cache_file_path).ok()?;
    let limit = bytes.len() as u64;
    let bincode_opts = bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(limit);

    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut cursor = Cursor::new(&bytes);
        let header: CacheHeader = bincode_opts.deserialize_from(&mut cursor).ok()?;
        if header.magic != *CACHE_MAGIC {
            return None;
        }
        if header.schema_version != CACHE_SCHEMA_VERSION {
            return None;
        }
        if header.scrim_version != version::VERSION {
            return None;
        }
        let clean_current = clean_commit_hash(current_commit);
        if header.commit_hash != clean_current {
            return None;
        }
        if header.layer != expected_layer || header.trust_mode != expected_trust_mode {
            return None;
        }
        if header.source_mtime_secs != source_mtime_secs
            || header.source_mtime_nanos != source_mtime_nanos
            || header.source_size != source_size
        {
            return None;
        }

        let cached_config: CachedFileConfig = bincode_opts.deserialize_from(&mut cursor).ok()?;
        Some(cached_config)
    }))
    .ok()?
}
