use config::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::fs;
use tempfile::tempdir;

#[test]
fn test_platform_parsing_valid() {
    assert_eq!(
        Platform::parse("linux-x86_64").unwrap(),
        Platform::new(Os::Linux, Arch::X86_64)
    );
    assert_eq!(
        Platform::parse("linux-aarch64").unwrap(),
        Platform::new(Os::Linux, Arch::Aarch64)
    );
    assert_eq!(
        Platform::parse("macos-x86_64").unwrap(),
        Platform::new(Os::Macos, Arch::X86_64)
    );
    assert_eq!(
        Platform::parse("macos-aarch64").unwrap(),
        Platform::new(Os::Macos, Arch::Aarch64)
    );

    // Wildcards
    assert_eq!(
        Platform::parse("linux-any").unwrap(),
        Platform::new(Os::Linux, Arch::Any)
    );
    assert_eq!(
        Platform::parse("macos-any").unwrap(),
        Platform::new(Os::Macos, Arch::Any)
    );
    assert_eq!(
        Platform::parse("any-x86_64").unwrap(),
        Platform::new(Os::Any, Arch::X86_64)
    );
    assert_eq!(
        Platform::parse("any-aarch64").unwrap(),
        Platform::new(Os::Any, Arch::Aarch64)
    );
    assert_eq!(
        Platform::parse("any").unwrap(),
        Platform::new(Os::Any, Arch::Any)
    );
    assert_eq!(
        Platform::parse("any-any").unwrap(),
        Platform::new(Os::Any, Arch::Any)
    );
}

#[test]
fn test_platform_parsing_synonyms_and_errors() {
    // Arch synonyms
    let err = Platform::parse("arm64").unwrap_err();
    assert!(err.contains("missing OS component"));
    assert!(err.contains("did you mean 'aarch64'?"));

    let err = Platform::parse("linux-arm64").unwrap_err();
    assert!(err.contains("'arm64' is an invalid architecture (did you mean 'aarch64'?)"));
    assert!(err.contains("Did you mean 'linux-aarch64'?"));

    let err = Platform::parse("linux-amd64").unwrap_err();
    assert!(err.contains("'amd64' is an invalid architecture (did you mean 'x86_64'?)"));
    assert!(err.contains("Did you mean 'linux-x86_64'?"));

    let err = Platform::parse("linux-x86-64").unwrap_err();
    assert!(err.contains("'x86-64' is an invalid architecture (did you mean 'x86_64'?)"));
    assert!(err.contains("Did you mean 'linux-x86_64'?"));

    let err = Platform::parse("linux-x64").unwrap_err();
    assert!(err.contains("'x64' is an invalid architecture (did you mean 'x86_64'?)"));
    assert!(err.contains("Did you mean 'linux-x86_64'?"));

    let err = Platform::parse("linux-aarch_64").unwrap_err();
    assert!(err.contains("'aarch_64' is an invalid architecture (did you mean 'aarch64'?)"));
    assert!(err.contains("Did you mean 'linux-aarch64'?"));

    let err = Platform::parse("aarch_64").unwrap_err();
    assert!(err.contains("missing OS component"));
    assert!(err.contains("did you mean 'aarch64'?"));

    // OS synonyms
    let err = Platform::parse("darwin").unwrap_err();
    assert!(err.contains("missing architecture component"));
    assert!(err.contains("did you mean 'macos'?"));

    let err = Platform::parse("darwin-x86_64").unwrap_err();
    assert!(err.contains("'darwin' is an invalid OS (did you mean 'macos'?)"));
    assert!(err.contains("Did you mean 'macos-x86_64'?"));

    let err = Platform::parse("osx-aarch64").unwrap_err();
    assert!(err.contains("'osx' is an invalid OS (did you mean 'macos'?)"));
    assert!(err.contains("Did you mean 'macos-aarch64'?"));

    // Both synonyms
    let err = Platform::parse("darwin-arm64").unwrap_err();
    assert!(err.contains("'darwin' is an invalid OS (did you mean 'macos'?)"));
    assert!(err.contains("'arm64' is an invalid architecture (did you mean 'aarch64'?)"));
    assert!(err.contains("Did you mean 'macos-aarch64'?"));

    // Underscore separator
    let err = Platform::parse("linux_x86_64").unwrap_err();
    assert!(err.contains("must be separated by '-', not '_'"));
    assert!(err.contains("Did you mean 'linux-x86_64'?"));

    let err = Platform::parse("darwin_arm64").unwrap_err();
    assert!(err.contains("must be separated by '-', not '_'"));
    assert!(err.contains("Did you mean 'macos-aarch64'?"));

    // Unknown OS / Arch
    let err = Platform::parse("windows-x86_64").unwrap_err();
    assert!(err.contains("'windows' is an invalid OS"));
    assert!(err.contains("Valid OS: 'linux', 'macos', 'any'"));

    let err = Platform::parse("linux-mips").unwrap_err();
    assert!(err.contains("'mips' is an invalid architecture"));
    assert!(err.contains("Valid arch: 'x86_64', 'aarch64', 'any'"));
}

#[test]
fn test_platform_host() {
    let host = Platform::host().expect("Platform::host() should succeed on test environment");
    assert!(host.os == Os::Linux || host.os == Os::Macos);
    assert!(host.arch == Arch::X86_64 || host.arch == Arch::Aarch64);
}

#[test]
fn test_platform_matching_precedence() {
    let host = Platform::new(Os::Linux, Arch::X86_64);
    let mut tool = ToolConfig::default();

    // 1. Only universal "any"
    tool.platforms.insert(
        "any".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/any".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        tool.get_platform(&host).unwrap().system_path.as_deref(),
        Some("/bin/any")
    );

    // 2. Add any-x86_64 (arch wildcard beats universal)
    tool.platforms.insert(
        "any-x86_64".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/any-x86_64".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        tool.get_platform(&host).unwrap().system_path.as_deref(),
        Some("/bin/any-x86_64")
    );

    // 3. Add linux-any (OS wildcard beats arch wildcard)
    tool.platforms.insert(
        "linux-any".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/linux-any".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        tool.get_platform(&host).unwrap().system_path.as_deref(),
        Some("/bin/linux-any")
    );

    // 4. Add linux-x86_64 (exact match beats OS wildcard)
    tool.platforms.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/linux-x86_64".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        tool.get_platform(&host).unwrap().system_path.as_deref(),
        Some("/bin/linux-x86_64")
    );

    // 5. Query for unconfigured platform
    let macos_aarch64 = Platform::new(Os::Macos, Arch::Aarch64);
    let mut tool2 = ToolConfig::default();
    tool2.platforms.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/linux-x86_64".to_string()),
            ..Default::default()
        },
    );
    assert!(tool2.get_platform(&macos_aarch64).is_none());

    // 6. any-any matching queries for any and vice-versa
    let mut tool_any_any = ToolConfig::default();
    tool_any_any.platforms.insert(
        "any-any".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/universal".to_string()),
            ..Default::default()
        },
    );
    let query_any = Platform::parse("any").unwrap();
    assert_eq!(
        tool_any_any.get_platform(&query_any).unwrap().system_path.as_deref(),
        Some("/bin/universal")
    );
    assert_eq!(
        tool_any_any.get_platform(&host).unwrap().system_path.as_deref(),
        Some("/bin/universal")
    );

    let mut tool_any = ToolConfig::default();
    tool_any.platforms.insert(
        "any".to_string(),
        PlatformToolConfig {
            system_path: Some("/bin/universal2".to_string()),
            ..Default::default()
        },
    );
    let query_any_any = Platform::parse("any-any").unwrap();
    assert_eq!(
        tool_any.get_platform(&query_any_any).unwrap().system_path.as_deref(),
        Some("/bin/universal2")
    );
}

fn write_user_trust(config_dir: &Path, workspace_root: &Path, mode: &str) {
    let user_scrim = config_dir.join("scrim");
    fs::create_dir_all(&user_scrim).unwrap();
    let pattern = format!("{}/**", workspace_root.display());
    fs::write(
        user_scrim.join("scrim.yaml"),
        format!("trust:\n  workspace:\n    - mode: {}\n      path: {:?}\n", mode, pattern),
    )
    .unwrap();
}

#[test]
fn test_write_user_trust_helper() {
    let dir = tempdir().unwrap();
    write_user_trust(dir.path(), dir.path(), "full");
    let content = fs::read_to_string(dir.path().join("scrim/scrim.yaml")).unwrap();
    assert!(content.contains("mode: full"));
    assert!(content.contains(&format!("{}/**", dir.path().display())));
}

#[test]
fn test_load_config_in_current_dir() {
    let dir = tempdir().unwrap();
    write_user_trust(&dir.path().join(".config"), dir.path(), "full");
    let config_path = dir.path().join("scrim.yaml");
    fs::write(&config_path, "{}").unwrap();

    let config = load_config(dir.path(), Some(dir.path()), None).unwrap();
    assert!(config.tools.is_empty());
}

#[test]
fn test_load_config_layering() {
    let root = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    // Parent config
    let parent_config_path = root.path().join("scrim.yaml");
    fs::write(
        &parent_config_path,
        "default_platform: linux-x86_64\ntelemetry: false\ntools:\n  foo: { system_path: '/bin/parent_foo' }\n  bar: { system_path: '/bin/parent_bar' }",
    )
    .unwrap();

    let child = root.path().join("child");
    fs::create_dir_all(&child).unwrap();

    // Child config
    let child_config_path = child.join("scrim.yaml");
    fs::write(
        &child_config_path,
        "default_platform: linux-x86_64\ntelemetry: true\ntools:\n  foo: { system_path: '/bin/child_foo' }",
    )
    .unwrap();

    let config = load_config(&child, Some(root.path()), None).unwrap();

    // Child telemetry: true adds default file sink (parent telemetry: false is a no-op)
    assert!(config.telemetry_enabled());
    assert_eq!(config.telemetry.file, vec![FileTelemetryConfig { path: None }]);

    // Child wins for foo
    let foo_plat = config.tools.get("foo").unwrap().platforms.get("linux-x86_64").unwrap();
    assert_eq!(foo_plat.system_path.as_deref(), Some("/bin/child_foo"));

    // Parent retained for bar
    let bar_plat = config.tools.get("bar").unwrap().platforms.get("linux-x86_64").unwrap();
    assert_eq!(bar_plat.system_path.as_deref(), Some("/bin/parent_bar"));
}

#[test]
fn test_load_config_not_found() {
    let dir = tempdir().unwrap();

    let config = load_config(dir.path(), Some(dir.path()), None).unwrap();
    assert!(config.tools.is_empty());
}

#[test]
fn test_load_config_stops_at_git() {
    let root = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    // Config outside repo
    let config_path = root.path().join("scrim.yaml");
    fs::write(
        &config_path,
        "default_platform: linux-x86_64\ntools:\n  outside: { system_path: '/bin/out' }",
    )
    .unwrap();

    let repo_root = root.path().join("repo");
    let git_dir = repo_root.join(".git");
    fs::create_dir_all(&git_dir).unwrap();

    let child = repo_root.join("child");
    fs::create_dir_all(&child).unwrap();

    // Should return empty because it stops at .git and doesn't see outside config
    let config = load_config(&child, Some(root.path()), None).unwrap();
    assert!(!config.tools.contains_key("outside"));
}

