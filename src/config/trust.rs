use globset::{Glob, GlobBuilder, GlobMatcher};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::ffi::OsString;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// Formal configuration layer category in precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigLayer {
    System,
    User,
    Workspace,
}

impl ConfigLayer {
    /// Returns the lowercase canonical name of this layer.
    pub fn as_str(&self) -> &'static str {
        match self {
            ConfigLayer::System => "system",
            ConfigLayer::User => "user",
            ConfigLayer::Workspace => "workspace",
        }
    }
}

impl fmt::Display for ConfigLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Trust mode governing which settings a configuration file may define.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrustMode {
    Full,
    Tools,
    Untrusted,
}

impl TrustMode {
    /// Returns the lowercase canonical name of this trust mode.
    pub fn as_str(&self) -> &'static str {
        match self {
            TrustMode::Full => "full",
            TrustMode::Tools => "tools",
            TrustMode::Untrusted => "untrusted",
        }
    }
}

impl fmt::Display for TrustMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

struct StrictString(String);

impl<'de> Deserialize<'de> for StrictString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct StrictStringVisitor;

        impl<'de> serde::de::Visitor<'de> for StrictStringVisitor {
            type Value = StrictString;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a string")
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(StrictString(v.to_string()))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(StrictString(v))
            }
        }

        deserializer.deserialize_any(StrictStringVisitor)
    }
}

/// Single rule delegating a [`TrustMode`] optionally scoped to a path or glob pattern.
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrustRule {
    pub mode: TrustMode,
    pub path: Option<String>,
}

impl<'de> Deserialize<'de> for TrustRule {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct TrustRuleVisitor;

        impl<'de> serde::de::Visitor<'de> for TrustRuleVisitor {
            type Value = TrustRule;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a trust rule mapping with 'mode' and optional 'path'")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut mode: Option<TrustMode> = None;
                let mut path: Option<String> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "mode" => {
                            if mode.is_some() {
                                return Err(serde::de::Error::duplicate_field("mode"));
                            }
                            mode = Some(map.next_value::<TrustMode>()?);
                        }
                        "path" => {
                            if path.is_some() {
                                return Err(serde::de::Error::duplicate_field("path"));
                            }
                            path = Some(map.next_value::<StrictString>()?.0);
                        }
                        other => {
                            return Err(serde::de::Error::unknown_field(other, &["mode", "path"]));
                        }
                    }
                }

                let mode = mode.ok_or_else(|| serde::de::Error::missing_field("mode"))?;
                Ok(TrustRule { mode, path })
            }
        }

        deserializer.deserialize_any(TrustRuleVisitor)
    }
}

fn deserialize_trust_rules<'de, D>(deserializer: D) -> Result<Vec<TrustRule>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct TrustRulesVisitor;

    impl<'de> serde::de::Visitor<'de> for TrustRulesVisitor {
        type Value = Vec<TrustRule>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str(
                "a trust mode ('full', 'tools', 'untrusted'), a trust rule object, or a sequence of trust rule objects",
            )
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            let mode = TrustMode::deserialize(serde::de::value::StrDeserializer::<E>::new(v))?;
            Ok(vec![TrustRule { mode, path: None }])
        }

        fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            self.visit_str(&v)
        }

        fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::MapAccess<'de>,
        {
            let rule = TrustRule::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
            Ok(vec![rule])
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let mut rules = Vec::new();
            while let Some(rule) = seq.next_element::<TrustRule>()? {
                rules.push(rule);
            }
            Ok(rules)
        }
    }

    deserializer.deserialize_any(TrustRulesVisitor)
}

/// Canonical trust delegation configuration declared under top-level `trust`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TrustConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub user: Vec<TrustRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspace: Vec<TrustRule>,
}

impl TrustConfig {
    /// Returns `true` if no `user` or `workspace` trust rules are configured.
    pub fn is_empty(&self) -> bool {
        self.user.is_empty() && self.workspace.is_empty()
    }

    /// Appends another `TrustConfig`'s rules sequentially to preserve last-match-wins order.
    pub fn merge(&mut self, other: TrustConfig) {
        self.user.extend(other.user);
        self.workspace.extend(other.workspace);
    }
}

