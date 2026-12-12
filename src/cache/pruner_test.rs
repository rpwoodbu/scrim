use config::{Config, PlatformToolConfig, ToolConfig};
use pruner::{parse_older_than, prune_cache, PruneOptions};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::time::{Duration, SystemTime};
use tempfile::tempdir;

fn populate_cache_entry(
    base_cache: &Path,
    tool: &str,
    cache_key: &str,
    age_secs: Option<u64>,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let tool_dir = base_cache.join("tools").join(tool);
    let entry_dir = tool_dir.join(cache_key);
    let url_file = tool_dir.join(format!("{}.url", cache_key));
    fs::create_dir_all(&entry_dir).unwrap();
    fs::write(entry_dir.join(tool), b"binary").unwrap();
    fs::write(&url_file, "https://example.com/tool\n").unwrap();

    if let Some(secs) = age_secs {
        let past = SystemTime::now() - Duration::from_secs(secs);
        OpenOptions::new()
            .write(true)
            .open(&url_file)
            .unwrap()
            .set_modified(past)
            .unwrap();
    }

    (entry_dir, url_file)
}

fn make_url_tool(sha256: &str) -> ToolConfig {
    let mut platforms = BTreeMap::new();
    platforms.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            url: Some("https://example.com/tool".to_string()),
            sha256: Some(sha256.to_string()),
            ..Default::default()
        },
    );
    ToolConfig {
        platforms,
        ..Default::default()
    }
}

#[test]
fn test_parse_older_than() {
    assert_eq!(parse_older_than("30d").unwrap(), Duration::from_secs(30 * 86400));
    assert_eq!(parse_older_than("2w").unwrap(), Duration::from_secs(14 * 86400));
    assert_eq!(parse_older_than("1w 2d 12h").unwrap(), Duration::from_secs(9 * 86400 + 12 * 3600));
    assert_eq!(parse_older_than("1w2d12h").unwrap(), Duration::from_secs(9 * 86400 + 12 * 3600));
    assert_eq!(parse_older_than("60s").unwrap(), Duration::from_secs(60));

    assert!(parse_older_than("0s").unwrap_err().contains("greater than zero"));
    assert!(parse_older_than("0d").unwrap_err().contains("greater than zero"));
    assert!(parse_older_than("").is_err());
    assert!(parse_older_than("invalid").is_err());
    assert!(parse_older_than("-5d").is_err());
}

#[test]
fn test_prune_empty_or_missing_tools_dir() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");

    let opts = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert_eq!(prune_cache(&base_cache, None, &opts).unwrap(), false);
}

#[test]
fn test_prune_all_and_dry_run_preserves_config_and_orphans() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");

    let (e1, u1) = populate_cache_entry(&base_cache, "go", "sha256:1111", None);
    let (e2, u2) = populate_cache_entry(&base_cache, "node", "sha512:2222", None);

    // Config cache and orphaned/temp entries must remain untouched
    let config_cache_file = base_cache.join("config/abc.bin");
    fs::create_dir_all(config_cache_file.parent().unwrap()).unwrap();
    fs::write(&config_cache_file, b"cached_ast").unwrap();

    let orphan_url = base_cache.join("tools/go/sha256:orphan.url");
    fs::write(&orphan_url, "https://example.com/orphan\n").unwrap();
    let orphan_dir = base_cache.join("tools/go/sha256:no_url_dir");
    fs::create_dir_all(&orphan_dir).unwrap();
    let temp_dir = base_cache.join("tools/node/.tmp123");
    fs::create_dir_all(&temp_dir).unwrap();

    // Dry-run reports changes without deleting
    let dry_opts = PruneOptions {
        tools: &[],
        dry_run: true,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert_eq!(prune_cache(&base_cache, None, &dry_opts).unwrap(), true);
    assert!(e1.exists() && u1.exists());
    assert!(e2.exists() && u2.exists());

    // Actual prune --all deletes valid entries, leaves config/orphans untouched
    let opts = PruneOptions {
        dry_run: false,
        ..dry_opts
    };
    assert_eq!(prune_cache(&base_cache, None, &opts).unwrap(), true);
    assert!(!e1.exists() && !u1.exists());
    assert!(!e2.exists() && !u2.exists());
    assert!(config_cache_file.exists());
    assert!(orphan_url.exists());
    assert!(orphan_dir.exists());
    assert!(temp_dir.exists());

    // Empty tool subdirs are removed only when completely empty
    let (e3, u3) = populate_cache_entry(&base_cache, "clean_tool", "sha256:3333", None);
    assert_eq!(prune_cache(&base_cache, None, &opts).unwrap(), true);
    assert!(!e3.exists() && !u3.exists());
    assert!(!base_cache.join("tools/clean_tool").exists());

    // Re-running with nothing left returns false
    assert_eq!(prune_cache(&base_cache, None, &opts).unwrap(), false);
}