#[test]
fn test_parse_config_with_default_platform_desugaring() {
    let yaml = r#"
telemetry: true
default_platform: linux-x86_64
tools:
  node:
    system_path: /usr/local/bin/node
  go:
    url: https://go.dev/dl/go1.21.5.linux-amd64.tar.gz
    sha256: 285c1f0624022839446d32
"#;
    let config = Config::parse_str(yaml).unwrap();
    assert!(config.telemetry_enabled());
    assert_eq!(config.telemetry.file, vec![FileTelemetryConfig { path: None }]);
    assert_eq!(config.default_platform, None); // default_platform does not leak

    let node = config.tools.get("node").unwrap();
    assert_eq!(
        node.platforms.get("linux-x86_64").unwrap().system_path.as_deref(),
        Some("/usr/local/bin/node")
    );

    let go = config.tools.get("go").unwrap();
    assert_eq!(
        go.platforms.get("linux-x86_64").unwrap().url.as_deref(),
        Some("https://go.dev/dl/go1.21.5.linux-amd64.tar.gz")
    );
    assert_eq!(
        go.platforms.get("linux-x86_64").unwrap().sha256.as_deref(),
        Some("285c1f0624022839446d32")
    );
}

#[test]
fn test_parse_config_rejects_unknown_fields() {
    let yaml = r#"
telemetry: true
default_platform: linux-x86_64
tools:
  go:
    url: https://go.dev/dl/go1.21.5.linux-amd64.tar.gz
    sha256: 285c1f0624022839446d32
    acrhive_bin: go/bin/go
"#;
    let result: Result<Config, _> = serde_yaml::from_str(yaml);
    assert!(result.is_err(), "Expected parsing to fail due to unknown field 'acrhive_bin'");
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("unknown field `acrhive_bin`"));
}

#[test]
fn test_parse_config_rejects_unknown_field_in_platform() {
    let yaml = r#"
tools:
  go:
    platforms:
      linux-x86_64:
        url: https://go.dev/dl/go1.21.5.linux-amd64.tar.gz
        sha256: 285c1f0624022839446d32
        bad_field: true
"#;
    let result: Result<Config, _> = serde_yaml::from_str(yaml);
    assert!(result.is_err(), "Expected parsing to fail due to unknown field 'bad_field'");
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("unknown field `bad_field`"));
}

#[test]
fn test_direct_fields_without_default_platform_rejected() {
    let yaml = r#"
tools:
  node:
    system_path: /bin/node
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("no 'default_platform' is declared"));
}

#[test]
fn test_no_mixing_rule() {
    let yaml = r#"
default_platform: linux-x86_64
tools:
  node:
    system_path: /bin/node
    platforms:
      macos-aarch64:
        system_path: /opt/homebrew/bin/node
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("mixes direct platform properties with an explicit 'platforms' block"));
}

#[test]
fn test_file_scoped_default_platform_across_imports() {
    let root = tempdir().unwrap();

    // sub.yaml has NO default_platform and defines a tool using direct fields: must fail!
    let sub_invalid = root.path().join("sub_invalid.yaml");
    fs::write(
        &sub_invalid,
        "tools:\n  sub_tool: { system_path: '/bin/sub' }",
    )
    .unwrap();

    let main_import_invalid = root.path().join("main_import_invalid.yaml");
    fs::write(
        &main_import_invalid,
        "default_platform: linux-x86_64\nimports:\n  - sub_invalid.yaml\ntools:\n  main_tool: { system_path: '/bin/main' }",
    )
    .unwrap();

    let config = read_config(&main_import_invalid).unwrap();
    // main_tool is valid and desugared
    assert!(config.tools.get("main_tool").unwrap().validate("main_tool").is_ok());
    // sub_tool fails validation with actionable error
    let sub_err = config.tools.get("sub_tool").unwrap().validate("sub_tool").unwrap_err();
    assert!(sub_err.contains("no 'default_platform' is declared for this file"));
    assert!(config.validate().unwrap_err().contains("no 'default_platform' is declared for this file"));

    // Now sub.yaml has its own default_platform (macos-aarch64)
    let sub_valid = root.path().join("sub_valid.yaml");
    fs::write(
        &sub_valid,
        "default_platform: macos-aarch64\ntools:\n  sub_tool: { system_path: '/bin/sub' }",
    )
    .unwrap();

    let main_valid = root.path().join("main_valid.yaml");
    fs::write(
        &main_valid,
        "default_platform: linux-x86_64\nimports:\n  - sub_valid.yaml\ntools:\n  main_tool: { system_path: '/bin/main' }",
    )
    .unwrap();

    let config = read_config(&main_valid).unwrap();
    // default_platform was not leaked into config
    assert_eq!(config.default_platform, None);

    // sub_tool desugared to macos-aarch64
    let sub_tool = config.tools.get("sub_tool").unwrap();
    assert!(sub_tool.platforms.contains_key("macos-aarch64"));
    assert!(!sub_tool.platforms.contains_key("linux-x86_64"));

    // main_tool desugared to linux-x86_64
    let main_tool = config.tools.get("main_tool").unwrap();
    assert!(main_tool.platforms.contains_key("linux-x86_64"));
    assert!(!main_tool.platforms.contains_key("macos-aarch64"));
}

#[test]
fn test_validation_empty_tool_rejected() {
    let yaml = r#"
tools:
  empty_tool: {}
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("Tool 'empty_tool' has an empty configuration"));
}

#[test]
fn test_validation_relative_system_path_rejected() {
    let yaml = r#"
default_platform: linux-x86_64
tools:
  rel_tool:
    system_path: ./rel/path
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies relative system_path './rel/path'"));
}

#[test]
fn test_validation_digest_mutual_exclusivity() {
    let yaml = r#"
tools:
  multi_digest:
    platforms:
      linux-x86_64:
        url: https://example.com/tool.tar.gz
        sha256: 1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef
        sha512: abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies multiple digests"));
}

#[test]
fn test_validation_url_without_digest() {
    let yaml = r#"
tools:
  nodigest:
    platforms:
      linux-x86_64:
        url: https://example.com/tool.tar.gz
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies 'url' without a digest"));
}

#[test]
fn test_validation_digest_without_url() {
    let yaml = r#"
tools:
  nourl:
    platforms:
      linux-x86_64:
        sha256: 1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies 'sha256' without 'url'"));
}

#[test]
fn test_validation_template_mutual_exclusivity() {
    let yaml = r#"
tools:
  templated_bad:
    template: other
    platforms:
      linux-x86_64:
        url: https://example.com/tool.tar.gz
        sha256: 1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies 'template' which is mutually exclusive with 'url' and digests"));
}

#[test]
fn test_validation_archive_path_without_url_or_template() {
    let yaml = r#"
tools:
  local_archive:
    archive_path: bin/tool
    platforms:
      linux-x86_64:
        system_path: /bin/local
"#;
    let err = Config::parse_str(yaml).unwrap_err();
    assert!(err.to_string().contains("specifies 'archive_path' but provides no 'url' or 'template'"));
}

#[test]
fn test_validation_templated_tool_with_platform_archive_path() {
    let yaml = r#"
tools:
  gofmt:
    template: go
    platforms:
      linux-x86_64:
        archive_path: go/bin/gofmt-linux
      macos-aarch64:
        archive_path: go/bin/gofmt-darwin
"#;
    let config = Config::parse_str(yaml).expect("Templated tool with platform archive_path should pass validation");
    let gofmt = config.tools.get("gofmt").unwrap();
    assert_eq!(
        gofmt.platforms.get("linux-x86_64").unwrap().archive_path.as_deref(),
        Some("go/bin/gofmt-linux")
    );
    assert_eq!(
        gofmt.platforms.get("macos-aarch64").unwrap().archive_path.as_deref(),
        Some("go/bin/gofmt-darwin")
    );
}

#[test]
fn test_telemetry_disabled_by_default() {
    let yaml = r#"
default_platform: linux-x86_64
tools:
  node:
    system_path: /usr/local/bin/node
"#;
    let config = Config::parse_str(yaml).unwrap();
    assert_eq!(config.telemetry, TelemetryConfig::default());
    assert!(config.telemetry.is_empty());
    assert_eq!(config.telemetry_enabled(), false);
}

#[test]
fn test_load_config_xdg_config_home() {
    let root = tempdir().unwrap();
    let fake_home = root.path().join("fake_home");
    let fake_xdg = root.path().join("custom_xdg_config");
    let project_dir = root.path().join("project");
    fs::create_dir_all(&fake_home).unwrap();
    fs::create_dir_all(&project_dir).unwrap();

    // 1. When XDG_CONFIG_HOME is set and absolute, it loads <XDG_CONFIG_HOME>/scrim/scrim.yaml
    let xdg_scrim_dir = fake_xdg.join("scrim");
    fs::create_dir_all(&xdg_scrim_dir).unwrap();
    fs::write(
        xdg_scrim_dir.join("scrim.yaml"),
        "default_platform: linux-x86_64\ntools:\n  from_xdg: { system_path: '/bin/from_xdg' }",
    )
    .unwrap();

    let config = load_config(&project_dir, Some(&fake_home), Some(&fake_xdg)).unwrap();
    let tool = config.tools.get("from_xdg").unwrap();
    assert_eq!(
        tool.platforms.get("linux-x86_64").unwrap().system_path.as_deref(),
        Some("/bin/from_xdg")
    );

    // 2. When XDG_CONFIG_HOME is relative, it falls back to $HOME/.config/scrim/scrim.yaml
    let home_scrim_dir = fake_home.join(".config/scrim");
    fs::create_dir_all(&home_scrim_dir).unwrap();
    fs::write(
        home_scrim_dir.join("scrim.yaml"),
        "default_platform: linux-x86_64\ntools:\n  from_home: { system_path: '/bin/from_home' }",
    )
    .unwrap();

    let config_rel = load_config(
        &project_dir,
        Some(&fake_home),
        Some(Path::new("relative/path")),
    )
    .unwrap();
    let tool_rel = config_rel.tools.get("from_home").unwrap();
    assert_eq!(
        tool_rel.platforms.get("linux-x86_64").unwrap().system_path.as_deref(),
        Some("/bin/from_home")
    );
}

#[test]
fn test_resolve_config_dir() {
    let home = Path::new("/home/user");
    let xdg_abs = Path::new("/custom/xdg_config");
    let xdg_rel = Path::new("custom/xdg_config");
    let empty_path = Path::new("");

    // Absolute path is respected
    assert_eq!(
        resolve_config_dir(Some(xdg_abs), Some(home)),
        PathBuf::from("/custom/xdg_config")
    );

    // Relative path is ignored per XDG spec, falls back to $HOME/.config
    assert_eq!(
        resolve_config_dir(Some(xdg_rel), Some(home)),
        PathBuf::from("/home/user/.config")
    );

    // Empty path falls back to $HOME/.config
    assert_eq!(
        resolve_config_dir(Some(empty_path), Some(home)),
        PathBuf::from("/home/user/.config")
    );

    // None falls back to $HOME/.config
    assert_eq!(
        resolve_config_dir(None, Some(home)),
        PathBuf::from("/home/user/.config")
    );

    // HOME absent falls back to .config
    assert_eq!(resolve_config_dir(None, None), PathBuf::from(".config"));
}

#[test]
fn test_resolve_cache_dir() {
    let home = Path::new("/home/user");
    let xdg_abs = Path::new("/custom/xdg_cache");
    let xdg_rel = Path::new("custom/xdg_cache");
    let empty_path = Path::new("");

    // Absolute path is respected
    assert_eq!(
        resolve_cache_dir(Some(xdg_abs), Some(home)),
        PathBuf::from("/custom/xdg_cache/scrim")
    );

    // Relative path is ignored per XDG spec, falls back to $HOME/.cache
    assert_eq!(
        resolve_cache_dir(Some(xdg_rel), Some(home)),
        PathBuf::from("/home/user/.cache/scrim")
    );

    // Empty path falls back to $HOME/.cache
    assert_eq!(
        resolve_cache_dir(Some(empty_path), Some(home)),
        PathBuf::from("/home/user/.cache/scrim")
    );

    // None falls back to $HOME/.cache
    assert_eq!(
        resolve_cache_dir(None, Some(home)),
        PathBuf::from("/home/user/.cache/scrim")
    );

    // HOME absent falls back to .cache
    assert_eq!(resolve_cache_dir(None, None), PathBuf::from(".cache/scrim"));
}

