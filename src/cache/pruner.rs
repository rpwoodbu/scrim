use config::Config;
use logger::{scrim_error, scrim_progress};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

static PRUNE_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Options controlling which cached tool entries `prune_cache` removes.
#[derive(Debug, Clone)]
pub struct PruneOptions<'a> {
    pub tools: &'a [String],
    pub dry_run: bool,
    pub unreferenced: bool,
    pub older_than: Option<Duration>,
    pub all: bool,
}

/// Parses a human-readable duration string for `--older-than` using `humantime`.
pub fn parse_older_than(raw: &str) -> Result<Duration, String> {
    let dur = humantime::parse_duration(raw.trim()).map_err(|e| {
        format!(
            "Invalid duration '{}' for --older-than: {}. Examples: 30d, 2w, 12h, 30m, 60s.",
            raw, e
        )
    })?;
    if dur.is_zero() {
        return Err(format!(
            "Invalid duration '{}' for --older-than: duration must be greater than zero.",
            raw
        ));
    }
    Ok(dur)
}

/// Prunes cached tool entries under `<base_cache_dir>/tools/` matching `opts`.
/// Returns `Ok(true)` if one or more entries were removed (or would be removed in dry-run mode).
pub fn prune_cache(
    base_cache_dir: &Path,
    config: Option<&Config>,
    opts: &PruneOptions<'_>,
) -> Result<bool, String> {
    if opts.all && (opts.unreferenced || opts.older_than.is_some()) {
        return Err("--all cannot be combined with --unreferenced or --older-than".to_string());
    }
    if !opts.all && !opts.unreferenced && opts.older_than.is_none() {
        return Err(
            "At least one selector (--unreferenced, --older-than, or --all) is required".to_string(),
        );
    }

    let referenced = if opts.unreferenced {
        let cfg = config.ok_or_else(|| "Configuration is required for --unreferenced".to_string())?;
        validate_config_for_prune(cfg)?;
        collect_referenced_entries(cfg)
    } else {
        HashSet::new()
    };

    let tools_root = base_cache_dir.join("tools");
    let target_tools = validate_requested_tools(opts.tools, config, &tools_root)?;

    if opts.dry_run {
        scrim_progress!("Pruning tool cache in dry-run mode");
    }

    if !tools_root.is_dir() {
        scrim_progress!("Nothing to prune");
        return Ok(false);
    }

    let tool_dirs = discover_tool_dirs(&tools_root, target_tools.as_deref())?;
    let now = SystemTime::now();
    let mut modified = false;
    let mut had_errors = false;

    for (tool_name, tool_dir) in tool_dirs {
        let entry_keys = match discover_valid_cache_entries(&tool_dir) {
            Ok(keys) => keys,
            Err(e) => {
                scrim_error!("Failed to read cache directory '{}': {}", tool_dir.display(), e);
                had_errors = true;
                continue;
            }
        };

        for cache_key in entry_keys {
            let entry_dir = tool_dir.join(&cache_key);
            let url_file = tool_dir.join(format!("{}.url", cache_key));

            if opts.unreferenced && referenced.contains(&(tool_name.clone(), cache_key.clone())) {
                continue;
            }

            if let Some(max_age) = opts.older_than {
                let mtime = match fs::symlink_metadata(&url_file).and_then(|m| m.modified()) {
                    Ok(t) => t,
                    Err(e) => {
                        scrim_error!(
                            "Failed to read modification time of '{}': {}",
                            url_file.display(),
                            e
                        );
                        had_errors = true;
                        continue;
                    }
                };
                let age = now.duration_since(mtime).unwrap_or(Duration::ZERO);
                if age <= max_age {
                    continue;
                }
            }

            if opts.dry_run {
                scrim_progress!("Would remove {}/{}", tool_name, cache_key);
                modified = true;
            } else {
                match remove_cache_entry(&tool_dir, &entry_dir, &url_file) {
                    Ok(true) => {
                        scrim_progress!("Removed {}/{}", tool_name, cache_key);
                        modified = true;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        scrim_error!(
                            "Failed to remove cache entry '{}/{}': {}",
                            tool_name,
                            cache_key,
                            e
                        );
                        had_errors = true;
                    }
                }
            }
        }

        if !opts.dry_run {
            if let Ok(mut remaining) = fs::read_dir(&tool_dir) {
                if remaining.next().is_none() {
                    let _ = fs::remove_dir(&tool_dir);
                }
            }
        }
    }

    if !had_errors && !modified {
        scrim_progress!("Nothing to prune");
    }

    if had_errors {
        return Err("One or more cache entries could not be pruned".to_string());
    }

    Ok(modified)
}

fn validate_config_for_prune(config: &Config) -> Result<(), String> {
    if !config.parse_errors.is_empty() {
        for err in &config.parse_errors {
            scrim_error!("{}", err);
        }
        return Err(
            "Cannot prune unreferenced cache entries while configuration files have parse errors"
                .to_string(),
        );
    }

    let mut validation_errors = Vec::new();
    for (tool_name, tool_config) in &config.tools {
        if let Err(e) = tool_config.validate(tool_name) {
            validation_errors.push(e);
            continue;
        }
        if let Some(template_name) = &tool_config.template {
            if let Some(template_config) = config.tools.get(template_name) {
                if let Err(e) = template_config.validate(template_name) {
                    validation_errors.push(e);
                } else if template_config.template.is_some() {
                    validation_errors.push(format!(
                        "Tool '{}' references template '{}', which is also a template. Template chaining is not allowed.",
                        tool_name, template_name
                    ));
                } else if tool_has_archive_path(tool_config) && !tool_has_any_url(template_config) {
                    validation_errors.push(format!(
                        "Tool '{}' specifies 'archive_path' but the referenced template does not provide a fetchable archive.",
                        tool_name
                    ));
                }
            } else {
                validation_errors.push(format!(
                    "Tool '{}' references template '{}', which was not found.",
                    tool_name, template_name
                ));
            }
        }
    }

    if !validation_errors.is_empty() {
        for err in &validation_errors {
            scrim_error!("{}", err);
        }
        return Err("One or more tool configurations are invalid".to_string());
    }

    Ok(())
}