#[test]
fn test_prune_unreferenced_protects_all_platforms_hybrids_and_templates() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");

    let mut tools = BTreeMap::new();

    // go has linux AND macos entries
    let mut go_plats = BTreeMap::new();
    go_plats.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            url: Some("https://go.dev/linux".to_string()),
            sha256: Some("go_linux".to_string()),
            ..Default::default()
        },
    );
    go_plats.insert(
        "macos-aarch64".to_string(),
        PlatformToolConfig {
            url: Some("https://go.dev/mac".to_string()),
            sha256: Some("go_mac".to_string()),
            ..Default::default()
        },
    );
    tools.insert(
        "go".to_string(),
        ToolConfig {
            platforms: go_plats,
            ..Default::default()
        },
    );
    tools.insert(
        "gofmt".to_string(),
        ToolConfig {
            template: Some("go".to_string()),
            archive_path: Some("go/bin/gofmt".to_string()),
            ..Default::default()
        },
    );

    // hybrid tool with system_path + url fallback
    let mut hybrid_plats = BTreeMap::new();
    hybrid_plats.insert(
        "any".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/hybrid".to_string()),
            url: Some("https://example.com/hybrid".to_string()),
            sha512: Some("hybrid_512".to_string()),
            ..Default::default()
        },
    );
    tools.insert(
        "hybrid".to_string(),
        ToolConfig {
            platforms: hybrid_plats,
            ..Default::default()
        },
    );

    let cfg = Config {
        tools,
        ..Default::default()
    };

    let (go_linux_dir, _) = populate_cache_entry(&base_cache, "go", "sha256:go_linux", None);
    let (go_mac_dir, _) = populate_cache_entry(&base_cache, "go", "sha256:go_mac", None);
    let (go_old_dir, _) = populate_cache_entry(&base_cache, "go", "sha256:go_old", None);
    let (hybrid_dir, _) = populate_cache_entry(&base_cache, "hybrid", "sha512:hybrid_512", None);
    let (removed_dir, _) = populate_cache_entry(&base_cache, "removed_tool", "sha256:dead", None);

    let opts = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: true,
        older_than: None,
        all: false,
    };
    assert_eq!(prune_cache(&base_cache, Some(&cfg), &opts).unwrap(), true);

    assert!(go_linux_dir.exists());
    assert!(go_mac_dir.exists());
    assert!(hybrid_dir.exists());
    assert!(!go_old_dir.exists());
    assert!(!removed_dir.exists());
    assert!(!base_cache.join("tools/removed_tool").exists());
}

#[test]
fn test_prune_unreferenced_fails_fast_on_parse_or_semantic_errors() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");
    let (entry_dir, url_file) = populate_cache_entry(&base_cache, "go", "sha256:1111", None);

    // 1. Config with parse error
    let parse_err_cfg = Config {
        parse_errors: vec!["Failed to parse scrim.yaml".to_string()],
        ..Default::default()
    };
    let opts = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: true,
        older_than: None,
        all: false,
    };
    assert!(prune_cache(&base_cache, Some(&parse_err_cfg), &opts).is_err());
    assert!(entry_dir.exists() && url_file.exists());

    // 2. Config with semantic error
    let mut bad_tools = BTreeMap::new();
    let mut bad_plats = BTreeMap::new();
    bad_plats.insert(
        "any".to_string(),
        PlatformToolConfig {
            url: Some("https://example.com/missing-digest".to_string()),
            ..Default::default()
        },
    );
    bad_tools.insert(
        "broken".to_string(),
        ToolConfig {
            platforms: bad_plats,
            ..Default::default()
        },
    );
    let semantic_err_cfg = Config {
        tools: bad_tools,
        ..Default::default()
    };
    assert!(prune_cache(&base_cache, Some(&semantic_err_cfg), &opts).is_err());
    assert!(entry_dir.exists() && url_file.exists());
}