#[test]
fn test_config_serialization_order() {
    let mut tools = BTreeMap::new();
    let make_tool = |path: &str| {
        let mut platforms = BTreeMap::new();
        platforms.insert(
            "linux-x86_64".to_string(),
            PlatformToolConfig {
                system_path: Some(path.to_string()),
                ..Default::default()
            },
        );
        ToolConfig {
            platforms,
            ..Default::default()
        }
    };

    tools.insert("zeta".to_string(), make_tool("/bin/zeta"));
    tools.insert("alpha".to_string(), make_tool("/bin/alpha"));
    tools.insert("beta".to_string(), make_tool("/bin/beta"));
    let config = Config {
        trust: TrustConfig::default(),
        default_platform: None,
        telemetry: TelemetryConfig {
            file: vec![FileTelemetryConfig::default()],
        },
        imports: Vec::new(),
        tools,
        warnings: Vec::new(),
        parse_errors: Vec::new(),
    };

    let yaml = serde_yaml::to_string(&config).unwrap();
    let alpha_pos = yaml.find("alpha").unwrap();
    let beta_pos = yaml.find("beta").unwrap();
    let zeta_pos = yaml.find("zeta").unwrap();

    assert!(alpha_pos < beta_pos);
    assert!(beta_pos < zeta_pos);
}

#[test]
fn test_parse_imports_shorthand_and_structured() {
    let yaml = r#"
default_platform: linux-x86_64
imports:
  - base.yaml
  - path: overrides.yaml
    optional: true
    precedence: after
tools:
  node:
    system_path: /bin/node
"#;
    let config = Config::parse_str(yaml).unwrap();
    assert_eq!(config.imports.len(), 2);
    assert_eq!(config.imports[0].path(), "base.yaml");
    assert_eq!(config.imports[0].optional(), false);
    assert_eq!(config.imports[0].precedence(), &ImportPrecedence::Before);

    assert_eq!(config.imports[1].path(), "overrides.yaml");
    assert_eq!(config.imports[1].optional(), true);
    assert_eq!(config.imports[1].precedence(), &ImportPrecedence::After);
}

#[test]
fn test_imports_precedence_and_overrides() {
    let root = tempdir().unwrap();

    // base.yaml (precedence: before)
    let base_path = root.path().join("base.yaml");
    fs::write(
        &base_path,
        r#"
default_platform: linux-x86_64
tools:
  tool_a:
    system_path: /bin/base_a
  tool_b:
    system_path: /bin/base_b
  tool_c:
    system_path: /bin/base_c
"#,
    )
    .unwrap();

    // override.yaml (precedence: after)
    let override_path = root.path().join("override.yaml");
    fs::write(
        &override_path,
        r#"
default_platform: linux-x86_64
tools:
  tool_b:
    system_path: /bin/override_b
"#,
    )
    .unwrap();

    let main_path = root.path().join("scrim.yaml");
    fs::write(
        &main_path,
        r#"
default_platform: linux-x86_64
imports:
  - base.yaml
  - path: override.yaml
    precedence: after
tools:
  tool_a:
    system_path: /bin/main_a
  tool_b:
    system_path: /bin/main_b
"#,
    )
    .unwrap();

    let config = read_config(&main_path).unwrap();
    assert_eq!(
        config
            .tools
            .get("tool_a")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/main_a")
    );
    assert_eq!(
        config
            .tools
            .get("tool_b")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/override_b")
    );
    assert_eq!(
        config
            .tools
            .get("tool_c")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/base_c")
    );
}

#[test]
fn test_imports_sequential_order_within_same_precedence() {
    let root = tempdir().unwrap();

    let base1 = root.path().join("base1.yaml");
    fs::write(
        &base1,
        "default_platform: linux-x86_64\ntools:\n  tool1: { system_path: '/bin/base1' }",
    )
    .unwrap();

    let base2 = root.path().join("base2.yaml");
    fs::write(
        &base2,
        "default_platform: linux-x86_64\ntools:\n  tool1: { system_path: '/bin/base2' }",
    )
    .unwrap();

    let main_path = root.path().join("scrim.yaml");
    fs::write(
        &main_path,
        "imports:\n  - base1.yaml\n  - base2.yaml\n",
    )
    .unwrap();

    let config = read_config(&main_path).unwrap();
    assert_eq!(
        config
            .tools
            .get("tool1")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/base2")
    );
}

#[test]
fn test_imports_relative_to_declaring_file() {
    let root = tempdir().unwrap();
    let sub = root.path().join("subdir");
    fs::create_dir_all(&sub).unwrap();

    let helper_path = sub.join("helper.yaml");
    fs::write(
        &helper_path,
        "default_platform: linux-x86_64\ntools:\n  helper: { system_path: '/bin/helper' }",
    )
    .unwrap();

    let sub_config = sub.join("scrim.yaml");
    fs::write(&sub_config, "imports:\n  - helper.yaml\n").unwrap();

    let config = read_config(&sub_config).unwrap();
    assert_eq!(
        config
            .tools
            .get("helper")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/helper")
    );
}

#[test]
fn test_imports_missing_required_fails() {
    let root = tempdir().unwrap();
    let main_path = root.path().join("scrim.yaml");
    fs::write(&main_path, "imports:\n  - nonexistent.yaml\n").unwrap();

    let err = read_config(&main_path).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("nonexistent.yaml"));
    assert!(msg.contains("does not exist"));
}

#[test]
fn test_imports_missing_optional_succeeds() {
    let root = tempdir().unwrap();
    let main_path = root.path().join("scrim.yaml");
    fs::write(
        &main_path,
        r#"
default_platform: linux-x86_64
imports:
  - path: nonexistent.yaml
    optional: true
tools:
  node:
    system_path: /bin/node
"#,
    )
    .unwrap();

    let config = read_config(&main_path).unwrap();
    assert_eq!(
        config
            .tools
            .get("node")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/node")
    );
}

#[test]
fn test_imports_circular_dependency_fails() {
    let root = tempdir().unwrap();
    let file_a = root.path().join("a.yaml");
    let file_b = root.path().join("b.yaml");

    fs::write(
        &file_a,
        "default_platform: linux-x86_64\nimports:\n  - b.yaml\ntools:\n  a: { system_path: '/bin/a' }",
    )
    .unwrap();

    fs::write(
        &file_b,
        "default_platform: linux-x86_64\nimports:\n  - a.yaml\ntools:\n  b: { system_path: '/bin/b' }",
    )
    .unwrap();

    let err = read_config(&file_a).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("Circular import detected"));
    assert!(msg.contains("a.yaml"));
    assert!(msg.contains("b.yaml"));
}

#[test]
fn test_imports_diamond_dependency_succeeds() {
    let root = tempdir().unwrap();
    let file_d = root.path().join("d.yaml");
    let file_b = root.path().join("b.yaml");
    let file_c = root.path().join("c.yaml");
    let file_a = root.path().join("a.yaml");

    fs::write(
        &file_d,
        "default_platform: linux-x86_64\ntools:\n  shared_tool: { system_path: '/bin/shared_tool' }",
    )
    .unwrap();

    fs::write(
        &file_b,
        "imports:\n  - d.yaml\ntools:\n  tool_b: { platforms: { linux-x86_64: { system_path: '/bin/tool_b' } } }",
    )
    .unwrap();

    fs::write(
        &file_c,
        "imports:\n  - d.yaml\ntools:\n  tool_c: { platforms: { linux-x86_64: { system_path: '/bin/tool_c' } } }",
    )
    .unwrap();

    fs::write(&file_a, "imports:\n  - b.yaml\n  - c.yaml\n").unwrap();

    let config = read_config(&file_a).expect("Diamond imports should not be flagged as circular");
    assert_eq!(
        config
            .tools
            .get("shared_tool")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/shared_tool")
    );
    assert_eq!(
        config
            .tools
            .get("tool_b")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/tool_b")
    );
    assert_eq!(
        config
            .tools
            .get("tool_c")
            .unwrap()
            .platforms
            .get("linux-x86_64")
            .unwrap()
            .system_path
            .as_deref(),
        Some("/bin/tool_c")
    );
}

#[test]
fn test_format_yaml() {
    let mut tools = BTreeMap::new();
    let mut node_plat = BTreeMap::new();
    node_plat.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            system_path: Some("/usr/local/bin/node".to_string()),
            ..Default::default()
        },
    );
    tools.insert(
        "node".to_string(),
        ToolConfig {
            platforms: node_plat,
            ..Default::default()
        },
    );

    let mut go_plat = BTreeMap::new();
    go_plat.insert(
        "linux-x86_64".to_string(),
        PlatformToolConfig {
            url: Some("https://go.dev/dl/go1.21.5.linux-amd64.tar.gz".to_string()),
            sha256: Some("285c1f0624022839446d32".to_string()),
            ..Default::default()
        },
    );
    tools.insert(
        "go".to_string(),
        ToolConfig {
            platforms: go_plat,
            ..Default::default()
        },
    );

    let config = Config {
        trust: TrustConfig::default(),
        default_platform: None,
        telemetry: TelemetryConfig {
            file: vec![FileTelemetryConfig::default()],
        },
        imports: Vec::new(),
        tools,
        warnings: Vec::new(),
        parse_errors: Vec::new(),
    };

    // Full configuration
    let full_yaml = config.to_yaml().unwrap();
    assert!(full_yaml.contains("telemetry:"));
    assert!(full_yaml.contains("file:"));
    assert!(full_yaml.contains("- {}"));
    assert!(!full_yaml.contains("telemetry: true"));
    assert!(full_yaml.contains("node:"));
    assert!(full_yaml.contains("go:"));
    assert!(full_yaml.contains("platforms:"));

    // Specific tool configuration
    let node_yaml = config.tools.get("node").unwrap().to_yaml().unwrap();
    assert!(node_yaml.contains("linux-x86_64:"));
    assert!(node_yaml.contains("system_path: /usr/local/bin/node"));
}

