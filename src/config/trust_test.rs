use std::borrow::Cow;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use trust::{
    compile_trust_rule, compile_trust_rules, map_macos_system_prefix, normalize_for_matching,
    normalize_lexical_path, ConfigLayer, TrustConfig, TrustMode, TrustPolicy, TrustRule,
};

#[test]
fn test_enum_strings_and_display() {
    assert_eq!(ConfigLayer::System.as_str(), "system");
    assert_eq!(ConfigLayer::User.as_str(), "user");
    assert_eq!(ConfigLayer::Workspace.as_str(), "workspace");
    assert_eq!(ConfigLayer::System.to_string(), "system");
    assert_eq!(ConfigLayer::User.to_string(), "user");
    assert_eq!(ConfigLayer::Workspace.to_string(), "workspace");

    assert_eq!(TrustMode::Full.as_str(), "full");
    assert_eq!(TrustMode::Tools.as_str(), "tools");
    assert_eq!(TrustMode::Untrusted.as_str(), "untrusted");
    assert_eq!(TrustMode::Full.to_string(), "full");
    assert_eq!(TrustMode::Tools.to_string(), "tools");
    assert_eq!(TrustMode::Untrusted.to_string(), "untrusted");
}

#[test]
fn test_trust_config_deserialization_canonical_and_shorthands() {
    let canonical_yaml = r#"
user:
  - mode: full
workspace:
  - mode: tools
    path: ~/work/**
  - mode: untrusted
    path: ~/work/vendor/**
"#;
    let parsed: TrustConfig = serde_yaml::from_str(canonical_yaml).unwrap();
    assert_eq!(
        parsed.user,
        vec![TrustRule {
            mode: TrustMode::Full,
            path: None,
        }]
    );
    assert_eq!(
        parsed.workspace,
        vec![
            TrustRule {
                mode: TrustMode::Tools,
                path: Some("~/work/**".to_string()),
            },
            TrustRule {
                mode: TrustMode::Untrusted,
                path: Some("~/work/vendor/**".to_string()),
            },
        ]
    );
    assert!(!parsed.is_empty());

    // Scalar shorthands
    let scalar_yaml = "user: tools\nworkspace: untrusted\n";
    let scalar: TrustConfig = serde_yaml::from_str(scalar_yaml).unwrap();
    assert_eq!(
        scalar.user,
        vec![TrustRule {
            mode: TrustMode::Tools,
            path: None,
        }]
    );
    assert_eq!(
        scalar.workspace,
        vec![TrustRule {
            mode: TrustMode::Untrusted,
            path: None,
        }]
    );

    // Single-object shorthand (with and without path)
    let single_obj_yaml = "workspace:\n  mode: tools\n  path: /work/**\n";
    let single_obj: TrustConfig = serde_yaml::from_str(single_obj_yaml).unwrap();
    assert!(single_obj.user.is_empty());
    assert_eq!(
        single_obj.workspace,
        vec![TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/**".to_string()),
        }]
    );

    let single_obj_cb: TrustConfig =
        serde_yaml::from_str("workspace: { mode: tools }\n").unwrap();
    assert_eq!(
        single_obj_cb.workspace,
        vec![TrustRule {
            mode: TrustMode::Tools,
            path: None,
        }]
    );

    // Empty mapping and empty lists
    let empty_map: TrustConfig = serde_yaml::from_str("{}").unwrap();
    assert!(empty_map.is_empty());

    let empty_lists: TrustConfig = serde_yaml::from_str("user: []\nworkspace: []\n").unwrap();
    assert!(empty_lists.is_empty());
}

#[test]
fn test_trust_config_deserialization_rejects_invalid_shapes() {
    let invalid_cases = [
        // Bare null at top level or layer keys
        "",
        "~",
        "user:",
        "workspace:",
        "user: null",
        "workspace: null",
        // Unknown top-level or rule fields
        "system: full",
        "extra: true",
        "workspace:\n  mode: full\n  unknown: 1\n",
        // Duplicate fields
        "user: full\nuser: tools\n",
        "workspace:\n  mode: full\n  mode: tools\n",
        "workspace:\n  mode: full\n  path: /a\n  path: /b\n",
        // Missing mode or invalid mode
        "workspace:\n  path: /work/**\n",
        "user: invalid_mode\n",
        "workspace:\n  - mode: partial\n",
        // Non-string path (null, integer, boolean, seq)
        "workspace:\n  mode: tools\n  path:\n",
        "workspace:\n  mode: tools\n  path: 123\n",
        "workspace:\n  mode: tools\n  path: true\n",
        "workspace:\n  mode: tools\n  path: [/a]\n",
        // Bare scalar inside sequence
        "workspace:\n  - tools\n",
        // Non-mapping trust value
        "true",
        "[]",
        "full",
    ];

    for yaml in invalid_cases {
        let res = serde_yaml::from_str::<TrustConfig>(yaml);
        assert!(
            res.is_err(),
            "Expected deserialization failure for YAML:\n{}",
            yaml
        );
    }
}

#[test]
fn test_trust_config_canonical_serialization_and_merge() {
    let mut base = TrustConfig {
        user: vec![TrustRule {
            mode: TrustMode::Full,
            path: None,
        }],
        workspace: vec![TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/**".to_string()),
        }],
    };
    let higher = TrustConfig {
        user: vec![],
        workspace: vec![TrustRule {
            mode: TrustMode::Untrusted,
            path: Some("/work/vendor/**".to_string()),
        }],
    };
    base.merge(higher);

    let yaml = serde_yaml::to_string(&base).unwrap();
    assert!(yaml.contains("user:\n- mode: full"));
    assert!(!yaml.contains("path: null"));
    assert!(yaml.contains("path: /work/**"));
    assert!(yaml.contains("path: /work/vendor/**"));

    let reparsed: TrustConfig = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(reparsed, base);

    // Canonical serialization omits empty user/workspace fields
    let default_yaml = serde_yaml::to_string(&TrustConfig::default()).unwrap();
    assert_eq!(default_yaml.trim(), "{}");

    let workspace_only = TrustConfig {
        user: vec![],
        workspace: vec![TrustRule {
            mode: TrustMode::Tools,
            path: None,
        }],
    };
    let ws_yaml = serde_yaml::to_string(&workspace_only).unwrap();
    assert!(!ws_yaml.contains("user:"));
    assert!(ws_yaml.contains("workspace:\n- mode: tools"));
}

#[test]
fn test_normalize_lexical_path() {
    assert_eq!(normalize_lexical_path(Path::new("/")), PathBuf::from("/"));
    assert_eq!(
        normalize_lexical_path(Path::new("/../a/./b/../c")),
        PathBuf::from("/a/c")
    );
    assert_eq!(
        normalize_lexical_path(Path::new("/work//sub///scrim.yaml")),
        PathBuf::from("/work/sub/scrim.yaml")
    );
    assert_eq!(
        normalize_lexical_path(Path::new("/a/b/../../..")),
        PathBuf::from("/")
    );
    assert_eq!(normalize_lexical_path(Path::new("")), PathBuf::from("."));
    assert_eq!(normalize_lexical_path(Path::new(".")), PathBuf::from("."));
    assert_eq!(normalize_lexical_path(Path::new("a/..")), PathBuf::from("."));
    assert_eq!(
        normalize_lexical_path(Path::new("../services/**")),
        PathBuf::from("../services/**")
    );
    assert_eq!(
        normalize_lexical_path(Path::new("a/b/../c")),
        PathBuf::from("a/c")
    );
}

#[test]
fn test_compile_and_match_glob_patterns() {
    let base_dir = Path::new("/etc/scrim");
    let home_dir = Path::new("/home/alice");

    // Carte blanche
    let cb = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: None,
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert_eq!(cb.normalized_path, None);
    assert!(cb.matches(Path::new("/anywhere/scrim.yaml")));

    // Exact file path (even if file does not exist)
    let exact = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("/nonexistent/repo/scrim.yaml".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert_eq!(
        exact.normalized_path.as_deref(),
        Some("/nonexistent/repo/scrim.yaml")
    );
    assert!(exact.matches(Path::new("/nonexistent/repo/scrim.yaml")));
    assert!(!exact.matches(Path::new("/nonexistent/repo/sub/scrim.yaml")));
    assert!(!exact.matches(Path::new("/nonexistent/repo/other.yaml")));

    // Recursive ** pattern
    let rec = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/**".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert!(rec.matches(Path::new("/work/scrim.yaml")));
    assert!(rec.matches(Path::new("/work/a/scrim.yaml")));
    assert!(rec.matches(Path::new("/work/a/b/c/scrim.yaml")));
    assert!(!rec.matches(Path::new("/work-other/scrim.yaml")));
    assert!(!rec.matches(Path::new("/other/work/scrim.yaml")));

    // Intermediate /**/ matching zero or more directories
    let mid_rec = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/**/scrim.yaml".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert!(mid_rec.matches(Path::new("/work/scrim.yaml")));
    assert!(mid_rec.matches(Path::new("/work/a/scrim.yaml")));
    assert!(mid_rec.matches(Path::new("/work/a/b/scrim.yaml")));
    assert!(!mid_rec.matches(Path::new("/work/a/other.yaml")));

    // Single-segment * must not cross '/'
    let single_seg = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/*/scrim.yaml".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert!(!single_seg.matches(Path::new("/work/scrim.yaml")));
    assert!(single_seg.matches(Path::new("/work/repo/scrim.yaml")));
    assert!(!single_seg.matches(Path::new("/work/a/b/scrim.yaml")));

    // '/' wildcard matching across any depth
    let root_rec = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/**".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert!(root_rec.matches(Path::new("/scrim.yaml")));
    assert!(root_rec.matches(Path::new("/etc/scrim/scrim.yaml")));
    assert!(root_rec.matches(Path::new("/work/a/b/scrim.yaml")));

    // '?' matches single non-separator character
    let qmark = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/app?/scrim.yaml".to_string()),
        },
        base_dir,
        Some(home_dir),
    )
    .unwrap();
    assert!(qmark.matches(Path::new("/work/app1/scrim.yaml")));
    assert!(!qmark.matches(Path::new("/work/app12/scrim.yaml")));
    assert!(!qmark.matches(Path::new("/work/app/scrim.yaml")));
}

#[test]
fn test_compile_tilde_relative_and_metacharacters() {
    // Tilde expansion
    let tilde_rule = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("~/work/../projects/**".to_string()),
        },
        Path::new("/etc/scrim"),
        Some(Path::new("/home/alice")),
    )
    .unwrap();
    assert_eq!(
        tilde_rule.normalized_path.as_deref(),
        Some("/home/alice/projects/**")
    );
    assert!(tilde_rule.matches(Path::new("/home/alice/projects/foo/scrim.yaml")));
    assert!(!tilde_rule.matches(Path::new("/home/alice/work/foo/scrim.yaml")));

    // Relative path resolved against declaring file's base_dir with '..'
    let rel_rule = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("../services/**".to_string()),
        },
        Path::new("/repo/packages/api"),
        None,
    )
    .unwrap();
    assert_eq!(
        rel_rule.normalized_path.as_deref(),
        Some("/repo/packages/services/**")
    );
    assert!(rel_rule.matches(Path::new("/repo/packages/services/auth/scrim.yaml")));
    assert!(!rel_rule.matches(Path::new("/repo/packages/api/scrim.yaml")));

    // Glob metacharacters inside HOME / base_dir are treated literally, while pattern globs work
    let meta_base = Path::new("/tmp/dir[1]/wild*dir/{braces}/a\\b/repo");
    let meta_rule = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("../services/**".to_string()),
        },
        meta_base,
        Some(Path::new("/home/user[0]")),
    )
    .unwrap();
    assert_eq!(
        meta_rule.normalized_path.as_deref(),
        Some("/tmp/dir[1]/wild*dir/{braces}/a\\b/services/**")
    );
    assert!(meta_rule.matches(Path::new("/tmp/dir[1]/wild*dir/{braces}/a\\b/services/a/scrim.yaml")));
    assert!(!meta_rule.matches(Path::new("/tmp/dir1/wildXdir/braces/a\\b/services/a/scrim.yaml")));

    // Tilde when HOME is "/"
    let root_home_rule = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("~".to_string()),
        },
        meta_base,
        Some(Path::new("/")),
    )
    .unwrap();
    assert_eq!(root_home_rule.normalized_path.as_deref(), Some("/"));
    assert!(root_home_rule.matches(Path::new("/")));
    assert!(!root_home_rule.matches(Path::new("/scrim.yaml")));

    // Also test tilde with metacharacters in HOME and '//' after '~/'
    let meta_home_rule = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("~//work/**".to_string()),
        },
        meta_base,
        Some(Path::new("/home/user[0]")),
    )
    .unwrap();
    assert_eq!(
        meta_home_rule.normalized_path.as_deref(),
        Some("/home/user[0]/work/**")
    );
    assert!(meta_home_rule.matches(Path::new("/home/user[0]/work/scrim.yaml")));
    assert!(!meta_home_rule.matches(Path::new("/home/user0/work/scrim.yaml")));
}

#[test]
fn test_compile_invalid_rules_return_errors_and_warnings() {
    let base_dir = Path::new("/home/alice/.config/scrim");

    // Trailing slash rejected (both subpath and root '/')
    let err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("~/work/".to_string()),
        },
        base_dir,
        Some(Path::new("/home/alice")),
    )
    .unwrap_err();
    assert!(err.contains("trailing '/'"));
    assert!(err.contains("~/work/**"));

    let root_slash_err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/".to_string()),
        },
        base_dir,
        Some(Path::new("/home/alice")),
    )
    .unwrap_err();
    assert!(root_slash_err.contains("trailing '/'"));
    assert!(root_slash_err.contains("/**"));

    // Empty path rejected
    let err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some(String::new()),
        },
        base_dir,
        Some(Path::new("/home/alice")),
    )
    .unwrap_err();
    assert!(err.contains("empty"));

    // '~' without HOME or with empty HOME rejected
    let err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("~/.config/scrim/scrim.yaml".to_string()),
        },
        base_dir,
        None,
    )
    .unwrap_err();
    assert!(err.contains("HOME"));

    let empty_home_tilde = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("~".to_string()),
        },
        base_dir,
        Some(Path::new("")),
    )
    .unwrap_err();
    assert!(empty_home_tilde.contains("HOME"));

    let empty_home_sub = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("~/work/**".to_string()),
        },
        base_dir,
        Some(Path::new("")),
    )
    .unwrap_err();
    assert!(empty_home_sub.contains("HOME"));

    // Invalid glob syntax rejected
    let err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/[unclosed/scrim.yaml".to_string()),
        },
        base_dir,
        Some(Path::new("/home/alice")),
    )
    .unwrap_err();
    assert!(err.contains("Invalid trust glob pattern"));

    // compile_trust_rules retains valid rules and collects warnings for invalid ones (including YAML empty path)
    let parsed_rules: TrustConfig = serde_yaml::from_str(
        "workspace:\n  - mode: tools\n    path: \"\"\n  - mode: tools\n    path: ~/work/\n  - mode: full\n    path: /work/**\n  - mode: tools\n    path: \"~\"\n",
    )
    .unwrap();
    let ctx = Path::new("/etc/scrim/scrim.yaml");
    let (compiled, warnings) =
        compile_trust_rules(&parsed_rules.workspace, base_dir, None, Some(ctx));
    assert_eq!(compiled.len(), 1);
    assert_eq!(compiled[0].mode, TrustMode::Full);
    assert_eq!(compiled[0].normalized_path.as_deref(), Some("/work/**"));
    assert_eq!(warnings.len(), 3);
    assert!(warnings.iter().all(|w| w.contains("/etc/scrim/scrim.yaml")));

    // compile_trust_rules with file_context: None formats warning without file path
    let (compiled_no_ctx, warnings_no_ctx) =
        compile_trust_rules(&parsed_rules.workspace[..1], base_dir, None, None);
    assert!(compiled_no_ctx.is_empty());
    assert_eq!(warnings_no_ctx.len(), 1);
    assert!(!warnings_no_ctx[0].contains(" in '"));
    assert!(warnings_no_ctx[0].contains("Ignoring trust rule."));
}

#[test]
fn test_trust_policy_defaults_and_last_match_wins() {
    // No system config: system -> Full, user -> Full, workspace -> Untrusted
    let no_sys = TrustPolicy::new(false);
    assert_eq!(no_sys.default_mode(ConfigLayer::System), TrustMode::Full);
    assert_eq!(no_sys.default_mode(ConfigLayer::User), TrustMode::Full);
    assert_eq!(
        no_sys.default_mode(ConfigLayer::Workspace),
        TrustMode::Untrusted
    );
    assert_eq!(
        no_sys.evaluate(ConfigLayer::System, Path::new("/etc/scrim/scrim.yaml")),
        TrustMode::Full
    );
    assert_eq!(
        no_sys.evaluate(ConfigLayer::User, Path::new("/home/alice/.config/scrim/scrim.yaml")),
        TrustMode::Full
    );
    assert_eq!(
        no_sys.evaluate(ConfigLayer::Workspace, Path::new("/work/scrim.yaml")),
        TrustMode::Untrusted
    );

    // System config exists: both user and workspace fail-closed to Untrusted
    let mut with_sys = TrustPolicy::new(true);
    assert_eq!(with_sys.default_mode(ConfigLayer::System), TrustMode::Full);
    assert_eq!(
        with_sys.default_mode(ConfigLayer::User),
        TrustMode::Untrusted
    );
    assert_eq!(
        with_sys.default_mode(ConfigLayer::Workspace),
        TrustMode::Untrusted
    );
    assert_eq!(
        with_sys.evaluate(ConfigLayer::User, Path::new("/home/alice/.config/scrim/scrim.yaml")),
        TrustMode::Untrusted
    );

    // Add user and workspace rules and verify last-match-wins across layers
    let base = Path::new("/etc/scrim");
    let home = Path::new("/home/alice");
    let (user_rules, uw) = compile_trust_rules(
        &[TrustRule {
            mode: TrustMode::Full,
            path: Some("~/.config/scrim/scrim.yaml".to_string()),
        }],
        base,
        Some(home),
        None,
    );
    assert!(uw.is_empty());
    with_sys.extend_user_rules(user_rules);

    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::User,
            Path::new("/home/alice/.config/scrim/./scrim.yaml")
        ),
        TrustMode::Full
    );
    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::User,
            Path::new("/tmp/custom-xdg/scrim/scrim.yaml")
        ),
        TrustMode::Untrusted
    );

    // General -> exception -> re-grant exception, then carte blanche override
    let (ws_rules, ww) = compile_trust_rules(
        &[
            TrustRule {
                mode: TrustMode::Tools,
                path: Some("~/work/**".to_string()),
            },
            TrustRule {
                mode: TrustMode::Untrusted,
                path: Some("~/work/vendor/**".to_string()),
            },
            TrustRule {
                mode: TrustMode::Full,
                path: Some("~/work/vendor/internal/scrim.yaml".to_string()),
            },
        ],
        base,
        Some(home),
        None,
    );
    assert!(ww.is_empty());
    with_sys.extend_workspace_rules(ws_rules);

    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::Workspace,
            Path::new("/home/alice/work/app/scrim.yaml")
        ),
        TrustMode::Tools
    );
    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::Workspace,
            Path::new("/home/alice/work/vendor/lib/scrim.yaml")
        ),
        TrustMode::Untrusted
    );
    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::Workspace,
            Path::new("/home/alice/work/vendor/internal/scrim.yaml")
        ),
        TrustMode::Full
    );

    // Export canonical normalized config
    let exported = with_sys.to_effective_trust_config();
    assert_eq!(
        exported.user,
        vec![TrustRule {
            mode: TrustMode::Full,
            path: Some("/home/alice/.config/scrim/scrim.yaml".to_string()),
        }]
    );
    assert_eq!(exported.workspace.len(), 3);
    assert_eq!(
        exported.workspace[0].path.as_deref(),
        Some("/home/alice/work/**")
    );

    // Later carte blanche rule overrides prior path rules
    let (cb_rule, _) = compile_trust_rules(
        &[TrustRule {
            mode: TrustMode::Untrusted,
            path: None,
        }],
        base,
        Some(home),
        None,
    );
    with_sys.extend_workspace_rules(cb_rule);
    assert_eq!(
        with_sys.evaluate(
            ConfigLayer::Workspace,
            Path::new("/home/alice/work/vendor/internal/scrim.yaml")
        ),
        TrustMode::Untrusted
    );
}

#[test]
fn test_non_utf8_paths_handled_safely() {
    let bad_dir = Path::new(OsStr::from_bytes(b"/tmp/bad\xffdir"));
    let bad_home = Path::new(OsStr::from_bytes(b"/home/bad\xffuser"));
    let bad_candidate = Path::new(OsStr::from_bytes(b"/work/bad\xff/./scrim.yaml"));

    // Lexical normalization preserves non-UTF-8 segments cleanly
    assert_eq!(
        normalize_lexical_path(bad_candidate),
        PathBuf::from(OsStr::from_bytes(b"/work/bad\xff/scrim.yaml"))
    );

    // Relative rule against non-UTF-8 base_dir fails gracefully
    let rel_err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("sub/**".to_string()),
        },
        bad_dir,
        None,
    )
    .unwrap_err();
    assert!(rel_err.contains("non-UTF-8"));

    // Tilde rule against non-UTF-8 home_dir fails gracefully
    let home_err = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("~/work/**".to_string()),
        },
        Path::new("/etc/scrim"),
        Some(bad_home),
    )
    .unwrap_err();
    assert!(home_err.contains("non-UTF-8"));

    // Absolute rule ignores non-UTF-8 base_dir, and '..' popping the non-UTF-8 segment succeeds
    let abs_ok = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/work/**".to_string()),
        },
        bad_dir,
        Some(bad_home),
    )
    .unwrap();
    assert_eq!(abs_ok.normalized_path.as_deref(), Some("/work/**"));

    let popped_ok = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("../clean/**".to_string()),
        },
        bad_dir,
        None,
    )
    .unwrap();
    assert_eq!(popped_ok.normalized_path.as_deref(), Some("/tmp/clean/**"));

    // Policy evaluation on non-UTF-8 candidate: non-matching glob falls back to default,
    // matching glob (/work/**) and carte blanche both match safely via bstr without panicking
    let non_matching = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/other/**".to_string()),
        },
        bad_dir,
        Some(bad_home),
    )
    .unwrap();
    let mut policy = TrustPolicy::new(true);
    policy.extend_workspace_rules([non_matching]);
    assert_eq!(
        policy.evaluate(ConfigLayer::Workspace, bad_candidate),
        TrustMode::Untrusted
    );

    policy.extend_workspace_rules([abs_ok]);
    assert_eq!(
        policy.evaluate(ConfigLayer::Workspace, bad_candidate),
        TrustMode::Tools
    );

    let cb = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: None,
        },
        bad_dir,
        None,
    )
    .unwrap();
    policy.extend_workspace_rules([cb]);
    assert_eq!(
        policy.evaluate(ConfigLayer::Workspace, bad_candidate),
        TrustMode::Full
    );
}

#[test]
fn test_fast_path_matchers_exact_equivalence_with_globset() {
    use globset::GlobBuilder;

    let candidates = [
        "/",
        "/scrim.yaml",
        "/work",
        "/work/scrim.yaml",
        "/work/a/scrim.yaml",
        "/work/a/b/scrim.yaml",
        "/work-other/scrim.yaml",
        "/other/work/scrim.yaml",
        "/home/user[0]/work/scrim.yaml",
        "/home/user0/work/scrim.yaml",
        "/home/user[0]/scrim.yaml",
        "/tmp/dir*1/{a}/services/scrim.yaml",
        "/tmp/dir*1/{a}/services/sub/scrim.yaml",
        "/tmp/dirX1/a/services/scrim.yaml",
        "/tmp/**",
        "/tmp/**/scrim.yaml",
        "/tmp/foo/scrim.yaml",
        "/tmp/**/child",
        "/tmp/**/child/scrim.yaml",
        "/tmp/foo/child/scrim.yaml",
        "/work/repo/scrim.yaml",
        "/work/app1/scrim.yaml",
        "/work/app12/scrim.yaml",
        "/work/a/other.yaml",
        "/work/b/scrim.yaml",
        "/work/c/scrim.yaml",
        ".",
        "scrim.yaml",
        "sub/scrim.yaml",
        "sub/a/scrim.yaml",
    ];

    // Each entry: (raw_path, base_dir, home_dir, reference_globset_pattern)
    let cases: &[(&str, &str, Option<&str>, &str)] = &[
        // Exact fast paths (absolute, root ~, metacharacters in HOME/base_dir, literal ** in HOME, relative)
        ("/work/scrim.yaml", "/etc/scrim", None, "/work/scrim.yaml"),
        ("~", "/etc/scrim", Some("/"), "/"),
        (
            "~/work/scrim.yaml",
            "/etc/scrim",
            Some("/home/user[0]"),
            r"/home/user\[0\]/work/scrim.yaml",
        ),
        (
            "services/scrim.yaml",
            "/tmp/dir*1/{a}",
            None,
            r"/tmp/dir\*1/\{a\}/services/scrim.yaml",
        ),
        ("~", "/etc/scrim", Some("/tmp/**"), r"/tmp/\*\*"),
        (
            "~/scrim.yaml",
            "/etc/scrim",
            Some("/tmp/**"),
            r"/tmp/\*\*/scrim.yaml",
        ),
        (".", ".", None, "."),
        ("sub/scrim.yaml", ".", None, "sub/scrim.yaml"),
        // PrefixTree fast paths (/**, /prefix/**, ~/..., relative with root base_dir, literal ** in HOME before child/**)
        ("/**", "/etc/scrim", None, "/**"),
        ("/work/**", "/etc/scrim", None, "/work/**"),
        ("~/work/**", "/etc/scrim", Some("/home/alice"), "/home/alice/work/**"),
        (
            "~/work/**",
            "/etc/scrim",
            Some("/home/user[0]"),
            r"/home/user\[0\]/work/**",
        ),
        (
            "../services/**",
            "/tmp/dir*1/{a}/pkg",
            None,
            r"/tmp/dir\*1/\{a\}/services/**",
        ),
        ("~/child/**", "/etc/scrim", Some("/tmp/**"), r"/tmp/\*\*/child/**"),
        // General glob fallback paths (compiled eagerly for validation, matcher lazily initialized)
        ("/work/*/scrim.yaml", "/etc/scrim", None, "/work/*/scrim.yaml"),
        ("/work/**/scrim.yaml", "/etc/scrim", None, "/work/**/scrim.yaml"),
        ("/work/app?/scrim.yaml", "/etc/scrim", None, "/work/app?/scrim.yaml"),
        ("/work/[a-b]/scrim.yaml", "/etc/scrim", None, "/work/[a-b]/scrim.yaml"),
        ("/work/{a,b}/scrim.yaml", "/etc/scrim", None, "/work/{a,b}/scrim.yaml"),
        ("sub/**", ".", None, "sub/**"),
    ];

    for &(raw_path, base_dir, home_dir, glob_pattern) in cases {
        let compiled = compile_trust_rule(
            &TrustRule {
                mode: TrustMode::Tools,
                path: Some(raw_path.to_string()),
            },
            Path::new(base_dir),
            home_dir.map(Path::new),
        )
        .unwrap_or_else(|e| panic!("Unexpected compile failure for '{}': {}", raw_path, e));

        let reference = GlobBuilder::new(glob_pattern)
            .literal_separator(true)
            .build()
            .unwrap()
            .compile_matcher();

        let cloned = compiled.clone();
        for candidate in candidates {
            let candidate_path = Path::new(candidate);
            let expected = reference.is_match(candidate_path);
            assert_eq!(
                compiled.matches(candidate_path),
                expected,
                "Mismatch for raw_path='{}' (base='{}', home={:?}) on candidate='{}'",
                raw_path,
                base_dir,
                home_dir,
                candidate
            );
            assert_eq!(
                cloned.matches(candidate_path),
                expected,
                "Cloned rule mismatch for raw_path='{}' on candidate='{}'",
                raw_path,
                candidate
            );
        }
    }

    // Confirm invalid glob syntax still fails eagerly inside compile_trust_rule
    let invalid = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Full,
            path: Some("/work/[unclosed/**".to_string()),
        },
        Path::new("/etc/scrim"),
        None,
    );
    assert!(invalid.is_err());
}