impl<'de> Deserialize<'de> for TrustConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct TrustRules(Vec<TrustRule>);

        impl<'de> Deserialize<'de> for TrustRules {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                deserialize_trust_rules(deserializer).map(TrustRules)
            }
        }

        struct TrustConfigVisitor;

        impl<'de> serde::de::Visitor<'de> for TrustConfigVisitor {
            type Value = TrustConfig;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a trust configuration mapping with optional 'user' and 'workspace' keys")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut user: Option<Vec<TrustRule>> = None;
                let mut workspace: Option<Vec<TrustRule>> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "user" => {
                            if user.is_some() {
                                return Err(serde::de::Error::duplicate_field("user"));
                            }
                            user = Some(map.next_value::<TrustRules>()?.0);
                        }
                        "workspace" => {
                            if workspace.is_some() {
                                return Err(serde::de::Error::duplicate_field("workspace"));
                            }
                            workspace = Some(map.next_value::<TrustRules>()?.0);
                        }
                        other => {
                            return Err(serde::de::Error::unknown_field(
                                other,
                                &["user", "workspace"],
                            ));
                        }
                    }
                }

                Ok(TrustConfig {
                    user: user.unwrap_or_default(),
                    workspace: workspace.unwrap_or_default(),
                })
            }
        }

        deserializer.deserialize_any(TrustConfigVisitor)
    }
}

fn push_lexical_components(
    path: &Path,
    from_prefix: bool,
    has_root: &mut bool,
    parts: &mut Vec<(OsString, bool)>,
) {
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                *has_root = false;
                parts.clear();
                parts.push((prefix.as_os_str().to_os_string(), from_prefix));
            }
            Component::RootDir => {
                *has_root = true;
                parts.clear();
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some((last, _)) = parts.last() {
                    if last != ".." {
                        parts.pop();
                        continue;
                    }
                }
                if !*has_root {
                    parts.push((OsString::from(".."), from_prefix));
                }
            }
            Component::Normal(seg) => {
                parts.push((seg.to_os_string(), from_prefix));
            }
        }
    }
}

fn build_path_from_parts(has_root: bool, parts: &[(OsString, bool)]) -> PathBuf {
    let mut out = PathBuf::new();
    if has_root {
        out.push("/");
    }
    for (seg, _) in parts {
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Normalizes a path purely lexically without filesystem access or symlink dereferencing.
///
/// Collapses `.` and `..` segments (clamping `..` at `/` for absolute paths) and removes
/// redundant separators.
pub fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut has_root = false;
    let mut parts = Vec::new();
    push_lexical_components(path, false, &mut has_root, &mut parts);
    build_path_from_parts(has_root, &parts)
}

/// Maps macOS's built-in root system symlinks (`/tmp`, `/var`, `/etc`) to their
/// `/private/...` equivalents purely lexically (no filesystem syscalls).
///
/// Expects a lexically normalized input path. Only rooted paths whose first component is
/// literally `tmp`, `var`, or `etc` are rewritten; `/private/...`, sibling names (`/tmp2`,
/// `/var-other`), and relative paths are returned borrowed without allocation.
pub fn map_macos_system_prefix(path: &Path) -> Cow<'_, Path> {
    let mut comps = path.components();
    if matches!(comps.next(), Some(Component::RootDir)) {
        if let Some(Component::Normal(first)) = comps.next() {
            if first == "tmp" || first == "var" || first == "etc" {
                let mut out = PathBuf::from("/private");
                out.push(first);
                for c in comps {
                    out.push(c.as_os_str());
                }
                return Cow::Owned(out);
            }
        }
    }
    Cow::Borrowed(path)
}

/// Normalizes a path lexically for layer deduplication and trust matching,
/// additionally mapping macOS's built-in `/tmp`, `/var`, and `/etc` prefixes to
/// `/private/...` on macOS only.
pub fn normalize_for_matching(path: &Path) -> PathBuf {
    let normalized = normalize_lexical_path(path);
    #[cfg(target_os = "macos")]
    {
        map_macos_system_prefix(&normalized).into_owned()
    }
    #[cfg(not(target_os = "macos"))]
    {
        normalized
    }
}