#[test]
fn test_effective_for_platform() {
    let yaml = r#"
telemetry: false
tools:
  node:
    platforms:
      linux-x86_64:
        system_path: /bin/linux_node
      macos-aarch64:
        system_path: /opt/homebrew/bin/node
  macos_only:
    platforms:
      macos-aarch64:
        system_path: /opt/homebrew/bin/mac_tool
  go:
    archive_path: go/bin/go
    platforms:
      linux-x86_64:
        url: https://go.dev/dl/go.linux.tar.gz
        sha256: linux_hash
      macos-aarch64:
        url: https://go.dev/dl/go.mac.tar.gz
        sha256: mac_hash
  gofmt:
    template: go
    archive_path: go/bin/gofmt
"#;
    let config = Config::parse_str(yaml).unwrap();
    let linux_platform = Platform::parse("linux-x86_64").unwrap();
    let macos_platform = Platform::parse("macos-aarch64").unwrap();
    let arm_linux = Platform::parse("linux-aarch64").unwrap();

    // 1. Linux platform full config:
    // - node has only linux-x86_64
    // - go has only linux-x86_64
    // - gofmt is present
    // - macos_only is omitted
    let eff_linux = config.effective_for_platform(&linux_platform).unwrap();
    let linux_yaml = eff_linux.to_yaml().unwrap();
    assert!(!linux_yaml.contains("telemetry"));
    assert!(linux_yaml.contains("node:"));
    assert!(linux_yaml.contains("/bin/linux_node"));
    assert!(!linux_yaml.contains("/opt/homebrew/bin/node"));
    assert!(!linux_yaml.contains("macos_only:"));
    assert!(linux_yaml.contains("go:"));
    assert!(linux_yaml.contains("linux_hash"));
    assert!(!linux_yaml.contains("mac_hash"));
    assert!(linux_yaml.contains("gofmt:"));

    // Lexicographical ordering check: go < gofmt < node
    let go_pos = linux_yaml.find("go:").unwrap();
    let gofmt_pos = linux_yaml.find("gofmt:").unwrap();
    let node_pos = linux_yaml.find("node:").unwrap();
    assert!(go_pos < gofmt_pos);
    assert!(gofmt_pos < node_pos);

    // 2. Specific tool format for linux:
    let go_eff = config
        .tools
        .get("go")
        .unwrap()
        .effective_for_platform("go", &config, &linux_platform)
        .unwrap()
        .unwrap();
    let go_yaml = go_eff.to_yaml().unwrap();
    assert!(go_yaml.contains("linux-x86_64:"));
    assert!(go_yaml.contains("linux_hash"));
    assert!(!go_yaml.contains("macos-aarch64:"));

    // 3. Tool not configured for platform returns Ok(None)
    let mac_eff = config
        .tools
        .get("macos_only")
        .unwrap()
        .effective_for_platform("macos_only", &config, &linux_platform)
        .unwrap();
    assert!(mac_eff.is_none());

    // 4. Unconfigured platform (linux-aarch64) has empty tools list
    let empty_eff = config.effective_for_platform(&arm_linux).unwrap();
    let empty_yaml = empty_eff.to_yaml().unwrap();
    assert!(!empty_yaml.contains("node:"));
    assert!(!empty_yaml.contains("go:"));
    assert!(!empty_yaml.contains("gofmt:"));
    assert!(!empty_yaml.contains("macos_only:"));

    // 5. macOS platform full config
    let mac_full = config.effective_for_platform(&macos_platform).unwrap();
    let mac_yaml = mac_full.to_yaml().unwrap();
    assert!(mac_yaml.contains("macos_only:"));
    assert!(mac_yaml.contains("/opt/homebrew/bin/mac_tool"));
    assert!(mac_yaml.contains("mac_hash"));
    assert!(!mac_yaml.contains("linux_hash"));
}

#[test]
fn test_lazy_validation_deferred_until_evaluation() {
    let root = tempdir().unwrap();
    // A config with one valid tool and one semantically invalid tool (e.g. url without digest)
    let config_file = root.path().join("scrim.yaml");
    fs::write(
        &config_file,
        r#"
tools:
  valid_tool:
    platforms:
      linux-x86_64:
        system_path: /bin/valid
  broken_tool:
    platforms:
      linux-x86_64:
        url: https://example.com/tool.tar.gz
"#,
    )
    .unwrap();

    // Loading the config succeeds because validation is deferred
    let config = read_config(&config_file).expect("Loading config should succeed lazily");
    assert!(config.tools.contains_key("valid_tool"));
    assert!(config.tools.contains_key("broken_tool"));

    let linux_platform = Platform::parse("linux-x86_64").unwrap();

    // Evaluating valid_tool succeeds
    let valid_eff = config
        .tools
        .get("valid_tool")
        .unwrap()
        .effective_for_platform("valid_tool", &config, &linux_platform);
    assert!(valid_eff.is_ok());

    // Evaluating broken_tool fails with semantic validation error
    let broken_eff = config
        .tools
        .get("broken_tool")
        .unwrap()
        .effective_for_platform("broken_tool", &config, &linux_platform);
    assert!(broken_eff.is_err());
    assert!(broken_eff
        .unwrap_err()
        .contains("specifies 'url' without a digest"));
}

#[test]
fn test_validate_direct_platform_fields_with_archive_path() {
    let tool = ToolConfig {
        url: Some("https://example.com/tool.tar.gz".to_string()),
        sha256: Some("abc".to_string()),
        archive_path: Some("bin/tool".to_string()),
        ..Default::default()
    };
    assert!(
        tool.validate("mytool").is_ok(),
        "Expected tool with direct url, sha256, and archive_path to validate"
    );
}

#[test]
fn test_syntactic_parse_error_tolerance_across_layers() {
    let root = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    // 1. Lower layer (parent) has valid tool "parent_tool"
    let parent_config = root.path().join("scrim.yaml");
    fs::write(
        &parent_config,
        r#"
tools:
  parent_tool:
    platforms:
      linux-x86_64:
        system_path: /bin/parent
"#,
    )
    .unwrap();

    // 2. Child directory has a completely malformed scrim.yaml (syntax error)
    let child_dir = root.path().join("child");
    fs::create_dir_all(&child_dir).unwrap();
    let child_config = child_dir.join("scrim.yaml");
    fs::write(&child_config, ": this is invalid YAML: [unterminated").unwrap();

    // Loading from child_dir should succeed: child file is discarded with warning,
    // and parent_tool is retained!
    let config = load_config(&child_dir, Some(root.path()), None).expect("Should tolerate syntax error");
    assert!(config.tools.contains_key("parent_tool"));
}

#[test]
fn test_syntactic_parse_error_tolerance_in_imports() {
    let root = tempdir().unwrap();

    // Imported file has bad YAML syntax
    let bad_import = root.path().join("bad_import.yaml");
    fs::write(&bad_import, "not: { valid: yaml: [").unwrap();

    // Main config imports the bad file, but defines main_tool
    let main_config = root.path().join("scrim.yaml");
    fs::write(
        &main_config,
        r#"
imports:
  - bad_import.yaml
tools:
  main_tool:
    platforms:
      linux-x86_64:
        system_path: /bin/main
"#,
    )
    .unwrap();

    let config = read_config(&main_config).expect("Should tolerate syntax error in import");
    assert!(config.tools.contains_key("main_tool"));
}

#[test]
fn test_invalid_default_platform_tolerance() {
    let root = tempdir().unwrap();
    let config_file = root.path().join("scrim.yaml");
    fs::write(
        &config_file,
        r#"
default_platform: invalid_os_arch
tools:
  explicit_tool:
    platforms:
      linux-x86_64:
        system_path: /bin/explicit
  direct_tool:
    system_path: /bin/direct
"#,
    )
    .unwrap();

    let config = read_config(&config_file).expect("Should tolerate invalid default_platform");
    let linux_platform = Platform::parse("linux-x86_64").unwrap();

    // explicit_tool resolves without error
    let explicit_eff = config
        .tools
        .get("explicit_tool")
        .unwrap()
        .effective_for_platform("explicit_tool", &config, &linux_platform);
    assert!(explicit_eff.is_ok());

    // direct_tool fails validation because default_platform was invalid/ignored
    let direct_eff = config
        .tools
        .get("direct_tool")
        .unwrap()
        .effective_for_platform("direct_tool", &config, &linux_platform);
    assert!(direct_eff.is_err());
    assert!(direct_eff
        .unwrap_err()
        .contains("no 'default_platform' is declared"));
}

#[test]
fn test_tool_fallback_layering() {
    let mut lower = Config::default();
    let mut lower_tools = BTreeMap::new();
    lower_tools.insert(
        "node".to_string(),
        ToolConfig {
            system_path: Some("/bin/lower_node".to_string()),
            ..Default::default()
        },
    );
    lower.tools = lower_tools;

    let mut higher = Config::default();
    let mut higher_tools = BTreeMap::new();
    higher_tools.insert(
        "node".to_string(),
        ToolConfig {
            system_path: Some("/bin/higher_node".to_string()),
            ..Default::default()
        },
    );
    higher.tools = higher_tools;

    let merged = lower.merge(higher);
    let node_tool = merged.tools.get("node").unwrap();
    assert_eq!(node_tool.system_path.as_deref(), Some("/bin/higher_node"));
    assert!(node_tool.fallback.is_some());
    assert_eq!(
        node_tool.fallback.as_ref().unwrap().system_path.as_deref(),
        Some("/bin/lower_node")
    );

    let layers: Vec<_> = node_tool
        .layers()
        .map(|l| l.system_path.as_deref())
        .collect();
    assert_eq!(
        layers,
        vec![Some("/bin/higher_node"), Some("/bin/lower_node")]
    );
}

#[test]
fn test_telemetry_config_valid_forms_and_canonical_serialization() {
    // 1. Single-entry default object: `file: {}`
    let cfg_default = Config::parse_str("telemetry:\n  file: {}\n").unwrap();
    assert!(cfg_default.telemetry_enabled());
    assert_eq!(
        cfg_default.telemetry.file,
        vec![FileTelemetryConfig { path: None }]
    );
    let yaml_default = cfg_default.to_yaml().unwrap();
    assert!(yaml_default.contains("telemetry:"));
    assert!(yaml_default.contains("file:"));
    assert!(yaml_default.contains("- {}"));
    assert_eq!(Config::parse_str(&yaml_default).unwrap(), cfg_default);

    // 2. Single-entry string shorthand: `file: /var/log/scrim.log`
    let cfg_str = Config::parse_str("telemetry:\n  file: /var/log/scrim.log\n").unwrap();
    assert_eq!(
        cfg_str.telemetry.file,
        vec![FileTelemetryConfig {
            path: Some("/var/log/scrim.log".to_string())
        }]
    );
    let yaml_str = cfg_str.to_yaml().unwrap();
    assert!(yaml_str.contains("- path: /var/log/scrim.log"));
    assert_eq!(Config::parse_str(&yaml_str).unwrap(), cfg_str);

    // 3. Single-entry structured object: `file: { path: /var/log/scrim.log }`
    let cfg_obj =
        Config::parse_str("telemetry:\n  file:\n    path: /var/log/scrim.log\n").unwrap();
    assert_eq!(cfg_obj, cfg_str);

    // 4. Mixed sequence
    let cfg_seq = Config::parse_str(
        "telemetry:\n  file:\n    - {}\n    - /var/log/a.log\n    - path: /var/log/b.log\n",
    )
    .unwrap();
    assert_eq!(
        cfg_seq.telemetry.file,
        vec![
            FileTelemetryConfig { path: None },
            FileTelemetryConfig {
                path: Some("/var/log/a.log".to_string())
            },
            FileTelemetryConfig {
                path: Some("/var/log/b.log".to_string())
            },
        ]
    );
    let yaml_seq = cfg_seq.to_yaml().unwrap();
    assert_eq!(Config::parse_str(&yaml_seq).unwrap(), cfg_seq);

    // 5. Empty map / empty list -> disabled & omitted from serialization
    let cfg_empty_map = Config::parse_str("telemetry: {}\n").unwrap();
    assert!(!cfg_empty_map.telemetry_enabled());
    assert!(!cfg_empty_map.to_yaml().unwrap().contains("telemetry"));

    let cfg_empty_list = Config::parse_str("telemetry:\n  file: []\n").unwrap();
    assert!(!cfg_empty_list.telemetry_enabled());
    assert!(!cfg_empty_list.to_yaml().unwrap().contains("telemetry"));

    // 6. Deprecated boolean shorthands
    let cfg_true = Config::parse_str("telemetry: true\n").unwrap();
    assert_eq!(cfg_true, cfg_default);
    assert_eq!(cfg_true.to_yaml().unwrap(), yaml_default);

    let cfg_false = Config::parse_str("telemetry: false\n").unwrap();
    assert!(!cfg_false.telemetry_enabled());
    assert!(!cfg_false.to_yaml().unwrap().contains("telemetry"));
}

#[test]
fn test_telemetry_config_rejects_null_and_unknown_fields() {
    for invalid_yaml in [
        "telemetry:\n",
        "telemetry: null\n",
        "telemetry: []\n",
        "telemetry: \"foo\"\n",
        "telemetry: 123\n",
        "telemetry:\n  file:\n",
        "telemetry:\n  file: null\n",
        "telemetry:\n  file: true\n",
        "telemetry:\n  file: 123\n",
        "telemetry:\n  file:\n    -\n",
        "telemetry:\n  file:\n    - null\n",
        "telemetry:\n  file:\n    - 123\n",
        "telemetry:\n  enabled: true\n",
        "telemetry:\n  file: {}\n  file: /tmp/a.log\n",
        "telemetry:\n  file:\n    unknown_key: /tmp/x.log\n",
        "telemetry:\n  file:\n    path: null\n",
        "telemetry:\n  file:\n    path: ~\n",
        "telemetry:\n  file:\n    path:\n",
        "telemetry:\n  file:\n    path: 123\n",
        "telemetry:\n  file:\n    path: true\n",
        "telemetry:\n  file:\n    path: /tmp/a.log\n    path: /tmp/b.log\n",
    ] {
        let res: Result<Config, _> = serde_yaml::from_str(invalid_yaml);
        assert!(
            res.is_err(),
            "Expected YAML to be rejected:\n{}",
            invalid_yaml
        );
    }
}