#[test]
fn test_prune_older_than_and_composition_and_future_mtime() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");

    let mut tools = BTreeMap::new();
    tools.insert("go".to_string(), make_url_tool("go_active"));
    let cfg = Config {
        tools,
        ..Default::default()
    };

    // Active old entry, unreferenced old entry, unreferenced fresh entry, future-timestamp entry
    let (active_old, _) = populate_cache_entry(&base_cache, "go", "sha256:go_active", Some(7200));
    let (unref_old, _) = populate_cache_entry(&base_cache, "go", "sha256:go_unref_old", Some(7200));
    let (unref_fresh, _) = populate_cache_entry(&base_cache, "go", "sha256:go_unref_fresh", Some(10));

    let (future_dir, future_url) = populate_cache_entry(&base_cache, "go", "sha256:future", None);
    let future_time = SystemTime::now() + Duration::from_secs(3600);
    OpenOptions::new()
        .write(true)
        .open(&future_url)
        .unwrap()
        .set_modified(future_time)
        .unwrap();

    // --unreferenced --older-than 1h: only unref_old matches (logical AND)
    let opts = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: true,
        older_than: Some(Duration::from_secs(3600)),
        all: false,
    };
    assert_eq!(prune_cache(&base_cache, Some(&cfg), &opts).unwrap(), true);
    assert!(active_old.exists());
    assert!(!unref_old.exists());
    assert!(unref_fresh.exists());
    assert!(future_dir.exists());
}

#[test]
fn test_prune_named_tools_validation_and_scoping() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");

    let mut tools = BTreeMap::new();
    tools.insert("go".to_string(), make_url_tool("go_active"));
    tools.insert(
        "gofmt".to_string(),
        ToolConfig {
            template: Some("go".to_string()),
            archive_path: Some("go/bin/gofmt".to_string()),
            ..Default::default()
        },
    );
    tools.insert("uncached_tool".to_string(), make_url_tool("never_fetched"));
    let cfg = Config {
        tools,
        ..Default::default()
    };

    let (go_active, _) = populate_cache_entry(&base_cache, "go", "sha256:go_active", None);
    let (go_old, _) = populate_cache_entry(&base_cache, "go", "sha256:go_old", None);
    let (node_dir, _) = populate_cache_entry(&base_cache, "node", "sha256:node_1", None);
    let (removed_dir, _) = populate_cache_entry(&base_cache, "removed_tool", "sha256:rem", None);

    // 1. Naming a templated tool fails immediately without modifying cache
    let tmpl_opts = PruneOptions {
        tools: &["gofmt".to_string()],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    let err = prune_cache(&base_cache, Some(&cfg), &tmpl_opts).unwrap_err();
    assert!(err.contains("uses template 'go'; prune 'go' instead"));
    assert!(go_active.exists() && go_old.exists());

    // 2. Naming an unknown tool (neither in config nor in cache) fails without modifying valid tools listed alongside
    let unknown_opts = PruneOptions {
        tools: &["go".to_string(), "typo_tool".to_string()],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert!(prune_cache(&base_cache, Some(&cfg), &unknown_opts).is_err());
    assert!(go_active.exists() && go_old.exists());

    // 3. Naming a configured tool with no cached entries yet succeeds with Nothing to prune
    let uncached_opts = PruneOptions {
        tools: &["uncached_tool".to_string()],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert_eq!(prune_cache(&base_cache, Some(&cfg), &uncached_opts).unwrap(), false);

    // 4. --unreferenced go removes only go's unreferenced version, leaving go_active, node, removed_tool
    let unref_go_opts = PruneOptions {
        tools: &["go".to_string()],
        dry_run: false,
        unreferenced: true,
        older_than: None,
        all: false,
    };
    assert_eq!(prune_cache(&base_cache, Some(&cfg), &unref_go_opts).unwrap(), true);
    assert!(go_active.exists());
    assert!(!go_old.exists());
    assert!(node_dir.exists());
    assert!(removed_dir.exists());

    // 5. --all removed_tool (not in config, present in cache) removes it
    let removed_opts = PruneOptions {
        tools: &["removed_tool".to_string()],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert_eq!(prune_cache(&base_cache, Some(&cfg), &removed_opts).unwrap(), true);
    assert!(!removed_dir.exists());
    assert!(node_dir.exists());
}

#[test]
fn test_prune_cache_rejects_invalid_selector_combinations() {
    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");
    let cfg = Config::default();

    let no_selector = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: false,
    };
    assert!(prune_cache(&base_cache, Some(&cfg), &no_selector)
        .unwrap_err()
        .contains("At least one selector"));

    let all_and_unref = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: true,
        older_than: None,
        all: true,
    };
    assert!(prune_cache(&base_cache, Some(&cfg), &all_and_unref)
        .unwrap_err()
        .contains("--all cannot be combined"));

    let all_and_older = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: false,
        older_than: Some(Duration::from_secs(60)),
        all: true,
    };
    assert!(prune_cache(&base_cache, Some(&cfg), &all_and_older)
        .unwrap_err()
        .contains("--all cannot be combined"));
}