#[test]
fn test_map_macos_system_prefix() {
    let mapped_cases = [
        ("/tmp", "/private/tmp"),
        ("/tmp/a/b", "/private/tmp/a/b"),
        ("/var", "/private/var"),
        ("/var/folders/x/scrim.yaml", "/private/var/folders/x/scrim.yaml"),
        ("/etc", "/private/etc"),
        ("/etc/scrim/scrim.yaml", "/private/etc/scrim/scrim.yaml"),
    ];
    for (input, expected) in mapped_cases {
        let res = map_macos_system_prefix(Path::new(input));
        assert!(
            matches!(res, Cow::Owned(_)),
            "Expected Cow::Owned for '{}'",
            input
        );
        assert_eq!(res.as_ref(), Path::new(expected));
    }

    let unchanged_cases = [
        "/private/tmp/a",
        "/private/var/folders/x",
        "/private/etc/scrim/scrim.yaml",
        "/tmp2/a",
        "/var-other/a",
        "/etcetera/a",
        "/Users/alice/work",
        "tmp/relative",
        "/",
    ];
    for input in unchanged_cases {
        let res = map_macos_system_prefix(Path::new(input));
        assert!(
            matches!(res, Cow::Borrowed(_)),
            "Expected Cow::Borrowed for '{}', got {:?}",
            input,
            res
        );
        assert_eq!(res.as_ref(), Path::new(input));
    }
}