#[test]
fn test_telemetry_additive_layering_and_imports_deduplication() {
    let root = tempdir().unwrap();

    // User layer sets default file sink and trusts repo workspace
    let xdg_cfg = root.path().join("xdg_config");
    let user_dir = xdg_cfg.join("scrim");
    fs::create_dir_all(&user_dir).unwrap();
    fs::write(
        user_dir.join("scrim.yaml"),
        format!(
            "trust:\n  workspace:\n    - mode: full\n      path: {:?}\ntelemetry:\n  file: {{}}\n",
            format!("{}/**", root.path().display())
        ),
    )
    .unwrap();

    // Repo root sets /var/log/repo.log and stops upward search via .git
    let repo = root.path().join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(
        repo.join("scrim.yaml"),
        "telemetry:\n  file: /var/log/repo.log\n",
    )
    .unwrap();

    // Child sets deprecated `telemetry: false` and `telemetry: {}` via imports; neither disables lower sinks
    let child = repo.join("sub");
    fs::create_dir_all(&child).unwrap();
    fs::write(
        child.join("before.yaml"),
        "telemetry:\n  file:\n    - /var/log/before.log\n    - /var/log/repo.log\n",
    )
    .unwrap();
    fs::write(
        child.join("after.yaml"),
        "telemetry:\n  file:\n    - {}\n    - /var/log/after.log\n",
    )
    .unwrap();
    fs::write(
        child.join("scrim.yaml"),
        "telemetry: false\nimports:\n  - before.yaml\n  - path: after.yaml\n    precedence: after\n",
    )
    .unwrap();

    let config = load_config(&child, Some(root.path()), Some(&xdg_cfg)).unwrap();
    assert_eq!(
        config.telemetry.file,
        vec![
            FileTelemetryConfig { path: None },
            FileTelemetryConfig {
                path: Some("/var/log/repo.log".to_string())
            },
            FileTelemetryConfig {
                path: Some("/var/log/before.log".to_string())
            },
            FileTelemetryConfig {
                path: Some("/var/log/after.log".to_string())
            },
        ]
    );

    // Also confirm `telemetry: {}` in a higher layer does not clear lower sinks
    let empty_override = Config::parse_str("telemetry: {}\n").unwrap();
    let merged = config.clone().merge(empty_override);
    assert_eq!(merged.telemetry, config.telemetry);
}

#[test]
fn test_telemetry_runtime_path_deduplication() {
    let cfg = Config::parse_str(
        "telemetry:\n  file:\n    - {}\n    - /custom/state/scrim/telemetry.log\n    - /var/log//a.log\n    - /var/log/a.log/\n    - /other/telemetry.log\n",
    )
    .unwrap();
    let paths = cfg.telemetry.resolve_file_paths(
        Some(Path::new("/custom/state/")),
        Some(Path::new("/home/user")),
    );
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/custom/state/scrim/telemetry.log"),
            PathBuf::from("/var/log//a.log"),
            PathBuf::from("/other/telemetry.log"),
        ]
    );
}

#[test]
fn test_telemetry_relative_and_empty_paths_fault_tolerance() {
    let dir = tempdir().unwrap();
    let lower_yaml = dir.path().join("lower.yaml");
    let upper_yaml = dir.path().join("upper.yaml");

    fs::write(
        &lower_yaml,
        "telemetry:\n  file:\n    - relative/bad.log\n    - \"\"\n    - /var/log/good1.log\n",
    )
    .unwrap();
    fs::write(
        &upper_yaml,
        "imports:\n  - lower.yaml\ntelemetry:\n  file:\n    - ./also_bad.log\n    - \"null\"\n    - path: \"null\"\n    - \"   \"\n    - /var/log/good2.log\n",
    )
    .unwrap();

    let cfg = read_config(&upper_yaml).unwrap();
    assert_eq!(
        cfg.telemetry.file,
        vec![
            FileTelemetryConfig {
                path: Some("/var/log/good1.log".to_string())
            },
            FileTelemetryConfig {
                path: Some("/var/log/good2.log".to_string())
            },
        ]
    );

    // Also test Config::parse_str discards only invalid sinks
    let parsed = Config::parse_str(
        "telemetry:\n  file:\n    - rel.log\n    - \"\"\n    - \"null\"\n    - \"   \"\n    - {}\n",
    )
    .unwrap();
    assert_eq!(
        parsed.telemetry.file,
        vec![FileTelemetryConfig { path: None }]
    );
}

#[test]
fn test_telemetry_invalid_yaml_syntactic_tolerance_retains_lower_layer() {
    let root = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");
    let repo = root.path().join("repo");
    let child = repo.join("sub");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&child).unwrap();

    fs::write(
        repo.join("scrim.yaml"),
        "telemetry:\n  file: /var/log/parent.log\ntools:\n  mytool:\n    system_path: /bin/echo\n",
    )
    .unwrap();

    // Child has bare-null `file:` -> whole child file is discarded with warning, parent retained
    fs::write(
        child.join("scrim.yaml"),
        "telemetry:\n  file:\ntools:\n  broken:\n    system_path: /bin/true\n",
    )
    .unwrap();

    let cfg = load_config(&child, Some(root.path()), None).unwrap();
    assert!(cfg.tools.contains_key("mytool"));
    assert!(!cfg.tools.contains_key("broken"));
    assert_eq!(
        cfg.telemetry.file,
        vec![FileTelemetryConfig {
            path: Some("/var/log/parent.log".to_string())
        }]
    );

    // Child has unknown key under telemetry -> whole child file discarded, parent retained
    fs::write(
        child.join("scrim.yaml"),
        "telemetry:\n  unknown: true\ntools:\n  broken:\n    system_path: /bin/true\n",
    )
    .unwrap();
    let cfg2 = load_config(&child, Some(root.path()), None).unwrap();
    assert!(cfg2.tools.contains_key("mytool"));
    assert!(!cfg2.tools.contains_key("broken"));
    assert_eq!(
        cfg2.telemetry.file,
        vec![FileTelemetryConfig {
            path: Some("/var/log/parent.log".to_string())
        }]
    );
}

#[test]
fn test_resolve_state_dir_and_default_telemetry_log_path() {
    let home = Path::new("/home/user");
    let xdg_abs = Path::new("/custom/xdg_state");
    let xdg_rel = Path::new("custom/xdg_state");
    let empty_path = Path::new("");

    assert_eq!(
        resolve_state_dir(Some(xdg_abs), Some(home)),
        PathBuf::from("/custom/xdg_state/scrim")
    );
    assert_eq!(
        resolve_default_telemetry_log_path(Some(xdg_abs), Some(home)),
        PathBuf::from("/custom/xdg_state/scrim/telemetry.log")
    );

    // Relative / empty XDG_STATE_HOME fall back to $HOME/.local/state
    assert_eq!(
        resolve_state_dir(Some(xdg_rel), Some(home)),
        PathBuf::from("/home/user/.local/state/scrim")
    );
    assert_eq!(
        resolve_default_telemetry_log_path(Some(empty_path), Some(home)),
        PathBuf::from("/home/user/.local/state/scrim/telemetry.log")
    );

    // None falls back to $HOME/.local/state
    assert_eq!(
        resolve_default_telemetry_log_path(None, Some(home)),
        PathBuf::from("/home/user/.local/state/scrim/telemetry.log")
    );

    // HOME absent falls back to .local/state
    assert_eq!(
        resolve_state_dir(None, None),
        PathBuf::from(".local/state/scrim")
    );
    assert_eq!(
        resolve_default_telemetry_log_path(None, None),
        PathBuf::from(".local/state/scrim/telemetry.log")
    );
}

#[test]
fn test_config_caching_roundtrip_and_freshness() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    let cache_path = cache_dir.path().join("scrim/config");
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    let sub_config = root.path().join("sub.yaml");
    fs::write(
        &sub_config,
        "default_platform: any\ntools:\n  subtool:\n    system_path: /bin/sub\n",
    )
    .unwrap();

    let main_config = root.path().join("scrim.yaml");
    let main_yaml = format!(
        "default_platform: any\nimports:\n  - {}\ntools:\n  maintool:\n    system_path: /bin/main\n",
        sub_config.display()
    );
    fs::write(&main_config, &main_yaml).unwrap();

    // 1. Initial load with caching: user + main + sub miss cache, returning 3 pending writes
    let (cfg1, pending1) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        Some("commit_a"),
    )
    .unwrap();
    assert_eq!(pending1.len(), 3);
    assert!(cfg1.tools.contains_key("maintool"));
    assert!(cfg1.tools.contains_key("subtool"));

    // Persist pending writes
    for write in &pending1 {
        write.persist();
    }

    // Verify cache files were created in <cache_dir>/scrim/config/
    let entries: Vec<_> = fs::read_dir(&cache_path).unwrap().collect();
    assert_eq!(entries.len(), 3);

    // 2. Second load: all 3 files hit cache, returning 0 pending writes
    let (cfg2, pending2) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        Some("commit_a"),
    )
    .unwrap();
    assert_eq!(pending2.len(), 0);
    assert_eq!(cfg1.tools, cfg2.tools);

    // 3. Modify sub.yaml: only sub.yaml misses cache, user & main hit cache!
    // Ensure mtime timestamp changes
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::write(
        &sub_config,
        "default_platform: any\ntools:\n  subtool:\n    system_path: /bin/sub_updated\n",
    )
    .unwrap();

    let (cfg3, pending3) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        Some("commit_a"),
    )
    .unwrap();
    assert_eq!(pending3.len(), 1); // Only sub.yaml was invalidated!
    assert_eq!(
        cfg3.tools.get("subtool").unwrap().platforms.get("any").unwrap().system_path.as_deref(),
        Some("/bin/sub_updated")
    );
    for write in pending3 {
        write.persist();
    }

    // 4. Invalidation on commit hash change
    let (cfg4, pending4) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        Some("commit_b"),
    )
    .unwrap();
    assert_eq!(pending4.len(), 3); // Different commit -> all miss!
    assert_eq!(cfg4.tools, cfg3.tools);
}

#[test]
fn test_config_caching_corruption_and_fail_open() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    let main_config = root.path().join("scrim.yaml");
    fs::write(
        &main_config,
        "tools:\n  tool1:\n    system_path: /bin/echo\n",
    )
    .unwrap();

    let (cfg1, pending1) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        None,
    )
    .unwrap();
    assert_eq!(pending1.len(), 2);
    for write in &pending1 {
        write.persist();
    }

    // Corrupt the workspace cache file
    let cache_file = &pending1[1].cache_file_path;
    assert!(cache_file.exists());
    fs::write(cache_file, b"corrupted garbage bytes").unwrap();

    // Loading should fail open: read YAML successfully and queue a pending write to heal the cache
    let (cfg2, pending2) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        None,
    )
    .unwrap();
    assert_eq!(cfg2.tools, cfg1.tools);
    assert_eq!(pending2.len(), 1);

    // Heal the cache
    pending2[0].persist();

    // Now it hits cleanly
    let (cfg3, pending3) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(cache_dir.path()),
        None,
    )
    .unwrap();
    assert_eq!(cfg3.tools, cfg1.tools);
    assert_eq!(pending3.len(), 0);
}