#[cfg(target_os = "macos")]
fn apply_macos_system_prefix_to_parts(has_root: bool, parts: &mut Vec<(OsString, bool)>) -> bool {
    if has_root
        && parts
            .first()
            .is_some_and(|(seg, _)| seg == "tmp" || seg == "var" || seg == "etc")
    {
        parts.insert(0, (OsString::from("private"), true));
        return true;
    }
    false
}

fn escape_glob_literal(segment: &str) -> String {
    let mut escaped = String::with_capacity(segment.len());
    for ch in segment.chars() {
        if matches!(ch, '*' | '?' | '[' | ']' | '{' | '}' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn has_glob_metacharacters(segment: &str) -> bool {
    segment
        .bytes()
        .any(|b| matches!(b, b'*' | b'?' | b'[' | b']' | b'{' | b'}' | b'\\'))
}

/// Specialized trust path matcher avoiding per-invocation `globset` regex compilation on hot paths.
///
/// Trust rules are stored unexpanded in cache (so `~` stays dynamic across `$HOME`) and rebuilt on
/// every invocation. Eagerly calling `globset::Glob::compile_matcher` compiles a `regex-automata`
/// engine (~150-300 us per rule), so exact paths and rooted `<prefix>/**` rules are handled directly
/// via `Path` comparison, and general globs compile lazily on first evaluation.
#[derive(Debug, Clone)]
enum TrustMatcher {
    /// Carte blanche rule (`path: None`), matching any path in the target layer.
    Any,
    /// Literal normalized path with no unescaped glob metacharacters; matched by component equality.
    Exact(PathBuf),
    /// Rooted `<prefix>/**` (or `/**`) fast path matching `globset(..., literal_separator = true)`:
    /// component-wise `starts_with` rejects sibling prefixes (e.g. `/work-other`), and
    /// `include_exact` mirrors `globset`'s quirk where `/**` matches `/` while `/work/**` matches
    /// only strict descendants (`/work/...`, not `/work` itself).
    PrefixTree {
        prefix: PathBuf,
        include_exact: bool,
    },
    /// General wildcard fallback; syntax is validated eagerly during `compile_trust_rule` so
    /// invalid patterns warn immediately, while `compile_matcher` is deferred via `OnceLock` so
    /// rules never evaluated (e.g. shadowed by a later rule) incur zero regex compilation cost.
    Glob {
        glob: Glob,
        matcher: OnceLock<GlobMatcher>,
    },
}

/// A validated and compiled trust rule ready to evaluate candidate config file paths.
#[derive(Debug, Clone)]
pub struct CompiledTrustRule {
    pub mode: TrustMode,
    pub normalized_path: Option<String>,
    matcher: TrustMatcher,
}

impl CompiledTrustRule {
    /// Returns `true` if this rule applies to `normalized_candidate` (or unconditionally if _carte blanche_).
    ///
    /// Expects `normalized_candidate` to be lexically normalized.
    pub fn matches(&self, normalized_candidate: &Path) -> bool {
        #[cfg(target_os = "macos")]
        let candidate_cow = map_macos_system_prefix(normalized_candidate);
        #[cfg(target_os = "macos")]
        let normalized_candidate = candidate_cow.as_ref();

        match &self.matcher {
            TrustMatcher::Any => true,
            TrustMatcher::Exact(exact) => normalized_candidate == exact,
            TrustMatcher::PrefixTree {
                prefix,
                include_exact,
            } => {
                normalized_candidate.starts_with(prefix)
                    && (*include_exact || normalized_candidate != prefix)
            }
            TrustMatcher::Glob { glob, matcher } => matcher
                .get_or_init(|| glob.compile_matcher())
                .is_match(normalized_candidate),
        }
    }

    /// Converts this compiled rule back into its canonical [`TrustRule`] representation.
    pub fn to_trust_rule(&self) -> TrustRule {
        TrustRule {
            mode: self.mode,
            path: self.normalized_path.clone(),
        }
    }
}

fn require_home_dir<'a>(home_dir: Option<&'a Path>, raw_path: &str) -> Result<&'a Path, String> {
    home_dir
        .filter(|h| !h.as_os_str().is_empty())
        .ok_or_else(|| {
            format!(
                "Trust path '{}' uses '~', which requires HOME to be set",
                raw_path
            )
        })
}

/// Expands `~` and relative paths lexically, validates syntax, and compiles a [`TrustRule`].
pub fn compile_trust_rule(
    rule: &TrustRule,
    base_dir: &Path,
    home_dir: Option<&Path>,
) -> Result<CompiledTrustRule, String> {
    let Some(raw_path) = &rule.path else {
        return Ok(CompiledTrustRule {
            mode: rule.mode,
            normalized_path: None,
            matcher: TrustMatcher::Any,
        });
    };

    if raw_path.is_empty() {
        return Err("Trust path cannot be empty".to_string());
    }

    if raw_path.ends_with('/') {
        let suggested_prefix = raw_path.trim_end_matches('/');
        let suggestion = if suggested_prefix.is_empty() {
            "/**".to_string()
        } else {
            format!("{}/**", suggested_prefix)
        };
        return Err(format!(
            "Invalid trust path '{}': trailing '/' is not allowed (use explicit '{}' instead)",
            raw_path, suggestion
        ));
    }

    let (prefix, tail): (Option<&Path>, &str) = if raw_path == "~" {
        (Some(require_home_dir(home_dir, raw_path)?), "")
    } else if let Some(rest) = raw_path.strip_prefix("~/") {
        (
            Some(require_home_dir(home_dir, raw_path)?),
            rest.trim_start_matches('/'),
        )
    } else if Path::new(raw_path).is_absolute() {
        (None, raw_path.as_str())
    } else {
        (Some(base_dir), raw_path.as_str())
    };

    let mut has_root = false;
    let mut parts = Vec::new();
    if let Some(p) = prefix {
        push_lexical_components(p, true, &mut has_root, &mut parts);
    }
    if !tail.is_empty() {
        push_lexical_components(Path::new(tail), false, &mut has_root, &mut parts);
    }

    let normalized_buf = build_path_from_parts(has_root, &parts);
    let normalized_str = normalized_buf
        .to_str()
        .ok_or_else(|| format!("Trust path '{}' resolves to non-UTF-8 path", raw_path))?
        .to_string();

    #[cfg(target_os = "macos")]
    let normalized_buf = if apply_macos_system_prefix_to_parts(has_root, &mut parts) {
        build_path_from_parts(has_root, &parts)
    } else {
        normalized_buf
    };

    let is_literal_segment = |seg: &OsString, from_prefix: bool| -> Result<bool, String> {
        let seg_str = seg
            .to_str()
            .ok_or_else(|| format!("Trust path '{}' contains non-UTF-8 segment", raw_path))?;
        Ok(from_prefix || !has_glob_metacharacters(seg_str))
    };

    let all_literal = parts
        .iter()
        .try_fold(true, |acc, (seg, from_prefix)| -> Result<bool, String> {
            Ok(acc && is_literal_segment(seg, *from_prefix)?)
        })?;

    // Specialize literal paths and rooted `<prefix>/**` trees to skip `glob_str` escaping and
    // `globset` regex construction; `!from_prefix` guards ensure a literal `**` component inside
    // `$HOME` or `base_dir` is treated literally rather than as a wildcard suffix.
    let matcher = if all_literal {
        TrustMatcher::Exact(normalized_buf)
    } else if has_root
        && parts
            .last()
            .is_some_and(|(seg, from_prefix)| !from_prefix && seg == "**")
        && parts[..parts.len() - 1]
            .iter()
            .all(|(seg, from_prefix)| is_literal_segment(seg, *from_prefix).unwrap_or(false))
    {
        let prefix_dir = build_path_from_parts(true, &parts[..parts.len() - 1]);
        TrustMatcher::PrefixTree {
            include_exact: parts.len() == 1,
            prefix: prefix_dir,
        }
    } else {
        let mut glob_str = String::new();
        if has_root {
            glob_str.push('/');
        }
        for (idx, (seg, from_prefix)) in parts.iter().enumerate() {
            if idx > 0 {
                glob_str.push('/');
            }
            let seg_str = seg
                .to_str()
                .ok_or_else(|| format!("Trust path '{}' contains non-UTF-8 segment", raw_path))?;
            if *from_prefix {
                glob_str.push_str(&escape_glob_literal(seg_str));
            } else {
                glob_str.push_str(seg_str);
            }
        }
        if glob_str.is_empty() {
            glob_str.push('.');
        }

        let glob = GlobBuilder::new(&glob_str)
            .literal_separator(true)
            .build()
            .map_err(|e| format!("Invalid trust glob pattern '{}': {}", raw_path, e))?;

        TrustMatcher::Glob {
            glob,
            matcher: OnceLock::new(),
        }
    };

    Ok(CompiledTrustRule {
        mode: rule.mode,
        normalized_path: Some(normalized_str),
        matcher,
    })
}

/// Compiles a slice of [`TrustRule`]s, returning valid rules and attributed warning messages
/// for any invalid entries without aborting on individual bad rules.
pub fn compile_trust_rules(
    rules: &[TrustRule],
    base_dir: &Path,
    home_dir: Option<&Path>,
    file_context: Option<&Path>,
) -> (Vec<CompiledTrustRule>, Vec<String>) {
    let mut compiled = Vec::with_capacity(rules.len());
    let mut warnings = Vec::new();

    for rule in rules {
        match compile_trust_rule(rule, base_dir, home_dir) {
            Ok(c) => compiled.push(c),
            Err(err) => {
                let warn = if let Some(ctx) = file_context {
                    format!("{} in '{}'. Ignoring trust rule.", err, ctx.display())
                } else {
                    format!("{}. Ignoring trust rule.", err)
                };
                warnings.push(warn);
            }
        }
    }

    (compiled, warnings)
}

/// Accumulated trust policy across configuration layers with last-matching-rule-wins evaluation.
#[derive(Debug, Clone)]
pub struct TrustPolicy {
    system_config_exists: bool,
    user_rules: Vec<CompiledTrustRule>,
    workspace_rules: Vec<CompiledTrustRule>,
}

impl TrustPolicy {
    /// Creates an empty trust policy with default layer postures determined by whether the
    /// `system` configuration file exists on disk.
    pub fn new(system_config_exists: bool) -> Self {
        Self {
            system_config_exists,
            user_rules: Vec::new(),
            workspace_rules: Vec::new(),
        }
    }

    /// Returns the fallback [`TrustMode`] for `layer` when no rule matches.
    pub fn default_mode(&self, layer: ConfigLayer) -> TrustMode {
        match layer {
            ConfigLayer::System => TrustMode::Full,
            ConfigLayer::User => {
                if self.system_config_exists {
                    TrustMode::Untrusted
                } else {
                    TrustMode::Full
                }
            }
            ConfigLayer::Workspace => TrustMode::Untrusted,
        }
    }

    /// Appends compiled rules for the `user` layer in evaluation order.
    pub fn extend_user_rules(&mut self, rules: impl IntoIterator<Item = CompiledTrustRule>) {
        self.user_rules.extend(rules);
    }

    /// Appends compiled rules for the `workspace` layer in evaluation order.
    pub fn extend_workspace_rules(&mut self, rules: impl IntoIterator<Item = CompiledTrustRule>) {
        self.workspace_rules.extend(rules);
    }

    /// Evaluates the effective [`TrustMode`] for `candidate_path` in `layer`.
    pub fn evaluate(&self, layer: ConfigLayer, candidate_path: &Path) -> TrustMode {
        let rules = match layer {
            ConfigLayer::System => return TrustMode::Full,
            ConfigLayer::User => &self.user_rules,
            ConfigLayer::Workspace => &self.workspace_rules,
        };

        let normalized = normalize_for_matching(candidate_path);
        for rule in rules.iter().rev() {
            if rule.matches(&normalized) {
                return rule.mode;
            }
        }
        self.default_mode(layer)
    }

    /// Exports all accumulated rules as a canonical [`TrustConfig`] with normalized paths.
    pub fn to_effective_trust_config(&self) -> TrustConfig {
        TrustConfig {
            user: self.user_rules.iter().map(CompiledTrustRule::to_trust_rule).collect(),
            workspace: self
                .workspace_rules
                .iter()
                .map(CompiledTrustRule::to_trust_rule)
                .collect(),
        }
    }
}