fn tool_has_archive_path(tool_config: &config::ToolConfig) -> bool {
    tool_config.archive_path.is_some()
        || tool_config
            .platforms
            .values()
            .any(|plat| plat.archive_path.is_some())
}

fn tool_has_any_url(tool_config: &config::ToolConfig) -> bool {
    tool_config.url.is_some()
        || tool_config
            .platforms
            .values()
            .any(|plat| plat.url.is_some())
}

fn collect_referenced_entries(config: &Config) -> HashSet<(String, String)> {
    let mut referenced = HashSet::new();
    for (tool_name, tool_config) in &config.tools {
        if tool_config.template.is_some() {
            continue;
        }
        for plat in tool_config.platforms.values() {
            if let Some(h) = &plat.sha256 {
                referenced.insert((tool_name.clone(), format!("sha256:{}", h)));
            } else if let Some(h) = &plat.sha512 {
                referenced.insert((tool_name.clone(), format!("sha512:{}", h)));
            }
        }
        if let Some(h) = &tool_config.sha256 {
            referenced.insert((tool_name.clone(), format!("sha256:{}", h)));
        } else if let Some(h) = &tool_config.sha512 {
            referenced.insert((tool_name.clone(), format!("sha512:{}", h)));
        }
    }
    referenced
}

fn validate_requested_tools(
    requested: &[String],
    config: Option<&Config>,
    tools_root: &Path,
) -> Result<Option<Vec<String>>, String> {
    if requested.is_empty() {
        return Ok(None);
    }

    let cfg = config
        .ok_or_else(|| "Configuration is required when tool names are specified".to_string())?;
    let mut seen = HashSet::new();
    let mut unique = Vec::new();

    for tool_name in requested {
        layout::validate_cache_tool_name(tool_name)?;
        if !seen.insert(tool_name.clone()) {
            continue;
        }

        if let Some(tool_cfg) = cfg.tools.get(tool_name) {
            if let Some(template_name) = &tool_cfg.template {
                return Err(format!(
                    "Tool '{}' uses template '{}'; prune '{}' instead",
                    tool_name, template_name, template_name
                ));
            }
        } else {
            let is_real_dir = fs::symlink_metadata(tools_root.join(tool_name))
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if !is_real_dir {
                return Err(format!(
                    "Tool '{}' not found in config or cache",
                    tool_name
                ));
            }
        }

        unique.push(tool_name.clone());
    }

    Ok(Some(unique))
}

fn discover_tool_dirs(
    tools_root: &Path,
    requested: Option<&[String]>,
) -> Result<Vec<(String, PathBuf)>, String> {
    let mut dirs = Vec::new();

    if let Some(tool_names) = requested {
        for name in tool_names {
            let path = tools_root.join(name);
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.file_type().is_dir() {
                    dirs.push((name.clone(), path));
                }
            }
        }
    } else {
        let entries = fs::read_dir(tools_root).map_err(|e| {
            format!(
                "Failed to read tools cache directory '{}': {}",
                tools_root.display(),
                e
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                format!(
                    "Failed to read directory entry in '{}': {}",
                    tools_root.display(),
                    e
                )
            })?;
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.file_type().is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || layout::validate_cache_tool_name(name).is_err() {
                continue;
            }
            dirs.push((name.to_string(), path));
        }
    }

    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(dirs)
}

fn is_valid_cache_key(name: &str) -> bool {
    if name.starts_with('.') {
        return false;
    }
    let Some((alg, digest)) = name.split_once(':') else {
        return false;
    };
    !alg.is_empty() && !digest.is_empty() && !digest.contains(':')
}

fn discover_valid_cache_entries(tool_dir: &Path) -> io::Result<Vec<String>> {
    let mut keys = Vec::new();
    for entry in fs::read_dir(tool_dir)? {
        let entry = entry?;
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_valid_cache_key(name) {
            continue;
        }
        let url_path = tool_dir.join(format!("{}.url", name));
        if let Ok(url_meta) = fs::symlink_metadata(&url_path) {
            if url_meta.file_type().is_file() {
                keys.push(name.to_string());
            }
        }
    }
    keys.sort();
    Ok(keys)
}

fn remove_cache_entry(tool_dir: &Path, entry_dir: &Path, url_file: &Path) -> io::Result<bool> {
    if let Err(e) = fs::remove_file(url_file) {
        if e.kind() != io::ErrorKind::NotFound {
            return Err(e);
        }
    }

    let counter = PRUNE_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp_dir = tool_dir.join(format!(".pruning.{}.{}", std::process::id(), counter));
    match fs::rename(entry_dir, &temp_dir) {
        Ok(()) => {
            fs::remove_dir_all(&temp_dir)?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