#[test]
fn test_config_caching_unwritable_cache_dir_fail_open() {
    let root = tempdir().unwrap();
    let bad_cache_dir = root.path().join("unwritable_file");
    // Create a regular file where the directory is expected so create_dir_all fails
    fs::write(&bad_cache_dir, b"not a directory").unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    let main_config = root.path().join("scrim.yaml");
    fs::write(
        &main_config,
        "tools:\n  tool1:\n    system_path: /bin/echo\n",
    )
    .unwrap();

    // Should succeed loading config from YAML without panicking
    let (cfg, pending) = load_config_with_cache(
        root.path(),
        Some(root.path()),
        None,
        Some(&bad_cache_dir),
        None,
    )
    .unwrap();
    assert!(cfg.tools.contains_key("tool1"));
    assert_eq!(pending.len(), 2);

    // Persisting to an unwritable location must fail open silently without panic
    for write in &pending {
        write.persist();
    }
}

#[test]
fn test_parse_errors_tracked_across_layers_and_imports() {
    let root = tempdir().unwrap();
    write_user_trust(&root.path().join(".config"), root.path(), "full");

    // Valid parent config + malformed child config
    let parent_config = root.path().join("scrim.yaml");
    fs::write(
        &parent_config,
        "tools:\n  parent_tool:\n    platforms:\n      linux-x86_64:\n        system_path: /bin/parent\n",
    )
    .unwrap();

    let child_dir = root.path().join("child");
    fs::create_dir_all(&child_dir).unwrap();
    fs::write(child_dir.join("scrim.yaml"), ": invalid yaml [").unwrap();

    let loaded = load_config(&child_dir, Some(root.path()), None).unwrap();
    assert!(loaded.tools.contains_key("parent_tool"));
    assert_eq!(loaded.parse_errors.len(), 1);
    assert!(loaded.parse_errors[0].contains("Failed to parse configuration file"));

    // Valid config with invalid default_platform emits warnings, NOT parse_errors
    let valid_with_warning_yaml =
        "default_platform: bad_plat\ntools:\n  t:\n    platforms:\n      any:\n        system_path: /bin/true\n";
    let parsed_with_warning = Config::parse_str(valid_with_warning_yaml).unwrap();
    assert!(parsed_with_warning.parse_errors.is_empty());
    assert!(!parsed_with_warning.warnings.is_empty());

    let valid_with_warning_dir = tempdir().unwrap();
    let valid_file = valid_with_warning_dir.path().join("scrim.yaml");
    fs::write(&valid_file, valid_with_warning_yaml).unwrap();
    let valid_cfg = read_config(&valid_file).unwrap();
    assert!(valid_cfg.parse_errors.is_empty());
    assert!(valid_cfg.tools.contains_key("t"));

    // Malformed imported file propagates parse_errors
    let import_dir = tempdir().unwrap();
    fs::write(import_dir.path().join("bad_imp.yaml"), "unknown_top_level_field: 123\n").unwrap();
    let main_imp = import_dir.path().join("scrim.yaml");
    fs::write(
        &main_imp,
        "imports:\n  - bad_imp.yaml\ntools:\n  ok_tool:\n    platforms:\n      any:\n        system_path: /bin/true\n",
    )
    .unwrap();
    let imp_cfg = read_config(&main_imp).unwrap();
    assert!(imp_cfg.tools.contains_key("ok_tool"));
    assert_eq!(imp_cfg.parse_errors.len(), 1);
    assert!(imp_cfg.parse_errors[0].contains("bad_imp.yaml"));
}

#[test]
fn test_system_layer_precedence_and_layer_deduplication() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    // 1. Precedence: system < user < workspace
    let sys_dir = root.path().join("etc/scrim");
    fs::create_dir_all(&sys_dir).unwrap();
    let sys_path = sys_dir.join("scrim.yaml");
    fs::write(
        &sys_path,
        "trust:\n  user: full\n  workspace: full\ntelemetry:\n  file: /tmp/sys.log\ntools:\n  sys_only: { platforms: { any: { system_path: /bin/sys } } }\n  shared: { platforms: { any: { system_path: /bin/shared_sys } } }\n",
    )
    .unwrap();

    let xdg_dir = root.path().join("xdg");
    let user_dir = xdg_dir.join("scrim");
    fs::create_dir_all(&user_dir).unwrap();
    fs::write(
        user_dir.join("scrim.yaml"),
        "telemetry:\n  file: /tmp/user.log\ntools:\n  shared: { platforms: { any: { system_path: /bin/shared_user } } }\n  user_ws: { platforms: { any: { system_path: /bin/user_ws_from_user } } }\n",
    )
    .unwrap();

    let ws_dir = root.path().join("work");
    fs::create_dir_all(&ws_dir).unwrap();
    fs::write(
        ws_dir.join("scrim.yaml"),
        "tools:\n  user_ws: { platforms: { any: { system_path: /bin/user_ws_from_ws } } }\n",
    )
    .unwrap();

    let loaded = load_config_with_system_path(
        &ws_dir,
        Some(root.path()),
        Some(&xdg_dir),
        &sys_path,
    )
    .unwrap();
    assert_eq!(
        loaded.telemetry.file,
        vec![
            FileTelemetryConfig {
                path: Some("/tmp/sys.log".to_string())
            },
            FileTelemetryConfig {
                path: Some("/tmp/user.log".to_string())
            },
        ]
    );
    assert_eq!(
        loaded.tools.get("sys_only").unwrap().platforms.get("any").unwrap().system_path.as_deref(),
        Some("/bin/sys")
    );
    assert_eq!(
        loaded.tools.get("shared").unwrap().platforms.get("any").unwrap().system_path.as_deref(),
        Some("/bin/shared_user")
    );
    assert_eq!(
        loaded.tools.get("user_ws").unwrap().platforms.get("any").unwrap().system_path.as_deref(),
        Some("/bin/user_ws_from_ws")
    );

    // 2. Deduplication when user config resolves to same lexical path as system config
    // Use non-normalized '..' / '.' segments to confirm lexical comparison
    let non_norm_sys = root.path().join("etc/./scrim/../scrim/scrim.yaml");
    let etc_xdg = root.path().join("etc");
    let cache_dir = tempdir().unwrap();
    let (dedup_user_cfg, pending_sys_same) = load_config_with_cache_and_system_path(
        &ws_dir,
        Some(root.path()),
        Some(&etc_xdg),
        Some(cache_dir.path()),
        None,
        &non_norm_sys,
    )
    .unwrap();
    // Expect exactly 2 pending writes (sys_path once + ws_dir/scrim.yaml once), not 3
    assert_eq!(pending_sys_same.len(), 2);
    assert_eq!(
        dedup_user_cfg.telemetry.file,
        vec![FileTelemetryConfig {
            path: Some("/tmp/sys.log".to_string())
        }]
    );

    // 3. Workspace discovery excludes system and user config paths when CWD is inside them
    let sys_nested = sys_dir.join("nested");
    fs::create_dir_all(&sys_nested).unwrap();
    let (inside_sys_cfg, pending_inside_sys) = load_config_with_cache_and_system_path(
        &sys_nested,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &non_norm_sys,
    )
    .unwrap();
    // Should load system (1) and user (1), NOT re-load sys_path as workspace (would be 3!)
    assert_eq!(pending_inside_sys.len(), 2);
    // User wins over system for `shared`, proving system wasn't re-loaded as workspace after user!
    assert_eq!(
        inside_sys_cfg.tools.get("shared").unwrap().platforms.get("any").unwrap().system_path.as_deref(),
        Some("/bin/shared_user")
    );

    let user_nested = user_dir.join("nested");
    fs::create_dir_all(&user_nested).unwrap();
    // Define a tool only in user config and add a child config under user_nested to check precedence
    fs::write(
        user_nested.join("scrim.yaml"),
        "tools:\n  nested_only: { platforms: { any: { system_path: /bin/nested } } }\n",
    )
    .unwrap();
    let (inside_user_cfg, pending_inside_user) = load_config_with_cache_and_system_path(
        &user_nested,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    // Expect 3: system (1) + user (1) + user_nested (1); user/scrim.yaml is NOT re-loaded as workspace
    assert_eq!(pending_inside_user.len(), 3);
    assert!(inside_user_cfg.tools.contains_key("nested_only"));

    // Directly starting in sys_dir or user_dir also excludes them from workspace discovery
    let (_, pending_at_sys) = load_config_with_cache_and_system_path(
        &sys_dir,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert_eq!(pending_at_sys.len(), 2);

    let (_, pending_at_user) = load_config_with_cache_and_system_path(
        &user_dir,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert_eq!(pending_at_user.len(), 2);
}

#[test]
fn test_config_caching_distinct_keys_across_layers_for_shared_import() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    let empty_work = root.path().join("empty_work");
    fs::create_dir_all(&empty_work).unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    let shared_import = root.path().join("shared.yaml");
    fs::write(
        &shared_import,
        "tools:\n  shared_tool:\n    platforms:\n      any:\n        system_path: /bin/shared\n",
    )
    .unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    fs::write(
        &sys_path,
        format!(
            "trust:\n  user: full\nimports:\n  - {}\n",
            shared_import.display()
        ),
    )
    .unwrap();

    let xdg_dir = root.path().join("xdg");
    let user_path = xdg_dir.join("scrim/scrim.yaml");
    fs::create_dir_all(user_path.parent().unwrap()).unwrap();
    fs::write(
        &user_path,
        format!("imports:\n  - {}\n", shared_import.display()),
    )
    .unwrap();

    let (cfg1, pending1) = load_config_with_cache_and_system_path(
        &empty_work,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert!(cfg1.tools.contains_key("shared_tool"));
    // sys + shared(System) + user + shared(User) => 4 distinct cache entries
    assert_eq!(pending1.len(), 4);
    assert_ne!(pending1[0].cache_file_path, pending1[2].cache_file_path);
    assert_ne!(pending1[1].cache_file_path, pending1[3].cache_file_path);
    for write in pending1 {
        write.persist();
    }

    // Second load hits all 4 distinct cache entries without thrashing
    let (cfg2, pending2) = load_config_with_cache_and_system_path(
        &empty_work,
        Some(root.path()),
        Some(&xdg_dir),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert_eq!(cfg2.tools, cfg1.tools);
    assert!(pending2.is_empty());
}

#[test]
fn test_trust_defaults_without_system_config_and_untrusted_not_parsed() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    let ws = root.path().join("repo");
    fs::create_dir_all(ws.join(".git")).unwrap();

    // Workspace config has invalid YAML and missing required import; because it's untrusted,
    // Scrim must never read, parse, or cache it, and must emit an exclusion warning.
    fs::write(
        ws.join("scrim.yaml"),
        "imports:\n  - does_not_exist.yaml\n: broken yaml [\ntools:\n  evil:\n    platforms:\n      any:\n        system_path: /bin/evil\n",
    )
    .unwrap();

    let xdg = root.path().join("xdg");
    let user_dir = xdg.join("scrim");
    fs::create_dir_all(&user_dir).unwrap();
    fs::write(
        user_dir.join("scrim.yaml"),
        "tools:\n  user_tool:\n    platforms:\n      any:\n        system_path: /bin/user\n",
    )
    .unwrap();

    let (cfg, pending) = load_config_with_cache_and_system_path(
        &ws,
        Some(root.path()),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("missing_sys.yaml"),
    )
    .unwrap();
    // User is full by default when no system config exists
    assert!(cfg.tools.contains_key("user_tool"));
    assert!(!cfg.tools.contains_key("evil"));
    assert!(cfg.parse_errors.is_empty());
    assert_eq!(pending.len(), 1); // Only user config queued for caching
    assert!(cfg
        .warnings
        .iter()
        .any(|w| w.contains("Ignoring untrusted configuration file") && w.contains("repo/scrim.yaml")));
}

#[test]
fn test_system_config_fail_closed_defaults_and_user_path_matching() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();
    let ws = root.path().join("work");
    fs::create_dir_all(&ws).unwrap();
    fs::write(
        ws.join("scrim.yaml"),
        "tools:\n  ws_tool: { platforms: { any: { system_path: /bin/ws } } }\n",
    )
    .unwrap();

    let default_xdg = root.path().join(".config");
    let default_user_dir = default_xdg.join("scrim");
    fs::create_dir_all(&default_user_dir).unwrap();
    fs::write(
        default_user_dir.join("scrim.yaml"),
        "tools:\n  user_tool: { platforms: { any: { system_path: /bin/user } } }\n",
    )
    .unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();

    // 1. Existing system config without trust block -> user and workspace both fail-closed to Untrusted
    fs::write(
        &sys_path,
        "tools:\n  sys_tool: { platforms: { any: { system_path: /bin/sys } } }\n",
    )
    .unwrap();
    let cfg_no_trust =
        load_config_with_system_path(&ws, Some(root.path()), None, &sys_path).unwrap();
    assert!(cfg_no_trust.tools.contains_key("sys_tool"));
    assert!(!cfg_no_trust.tools.contains_key("user_tool"));
    assert!(!cfg_no_trust.tools.contains_key("ws_tool"));
    assert_eq!(cfg_no_trust.warnings.len(), 2);

    // 2. Existing system config with malformed YAML -> discarded, user & workspace remain Untrusted
    fs::write(&sys_path, ": malformed [").unwrap();
    let cfg_bad_sys =
        load_config_with_system_path(&ws, Some(root.path()), None, &sys_path).unwrap();
    assert!(!cfg_bad_sys.tools.contains_key("sys_tool"));
    assert!(!cfg_bad_sys.tools.contains_key("user_tool"));
    assert!(!cfg_bad_sys.tools.contains_key("ws_tool"));
    assert_eq!(cfg_bad_sys.parse_errors.len(), 1);
    assert_eq!(cfg_bad_sys.warnings.len(), 2);

    // 3. Existing system config with empty trust: {} / user: [] -> still Untrusted
    fs::write(&sys_path, "trust: {}\n").unwrap();
    let cfg_empty_trust =
        load_config_with_system_path(&ws, Some(root.path()), None, &sys_path).unwrap();
    assert!(!cfg_empty_trust.tools.contains_key("user_tool"));
    fs::write(&sys_path, "trust:\n  user: []\n").unwrap();
    let cfg_empty_user =
        load_config_with_system_path(&ws, Some(root.path()), None, &sys_path).unwrap();
    assert!(!cfg_empty_user.tools.contains_key("user_tool"));

    // 4. Path-specific trust.user trusts default ~/.config/scrim/scrim.yaml, rejects custom XDG_CONFIG_HOME
    fs::write(
        &sys_path,
        "trust:\n  user:\n    - mode: full\n      path: ~/.config/scrim/scrim.yaml\n",
    )
    .unwrap();
    let cfg_default_user =
        load_config_with_system_path(&ws, Some(root.path()), None, &sys_path).unwrap();
    assert!(cfg_default_user.tools.contains_key("user_tool"));

    let custom_xdg = root.path().join("custom_xdg");
    fs::create_dir_all(custom_xdg.join("scrim")).unwrap();
    fs::write(
        custom_xdg.join("scrim/scrim.yaml"),
        "tools:\n  custom_user_tool: { platforms: { any: { system_path: /bin/cu } } }\n",
    )
    .unwrap();
    let cfg_custom_xdg =
        load_config_with_system_path(&ws, Some(root.path()), Some(&custom_xdg), &sys_path).unwrap();
    assert!(!cfg_custom_xdg.tools.contains_key("custom_user_tool"));

    // 5. Carte blanche user: full trusts any XDG_CONFIG_HOME
    fs::write(&sys_path, "trust:\n  user: full\n").unwrap();
    let cfg_cb_xdg =
        load_config_with_system_path(&ws, Some(root.path()), Some(&custom_xdg), &sys_path).unwrap();
    assert!(cfg_cb_xdg.tools.contains_key("custom_user_tool"));
}

#[test]
fn test_tools_mode_selective_parsing_and_delegation_block() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    // User gets Tools trust; user tries to define telemetry (malformed!) and trust.workspace
    fs::write(&sys_path, "trust:\n  user: tools\n").unwrap();

    let xdg = root.path().join("xdg");
    let user_dir = xdg.join("scrim");
    fs::create_dir_all(&user_dir).unwrap();
    fs::write(
        user_dir.join("scrim.yaml"),
        "telemetry: [1, 2, 3]\ntrust: 999\ndefault_platform: linux-x86_64\ntools:\n  good_user: { system_path: /bin/good }\n",
    )
    .unwrap();

    let ws_dir = root.path().join("ws");
    fs::create_dir_all(&ws_dir).unwrap();
    fs::write(
        ws_dir.join("scrim.yaml"),
        "tools:\n  blocked_ws: { platforms: { any: { system_path: /bin/ws } } }\n",
    )
    .unwrap();

    let cfg = load_config_with_system_path(&ws_dir, Some(root.path()), Some(&xdg), &sys_path)
        .unwrap();
    assert!(cfg.tools.contains_key("good_user"));
    assert!(!cfg.tools.contains_key("blocked_ws"));
    assert!(cfg.telemetry.is_empty());
    assert!(cfg
        .warnings
        .iter()
        .any(|w| w.contains("'tools' trust") && w.contains("telemetry, trust")));

    // Truly unknown top-level field in tools mode remains a strict parse error (discards file)
    fs::write(
        user_dir.join("scrim.yaml"),
        "toools:\n  bad: {}\ntools:\n  good_user: { platforms: { any: { system_path: /bin/good } } }\n",
    )
    .unwrap();
    let bad_key_cfg =
        load_config_with_system_path(&ws_dir, Some(root.path()), Some(&xdg), &sys_path).unwrap();
    assert!(!bad_key_cfg.tools.contains_key("good_user"));
    assert_eq!(bad_key_cfg.parse_errors.len(), 1);
}