#[test]
fn test_macos_system_prefix_trust_policy_behavior() {
    let rules = [
        (
            "exact_single_segment",
            "/var",
            "/etc/scrim",
            None,
            "/var",
            "/var",
            "/private/var",
        ),
        (
            "exact",
            "/var/folders/x/scrim.yaml",
            "/etc/scrim",
            None,
            "/var/folders/x/scrim.yaml",
            "/var/folders/x/scrim.yaml",
            "/private/var/folders/x/scrim.yaml",
        ),
        (
            "reverse_exact",
            "/private/var/folders/x/scrim.yaml",
            "/etc/scrim",
            None,
            "/private/var/folders/x/scrim.yaml",
            "/var/folders/x/scrim.yaml",
            "/private/var/folders/x/scrim.yaml",
        ),
        (
            "prefix_tree_var",
            "/var/folders/x/**",
            "/etc/scrim",
            None,
            "/var/folders/x/**",
            "/var/folders/x/a/scrim.yaml",
            "/private/var/folders/x/a/scrim.yaml",
        ),
        (
            "prefix_tree_tmp",
            "/tmp/**",
            "/etc/scrim",
            None,
            "/tmp/**",
            "/tmp/a/scrim.yaml",
            "/private/tmp/a/scrim.yaml",
        ),
        (
            "reverse_prefix_tree_tmp",
            "/private/tmp/**",
            "/etc/scrim",
            None,
            "/private/tmp/**",
            "/tmp/a/scrim.yaml",
            "/private/tmp/a/scrim.yaml",
        ),
        (
            "prefix_tree_tilde",
            "~/sub/**",
            "/etc/scrim",
            Some("/var/folders/x"),
            "/var/folders/x/sub/**",
            "/var/folders/x/sub/scrim.yaml",
            "/private/var/folders/x/sub/scrim.yaml",
        ),
        (
            "relative_clamped_root",
            "../var/scrim.yaml",
            "/",
            None,
            "/var/scrim.yaml",
            "/var/scrim.yaml",
            "/private/var/scrim.yaml",
        ),
        (
            "glob",
            "/var/folders/*/scrim.yaml",
            "/etc/scrim",
            None,
            "/var/folders/*/scrim.yaml",
            "/var/folders/x/scrim.yaml",
            "/private/var/folders/x/scrim.yaml",
        ),
        (
            "root_tree",
            "/**",
            "/etc/scrim",
            None,
            "/**",
            "/var/folders/x/scrim.yaml",
            "/private/var/folders/x/scrim.yaml",
        ),
    ];

    for (label, raw, base_dir, home_dir, expected_norm, unprefixed, prefixed) in rules {
        let compiled = compile_trust_rule(
            &TrustRule {
                mode: TrustMode::Tools,
                path: Some(raw.to_string()),
            },
            Path::new(base_dir),
            home_dir.map(Path::new),
        )
        .unwrap();

        assert_eq!(
            compiled.to_trust_rule().path.as_deref(),
            Some(expected_norm),
            "Serialized rule path must not inject /private for '{}'",
            label
        );

        let mut policy = TrustPolicy::new(false);
        policy.extend_workspace_rules([compiled.clone()]);

        let reverse_rule = expected_norm.starts_with("/private/");
        if !reverse_rule {
            assert!(compiled.matches(Path::new(unprefixed)), "{}", label);
            assert_eq!(
                policy.evaluate(ConfigLayer::Workspace, Path::new(unprefixed)),
                TrustMode::Tools,
                "{}",
                label
            );
        } else {
            assert!(compiled.matches(Path::new(prefixed)), "{}", label);
            assert_eq!(
                policy.evaluate(ConfigLayer::Workspace, Path::new(prefixed)),
                TrustMode::Tools,
                "{}",
                label
            );
        }

        let target = if reverse_rule { unprefixed } else { prefixed };
        if cfg!(target_os = "macos") {
            assert!(
                compiled.matches(Path::new(target)),
                "Expected macOS equivalence for '{}' on '{}'",
                label,
                target
            );
            assert_eq!(
                policy.evaluate(ConfigLayer::Workspace, Path::new(target)),
                TrustMode::Tools,
                "Expected TrustPolicy macOS equivalence for '{}' on '{}'",
                label,
                target
            );
        } else if label != "root_tree" {
            assert!(
                !compiled.matches(Path::new(target)),
                "Linux must not equate '{}' with '{}'",
                label,
                target
            );
            assert_eq!(
                policy.evaluate(ConfigLayer::Workspace, Path::new(target)),
                TrustMode::Untrusted,
                "Linux TrustPolicy must not equate '{}' with '{}'",
                label,
                target
            );
        }
    }

    // Boundary checks for single-segment Exact (/var) and PrefixTree (/tmp/**)
    let exact_var = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/var".to_string()),
        },
        Path::new("/etc/scrim"),
        None,
    )
    .unwrap();
    assert!(!exact_var.matches(Path::new("/var/a")));
    assert!(!exact_var.matches(Path::new("/private/var/a")));

    let tmp_tree = compile_trust_rule(
        &TrustRule {
            mode: TrustMode::Tools,
            path: Some("/tmp/**".to_string()),
        },
        Path::new("/etc/scrim"),
        None,
    )
    .unwrap();
    assert!(!tmp_tree.matches(Path::new("/tmp")));
    assert!(!tmp_tree.matches(Path::new("/private/tmp")));
    assert!(!tmp_tree.matches(Path::new("/private/tmp2/a/scrim.yaml")));

    // normalize_for_matching applies lexical normalization before macOS prefix mapping
    let dot_norm = normalize_for_matching(Path::new("/foo/../var/./scrim.yaml"));
    let escaped_norm = normalize_for_matching(Path::new("/var/../foo/scrim.yaml"));
    let etc_norm = normalize_for_matching(Path::new("/etc/scrim/scrim.yaml"));
    assert_eq!(escaped_norm, Path::new("/foo/scrim.yaml"));
    if cfg!(target_os = "macos") {
        assert_eq!(dot_norm, Path::new("/private/var/scrim.yaml"));
        assert_eq!(etc_norm, Path::new("/private/etc/scrim/scrim.yaml"));
    } else {
        assert_eq!(dot_norm, Path::new("/var/scrim.yaml"));
        assert_eq!(etc_norm, Path::new("/etc/scrim/scrim.yaml"));
    }
}