#[cfg(unix)]
#[test]
fn test_prune_ignores_symlinks_and_rejects_symlinked_tool_name() {
    use std::os::unix::fs::symlink;

    let temp = tempdir().unwrap();
    let base_cache = temp.path().join("cache");
    let tools_root = base_cache.join("tools");
    fs::create_dir_all(&tools_root).unwrap();

    // External targets that must remain untouched if symlinks appear in the cache
    let ext_tool_dir = temp.path().join("external_tool_dir");
    fs::create_dir_all(&ext_tool_dir).unwrap();
    let ext_tool_marker = ext_tool_dir.join("keep.txt");
    fs::write(&ext_tool_marker, b"keep_tool").unwrap();

    let ext_entry_dir = temp.path().join("external_entry_dir");
    fs::create_dir_all(&ext_entry_dir).unwrap();
    let ext_entry_marker = ext_entry_dir.join("keep.txt");
    fs::write(&ext_entry_marker, b"keep_entry").unwrap();

    let ext_url_file = temp.path().join("external.url");
    fs::write(&ext_url_file, "https://example.com/keep\n").unwrap();

    // 1. Symlinked tool directory under tools/
    let sym_tool_dir = tools_root.join("sym_tool");
    symlink(&ext_tool_dir, &sym_tool_dir).unwrap();

    // 2. Real tool dir with a symlinked entry dir (plus real .url) and a symlinked .url (plus real entry dir)
    let mixed_dir = tools_root.join("mixed_tool");
    fs::create_dir_all(&mixed_dir).unwrap();
    let sym_entry = mixed_dir.join("sha256:sym_entry");
    symlink(&ext_entry_dir, &sym_entry).unwrap();
    let sym_entry_url = mixed_dir.join("sha256:sym_entry.url");
    fs::write(&sym_entry_url, "https://example.com/sym_entry\n").unwrap();

    let real_entry_for_sym_url = mixed_dir.join("sha256:sym_url");
    fs::create_dir_all(&real_entry_for_sym_url).unwrap();
    fs::write(real_entry_for_sym_url.join("mixed_tool"), b"bin").unwrap();
    let sym_url = mixed_dir.join("sha256:sym_url.url");
    symlink(&ext_url_file, &sym_url).unwrap();

    // Also include one genuine entry to prove prune --all still removes valid entries
    let (valid_entry, valid_url) = populate_cache_entry(&base_cache, "mixed_tool", "sha256:valid", None);

    let all_opts = PruneOptions {
        tools: &[],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    assert_eq!(prune_cache(&base_cache, None, &all_opts).unwrap(), true);

    assert!(!valid_entry.exists() && !valid_url.exists());
    assert!(fs::symlink_metadata(&sym_tool_dir).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(&sym_entry).unwrap().file_type().is_symlink());
    assert!(fs::symlink_metadata(&sym_url).unwrap().file_type().is_symlink());
    assert!(real_entry_for_sym_url.exists());
    assert!(ext_tool_marker.exists() && ext_entry_marker.exists() && ext_url_file.exists());

    // 3. Explicitly naming a symlinked tool directory not in config fails with an error
    let cfg = Config::default();
    let named_sym_opts = PruneOptions {
        tools: &["sym_tool".to_string()],
        dry_run: false,
        unreferenced: false,
        older_than: None,
        all: true,
    };
    let err = prune_cache(&base_cache, Some(&cfg), &named_sym_opts).unwrap_err();
    assert!(err.contains("not found in config or cache"));
    assert!(ext_tool_marker.exists());
}