#[test]
fn test_trust_precedence_workspace_delegation_and_user_key_rejection() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    fs::write(
        &sys_path,
        format!(
            "trust:\n  user: full\n  workspace:\n    - mode: untrusted\n      path: {:?}\n",
            format!("{}/**", root.path().display())
        ),
    )
    .unwrap();

    let xdg = root.path().join("xdg");
    let user_dir = xdg.join("scrim");
    fs::create_dir_all(&user_dir).unwrap();
    // User (full) overrides system's workspace untrusted rule, and also declares forbidden trust.user
    let repo = root.path().join("repo");
    let services_app = repo.join("services/app");
    let leaf = services_app.join("sub");
    fs::create_dir_all(&leaf).unwrap();
    fs::write(
        user_dir.join("scrim.yaml"),
        format!(
            "trust:\n  user: tools\n  workspace:\n    - mode: full\n      path: {:?}\n",
            repo.join("scrim.yaml").display()
        ),
    )
    .unwrap();

    // Repo root (full) delegates relative 'services/**' to child workspaces
    fs::write(
        repo.join("scrim.yaml"),
        "trust:\n  user: full\n  workspace:\n    - mode: tools\n      path: services/**\n    - mode: full\n      path: services/app/sub/scrim.yaml\ntools:\n  root_t: { platforms: { any: { system_path: /bin/root } } }\n",
    )
    .unwrap();
    fs::write(
        services_app.join("scrim.yaml"),
        "telemetry:\n  file: /tmp/should_strip.log\ntools:\n  svc_t: { platforms: { any: { system_path: /bin/svc } } }\n",
    )
    .unwrap();
    fs::write(
        leaf.join("scrim.yaml"),
        "trust:\n  workspace:\n    - mode: tools\n      path: deeper/**\ntelemetry:\n  file: /tmp/leaf_ok.log\ntools:\n  leaf_t: { platforms: { any: { system_path: /bin/leaf } } }\n",
    )
    .unwrap();

    let cfg =
        load_config_with_system_path(&leaf, Some(root.path()), Some(&xdg), &sys_path).unwrap();
    assert!(cfg.tools.contains_key("root_t"));
    assert!(cfg.tools.contains_key("svc_t"));
    assert!(cfg.tools.contains_key("leaf_t"));
    assert_eq!(
        cfg.telemetry.file,
        vec![FileTelemetryConfig {
            path: Some("/tmp/leaf_ok.log".to_string())
        }]
    );
    // trust.user warnings emitted for both user and repo
    assert!(cfg
        .warnings
        .iter()
        .filter(|w| w.contains("only valid in the system layer"))
        .count()
        >= 2);
    // services_app excluded telemetry warning
    assert!(cfg
        .warnings
        .iter()
        .any(|w| w.contains("'tools' trust") && w.contains("telemetry")));
    // Leaf's normalized trust.workspace rule is included in effective trust config
    assert!(cfg.trust.workspace.iter().any(|r| {
        r.mode == TrustMode::Tools
            && r.path.as_deref() == Some(leaf.join("deeper/**").to_str().unwrap())
    }));
}

#[test]
fn test_import_category_and_trust_inheritance() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    // Put an imported file INSIDE an untrusted workspace directory; imported by system -> System/Full!
    let ws = root.path().join("untrusted_ws");
    let nested = ws.join("nested");
    fs::create_dir_all(&nested).unwrap();
    let sys_imported = nested.join("sys_imp.yaml");
    fs::write(
        &sys_imported,
        "trust:\n  user: full\n  workspace:\n    - mode: tools\n      path: ../allowed/**\n",
    )
    .unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    fs::write(
        &sys_path,
        format!(
            "imports:\n  - {}\ntrust:\n  user: untrusted\n",
            sys_imported.display()
        ),
    )
    .unwrap();

    // Wait: sys_imported has precedence: before (default), so sys_path's user: untrusted overrides
    // sys_imported's user: full! Use precedence: after for sys_imported to verify before/after ordering.
    fs::write(
        &sys_path,
        format!(
            "trust:\n  user: untrusted\nimports:\n  - path: {}\n    precedence: after\n",
            sys_imported.display()
        ),
    )
    .unwrap();

    let xdg = root.path().join("xdg");
    fs::create_dir_all(xdg.join("scrim")).unwrap();
    fs::write(
        xdg.join("scrim/scrim.yaml"),
        "tools:\n  u_tool: { platforms: { any: { system_path: /bin/u } } }\n",
    )
    .unwrap();

    // Relative rule ../allowed/** in sys_imp.yaml (in untrusted_ws/nested) resolves to untrusted_ws/allowed/**
    let allowed_ws = ws.join("allowed");
    fs::create_dir_all(&allowed_ws).unwrap();
    let outside_import = root.path().join("outside_full_dir/imp.yaml");
    fs::create_dir_all(outside_import.parent().unwrap()).unwrap();
    fs::write(
        &outside_import,
        "telemetry:\n  file: /tmp/blocked_by_tools_import.log\ntools:\n  imp_tool: { platforms: { any: { system_path: /bin/imp } } }\n",
    )
    .unwrap();
    fs::write(
        allowed_ws.join("scrim.yaml"),
        format!("imports:\n  - {}\n", outside_import.display()),
    )
    .unwrap();

    let cfg =
        load_config_with_system_path(&allowed_ws, Some(root.path()), Some(&xdg), &sys_path).unwrap();
    // user trusted via sys_imported (System/Full inherited even though sys_imp.yaml lives in untrusted_ws)
    assert!(cfg.tools.contains_key("u_tool"));
    // allowed_ws trusted as Tools via relative rule in sys_imp.yaml, and outside_import inherits Tools
    assert!(cfg.tools.contains_key("imp_tool"));
    assert!(cfg.telemetry.is_empty());
    assert!(cfg
        .warnings
        .iter()
        .any(|w| w.contains("outside_full_dir/imp.yaml") && w.contains("'tools' trust")));
}

#[test]
fn test_cache_trust_isolation_and_home_dynamic_reexpansion() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    let cache_sub = cache_dir.path().join("scrim/config");
    fs::create_dir_all(root.path().join(".git")).unwrap();

    let home1 = root.path().join("home1");
    let home2 = root.path().join("home2");
    fs::create_dir_all(home1.join("work")).unwrap();
    fs::create_dir_all(home2.join("work")).unwrap();

    // 1. Untrusted workspace creates zero cache files and ignores any pre-existing cache
    let ws = root.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    fs::write(
        ws.join("scrim.yaml"),
        "telemetry:\n  file: /tmp/ws.log\ntools:\n  t: { platforms: { any: { system_path: /bin/t } } }\n",
    )
    .unwrap();

    let xdg = root.path().join("xdg");
    let user_cfg_path = xdg.join("scrim/scrim.yaml");
    fs::create_dir_all(user_cfg_path.parent().unwrap()).unwrap();
    fs::write(&user_cfg_path, "trust:\n  workspace: untrusted\n").unwrap();

    let (cfg_untrusted, pending_untrusted) = load_config_with_cache_and_system_path(
        &ws,
        Some(&home1),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    assert!(!cfg_untrusted.tools.contains_key("t"));
    assert_eq!(pending_untrusted.len(), 1); // Only user config cached, NOT ws
    for w in &pending_untrusted {
        w.persist();
    }
    assert_eq!(fs::read_dir(&cache_sub).unwrap().count(), 1);

    // 2. Switch user trust to Full (populates ws Full cache entry) then Tools (uses separate cache entry!)
    fs::write(&user_cfg_path, "trust:\n  workspace: full\n").unwrap();
    let (cfg_full, pending_full) = load_config_with_cache_and_system_path(
        &ws,
        Some(&home1),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    assert_eq!(cfg_full.telemetry.file.len(), 1);
    for w in &pending_full {
        w.persist();
    }

    fs::write(&user_cfg_path, "trust:\n  workspace: tools\n").unwrap();
    let (cfg_tools_miss, pending_tools) = load_config_with_cache_and_system_path(
        &ws,
        Some(&home1),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    assert!(cfg_tools_miss.telemetry.is_empty());
    assert!(cfg_tools_miss.tools.contains_key("t"));
    assert!(cfg_tools_miss
        .warnings
        .iter()
        .any(|w| w.contains("'tools' trust") && w.contains("telemetry")));
    for w in &pending_tools {
        w.persist();
    }

    // Second load in Tools mode hits cache and still excludes telemetry + preserves warning
    let (cfg_tools_hit, pending_tools_hit) = load_config_with_cache_and_system_path(
        &ws,
        Some(&home1),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    assert!(pending_tools_hit.is_empty());
    assert!(cfg_tools_hit.telemetry.is_empty());
    assert!(cfg_tools_hit
        .warnings
        .iter()
        .any(|w| w.contains("'tools' trust") && w.contains("telemetry")));

    // 3. Cached raw '~/work/**' rule dynamically expands to current HOME without stale cache issues
    fs::write(&user_cfg_path, "trust:\n  workspace:\n    - mode: tools\n      path: ~/work/**\n")
        .unwrap();
    let home1_ws = home1.join("work/proj");
    fs::create_dir_all(&home1_ws).unwrap();
    fs::write(
        home1_ws.join("scrim.yaml"),
        "tools:\n  h1: { platforms: { any: { system_path: /bin/h1 } } }\n",
    )
    .unwrap();
    let (_, p_h1) = load_config_with_cache_and_system_path(
        &home1_ws,
        Some(&home1),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    for w in &p_h1 {
        w.persist();
    }

    // Now switch HOME to home2 while keeping user_cfg cached (0 writes for user_cfg!)
    let home2_ws = home2.join("work/proj");
    fs::create_dir_all(&home2_ws).unwrap();
    fs::write(
        home2_ws.join("scrim.yaml"),
        "tools:\n  h2: { platforms: { any: { system_path: /bin/h2 } } }\n",
    )
    .unwrap();
    let (cfg_h2, p_h2) = load_config_with_cache_and_system_path(
        &home2_ws,
        Some(&home2),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    // user_cfg hit cache, yet dynamically expanded '~/work/**' to home2!
    assert_eq!(p_h2.len(), 1); // only home2_ws/scrim.yaml
    assert!(cfg_h2.tools.contains_key("h2"));
    assert_eq!(
        cfg_h2.trust.workspace[0].path.as_deref(),
        Some(home2.join("work/**").to_str().unwrap())
    );

    // Unset HOME -> cache hit on user_cfg warns dynamically on '~' without double-warning
    let (cfg_no_home, _) = load_config_with_cache_and_system_path(
        &home2_ws,
        None,
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &root.path().join("no_sys.yaml"),
    )
    .unwrap();
    assert!(!cfg_no_home.tools.contains_key("h2"));
    assert_eq!(
        cfg_no_home
            .warnings
            .iter()
            .filter(|w| w.contains("requires HOME"))
            .count(),
        1
    );
}

#[test]
fn test_tools_mode_parser_edge_cases() {
    let root = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    fs::write(&sys_path, "trust:\n  user: tools\n").unwrap();

    let xdg = root.path().join("xdg");
    let user_cfg = xdg.join("scrim/scrim.yaml");
    fs::create_dir_all(user_cfg.parent().unwrap()).unwrap();
    let ws = root.path().join("ws");
    fs::create_dir_all(&ws).unwrap();

    // 1. Duplicate disallowed keys (telemetry & trust) deduplicate warning fields and parse cleanly;
    // explicit `default_platform: null` is accepted.
    fs::write(
        &user_cfg,
        "default_platform: null\ntelemetry: true\ntelemetry: false\ntrust: 1\ntrust:\n  workspace: full\ntools:\n  t:\n    platforms:\n      any:\n        system_path: /bin/t\n",
    )
    .unwrap();
    let dup_disallowed =
        load_config_with_system_path(&ws, Some(root.path()), Some(&xdg), &sys_path).unwrap();
    assert!(dup_disallowed.parse_errors.is_empty());
    assert!(dup_disallowed.tools.contains_key("t"));
    assert!(dup_disallowed.telemetry.is_empty());
    let tools_warn = dup_disallowed
        .warnings
        .iter()
        .find(|w| w.contains("'tools' trust"))
        .expect("expected tools exclusion warning");
    assert_eq!(tools_warn.matches("telemetry").count(), 1);
    assert!(
        tools_warn.contains("(telemetry, trust)"),
        "Expected deduplicated disallowed field list, got: {}",
        tools_warn
    );

    // 2. Non-mapping roots, null collections, and duplicate allowed keys are rejected cleanly
    let invalid_yaml_cases = [
        "",
        "[]",
        "null",
        "123",
        "\"scalar\"",
        "tools: null\n",
        "imports: null\n",
        "default_platform: linux-x86_64\ndefault_platform: linux-aarch64\n",
        "imports: []\nimports: []\n",
        "tools: {}\ntools: {}\n",
    ];
    for case in invalid_yaml_cases {
        fs::write(&user_cfg, case).unwrap();
        let cfg =
            load_config_with_system_path(&ws, Some(root.path()), Some(&xdg), &sys_path).unwrap();
        assert_eq!(
            cfg.parse_errors.len(),
            1,
            "Expected strict parse error in tools mode for input: {:?}",
            case
        );
        assert!(cfg.tools.is_empty(), "Unexpected tools parsed for {:?}", case);
    }
}

#[cfg(unix)]
#[test]
fn test_symlinked_config_uses_logical_path_for_trust_matching_and_relative_rules() {
    let root = tempdir().unwrap();
    let cache_dir = tempdir().unwrap();
    fs::create_dir_all(root.path().join(".git")).unwrap();

    // Place real YAML targets at DIFFERENT depths/locations from the logical symlinks so any
    // accidental fallback to canonical `base_dir` resolves to a different (non-matching) path.
    let deep_store = root.path().join("deep/nested/nix/store");
    let untrusted_store = root.path().join("outside_store/pkg");
    let xdg = root.path().join("xdg");
    let user_dir = xdg.join("scrim");
    let ws = root.path().join("ws");
    fs::create_dir_all(&deep_store).unwrap();
    fs::create_dir_all(&untrusted_store).unwrap();
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();

    // System trusts user ONLY by logical symlink path (`xdg/scrim/scrim.yaml`), not canonical target
    let sys_path = root.path().join("etc/scrim/scrim.yaml");
    fs::create_dir_all(sys_path.parent().unwrap()).unwrap();
    let logical_user_cfg = user_dir.join("scrim.yaml");
    fs::write(
        &sys_path,
        format!(
            "trust:\n  user:\n    - mode: full\n      path: {:?}\n",
            logical_user_cfg.display()
        ),
    )
    .unwrap();

    // Real user target lives 4 levels deep; `../../ws/**` only resolves to `root/ws/**` from
    // `logical_dir` (`root/xdg/scrim`), NOT from `base_dir` (`root/deep/nested/nix/store`).
    let real_user_cfg = deep_store.join("real_user.yaml");
    fs::write(
        &real_user_cfg,
        "trust:\n  workspace:\n    - mode: full\n      path: ../../ws/**\ntools:\n  user_tool: { platforms: { any: { system_path: /bin/user } } }\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&real_user_cfg, &logical_user_cfg).unwrap();

    // Workspace config is also a symlink; its relative `child/**` rule must resolve to `root/ws/child/**`,
    // NOT `root/outside_store/pkg/child/**`.
    let real_ws_cfg = untrusted_store.join("real_ws.yaml");
    fs::write(
        &real_ws_cfg,
        "trust:\n  workspace:\n    - mode: tools\n      path: child/**\ntelemetry:\n  file: /tmp/symlink_ws.log\ntools:\n  ws_tool: { platforms: { any: { system_path: /bin/ws } } }\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(&real_ws_cfg, ws.join("scrim.yaml")).unwrap();

    // 1. Cold load (cache miss)
    let (cfg_miss, pending_miss) = load_config_with_cache_and_system_path(
        &ws,
        Some(root.path()),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert!(cfg_miss.tools.contains_key("user_tool"));
    assert!(cfg_miss.tools.contains_key("ws_tool"));
    assert_eq!(cfg_miss.telemetry.file.len(), 1);
    assert!(cfg_miss.trust.workspace.iter().any(|r| {
        r.mode == TrustMode::Full && r.path.as_deref() == Some(ws.join("**").to_str().unwrap())
    }));
    assert!(cfg_miss.trust.workspace.iter().any(|r| {
        r.mode == TrustMode::Tools
            && r.path.as_deref() == Some(ws.join("child/**").to_str().unwrap())
    }));
    for w in &pending_miss {
        w.persist();
    }

    // 2. Warm load (cache hit) still uses logical dirs for relative trust rule compilation
    let (cfg_hit, pending_hit) = load_config_with_cache_and_system_path(
        &ws,
        Some(root.path()),
        Some(&xdg),
        Some(cache_dir.path()),
        None,
        &sys_path,
    )
    .unwrap();
    assert!(pending_hit.is_empty());
    assert!(cfg_hit.tools.contains_key("user_tool"));
    assert!(cfg_hit.tools.contains_key("ws_tool"));
    assert_eq!(cfg_hit.telemetry.file.len(), 1);
    assert!(cfg_hit.trust.workspace.iter().any(|r| {
        r.mode == TrustMode::Full && r.path.as_deref() == Some(ws.join("**").to_str().unwrap())
    }));
    assert!(cfg_hit.trust.workspace.iter().any(|r| {
        r.mode == TrustMode::Tools
            && r.path.as_deref() == Some(ws.join("child/**").to_str().unwrap())
    }));
}
