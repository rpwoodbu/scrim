# Scrim: Design & Architecture

**Scrim** is a lightweight, transparent proxy for developer tools, designed to provide context-aware tool versioning without requiring shell hooks or environment manipulation.

> [!NOTE]
> The name **Scrim** refers to the thin, translucent fabric used in theater to create lighting effects or hide/reveal elements on stage. It reflects our goal of being a "thin" proxy that stays behind the curtain until needed.

> [!IMPORTANT]
> All changes to the project must be reflected in this document to ensure the architecture remains transparent and auditable.

## Core Design Principles

- **Design-Driven Rigor**: All user-visible functionality and significant implementation details MUST be specified in this design document. Other implementation details MAY also be specified here.
- **Test-Driven Rigor**: All functionality must be covered by tests. All bugs must be proven with a test included with the fix.
- **Performance**: The critical path (resolving and executing a tool) must be as close to zero-overhead as possible.
- **Backward Compatibility**: Once Scrim reaches GA (v1), configuration and behavior MUST be backward-compatible, as Scrim is bootstrapping other tools.
- **Transparency**: Users should interact with their tools normally; Scrim stays behind the curtain.
- **Actionable UX**: Usually Scrim is silent, but when messages are appropriate, they should be concise and helpful.
- **Reliability**: Failures in telemetry or other auxiliary tasks must never block or prevent tool execution.
- **YAGNI (You Aren't Gonna Need It)**: Favor simplicity and minimal configuration. Avoid preemptive abstractions until they are strictly required.
- **DRY (Don't Repeat Yourself)**: Avoid duplicating logic or configuration; centralize shared behavior.
- **No Global State**: Library modules MUST NOT read or mutate process-global state (e.g., environment variables). All global state (such as `HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `PATH`, and `SSL_CERT_FILE`) MUST be captured at the application entrypoint and passed to internal logic via explicit parameters to ensure modularity, thread safety, and testability.

## UX

- **Actionable**: Errors must be explicit, clear, and provide enough context for the user to take corrective action. Scrim must never fail silently.
- **Attribution**: All error output must clearly indicate that it originates from Scrim.
- **Visibility**: Proactively inform the user during long-running operations (e.g., unpacking archives).

### Management CLI

When invoked directly as `scrim` (i.e., `argv[0]` is `scrim`), Scrim provides a management CLI rather than proxying a tool. CLI arguments are parsed using `clap`. Running `scrim` without any arguments will display usage information and available commands. Scrim will fail with an error if the user provides any invalid arguments or undefined flags. The main help output also documents supported environment variables (e.g., `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `XDG_STATE_HOME`). The CLI supports the following commands:
- `help`: Displays usage information and available commands.
- `version`: Displays the version of Scrim. If built with workspace status stamping (e.g., release builds), it outputs the release commit hash alongside the semantic version in the format `scrim <version> (<commit_hash>)`. In unstamped builds, it outputs `scrim <version> (dev)`.
- `config`: Reports the resultant aggregated configuration after resolving all configuration layers, or reports a specific tool's configuration if an optional tool name argument is provided. Unspecified fields and empty collections are omitted from the output to reduce noise.
- `fetch`: Pre-fetches one or more tools (or all configured tools) into the tool cache without executing them.
- `links`: Updates links in a specified target directory for all defined tools to point to the `scrim` binary.
- `prune`: Removes entries from the tool cache matching explicit selection criteria.
- `run`: Runs a defined tool directly without requiring a link.
- `which`: Locates and prints the absolute path of the binary that would be executed for a tool without running it.

#### Config Command (`scrim config [OPTIONS] [TOOL]`)

The `scrim config` command reports the effective configuration for a target platform after resolving all configuration layers, or reports a specific tool's effective configuration if `<TOOL>` is provided. Unspecified fields and empty collections are omitted from the output to reduce noise.

- **Options**:
  - `--platform <PLATFORM>`: Target platform to evaluate. Defaults to the current host platform.
  - `--allow-fallback`: Treats semantic configuration errors in higher-precedence layers as attributed warnings on `stderr`, ignores the defective tool definition from that layer, and falls back to lower-precedence configuration layers.
- **Arguments**: Optional `<TOOL>` (name of the tool whose configuration to report).
- **Behavior**:
  1. Resolves aggregated configuration across `system`, `user`, and `workspace` layers, applying layer trust rules. Trust exclusions (skipped `untrusted` files, disallowed fields stripped in `tools` mode, or ignored/invalid `trust` rules) emit attributed warnings on `stderr` and do NOT cause a non-zero exit status.
  2. Resolves effective tool definitions for the target platform. Tools not configured for the target platform are omitted when listing all tools.
  3. If `<TOOL>` is omitted:
     - Serializes and prints the effective aggregated configuration in YAML format, including effective `trust` rules (in canonical form with normalized paths, omitted if no explicit trust rules were declared), active `telemetry` sinks (when configured), and all validly resolved tools sorted in ascending lexicographical order by tool name.
     - If any tools encountered semantic errors, Scrim emits attributed error diagnostics for those tools to standard error and exits with a non-zero exit status (`1`) unless `--allow-fallback` is specified. With `--allow-fallback`, defective tool definitions emit attributed warnings to standard error, fall back to lower-precedence layers if available (or are omitted if unconfigured in lower layers), and Scrim exits with status `0`.
  4. If `<TOOL>` is provided:
     - Validates `<TOOL>` only. If `<TOOL>` has a semantic configuration error, exits with a non-zero exit status (`1`) and an attributed error diagnostic, unless `--allow-fallback` is specified. With `--allow-fallback`, emits an attributed warning on `stderr` and evaluates the lower-precedence configuration layers for `<TOOL>`.
     - If `<TOOL>` is not found in the aggregated configuration or is not configured for the target platform, exits with a non-zero exit status (`1`) and an attributed error.
     - Otherwise, serializes and prints that tool's effective configuration for the target platform in YAML format (omitting unspecified fields) and exits with status `0`.
- **Error Handling**:
  - Exits with non-zero status and an attributed error message if `<TOOL>` is not found, not configured for the target platform, or contains semantic errors (unless `--allow-fallback` is specified and a fallback resolves); if any tool contains semantic errors when `<TOOL>` is omitted (unless `--allow-fallback` is specified); if an invalid platform is specified; or if invalid flags or additional arguments are provided.

#### Fetch Command (`scrim fetch [OPTIONS] <TOOL>...`, `scrim fetch [OPTIONS] --all`)

The `scrim fetch` command pre-fetches one or more configured tools (or all tools configured for the target platform) into the tool cache without executing them.

- **Options**:
  - `-a, --all`: Fetches all tools configured for the target platform. Mutually exclusive with `<TOOL>...`.
  - `-p, --platform <PLATFORM>`: Target platform to evaluate. Defaults to the current host platform.
  - `--allow-fallback`: Treats semantic configuration errors in higher-precedence layers as attributed warnings on `stderr`, ignores the defective tool definition from that layer, and falls back to lower-precedence configuration layers.
- **Arguments**: `<TOOL>...` (one or more tool names to fetch; required unless `--all` is specified; mutually exclusive with `--all`).
- **Behavior**:
  1. Resolves aggregated configuration across system, user, and workspace layers and evaluates the target platform (defaulting to the host platform).
  2. Determines the tools to process sequentially:
     - Under `--all`: iterates through all defined tools, omitting tools not configured for the target platform. With `--allow-fallback`, semantically invalid higher-precedence tool definitions emit attributed warnings on `stderr` and fall back to lower-precedence layers (or are omitted if unconfigured in lower layers).
     - With `<TOOL>...`: processes each specified tool. If a tool is not found in the aggregated configuration or is not configured for the target platform (after evaluating `--allow-fallback` if set), emits an attributed error, records failure, and continues to remaining tools.
  3. For each tool (processed sequentially, one at a time):
     - **Pure `system_path` tools** (no `url` or `template`): skipped without error. When explicitly named (`<TOOL>...`), logs `[Scrim] Skipping <tool> (uses system_path)`. Under `--all`, skipped silently.
     - **Hybrid tools (`system_path` + fetch fallback)**:
       - When targeting the host platform (i.e., `--platform` is omitted or equals the host platform) and `system_path` exists on disk: skipped (matching runtime resolution; logs `[Scrim] Skipping <tool> (uses system_path)` when explicitly named, silent under `--all`).
       - When targeting a non-host platform (skipping local `system_path` existence checks) or when `system_path` does not exist on disk: proceeds to fetch the fallback.
     - **Fetchable tools**:
       - If already cached (`target_path` exists and `.url` contains the configured URL): refreshes the `.url` file's `mtime` (LRU timestamp) to the current time and stays quiet per-tool.
       - If not cached: downloads, verifies the digest, extracts the archive (if applicable), persists into `<resolved_cache_dir>/tools/<cache_tool_name>/<digest_algorithm>:<digest_value>/`, records the URL in `.url`, and logs `[Scrim] Fetched <tool>` (alongside download/unpack progress messages).
     - On any per-tool failure (semantic configuration error without `--allow-fallback`, missing tool/platform, network error, digest verification failure, archive extraction failure, or filesystem error): emits an attributed error on `stderr`, records failure, and continues fetching the remaining tools so all failures are reported in a single pass.
  4. If no errors occurred and no tools were newly fetched (and at least one fetchable tool was already cached):
     - For a single explicitly named `<TOOL>`, logs `[Scrim] <tool> is already cached`.
     - Otherwise (multiple tools or `--all`), logs `[Scrim] All tools are already cached`.
- **Exit Status**:
  - Exits with status `0` if all requested tools succeeded (fetched, already cached, or skipped due to `system_path`).
  - Exits with status `1` and an attributed error if invoked without `<TOOL>...` or `--all`, if both `<TOOL>...` and `--all` are passed, if an invalid platform or unknown flag is supplied, or if one or more tools failed to resolve or fetch.

#### Links Command (`scrim links [OPTIONS] <DIR>`)

The `scrim links` command creates or updates links in the specified directory `<DIR>` to point to the current `scrim` executable for all tools declared across resolved configuration layers that are configured for the current host platform.

- **Options**:
  - `-n, --dry-run`: Performs a dry run without creating or removing any symlinks. Reports the actions that would be performed and exits with a status code indicating whether any modifications are needed. The exit code behavior is documented in the command's help message.
  - `-p, --prune`: Removes obsolete symbolic links in `<DIR>` that point to the `scrim` binary but are no longer configured for the current host platform. By default (without `--prune`), obsolete links are ignored and left intact.
- **Arguments**: `<DIR>` (path to directory where links should be created/updated).
- **Behavior**:
  1. Resolves aggregated configuration across system, user, and workspace layers.
  2. Filters tools to only those configured for the current host platform. Tools without a configuration matching the current host platform are excluded from link generation.
  3. Resolves the executable path of the current `scrim` binary.
  4. In dry-run mode, logs that Scrim is updating links in dry-run mode (`[Scrim] Updating links in dry-run mode`).
  5. For each tool configured for the current host platform:
     - If `<DIR>/<tool_name>` already exists as a symbolic link pointing to the relative path of the `scrim` binary, it is skipped.
     - If an existing file or symlink pointing elsewhere is present, reports an error, skips it, and continues.
     - Otherwise, in normal mode, creates a symbolic link at `<DIR>/<tool_name>` pointing to the relative path of the `scrim` binary and logs progress (`[Scrim] Linked <tool_name> -> <rel_path>`). In dry-run mode, logs what link would be created (`[Scrim] Would link <tool_name> -> <rel_path>`) without modifying the filesystem.
  6. If `--prune` is specified, scans `<DIR>` for any existing symbolic links pointing to the `scrim` binary whose command names are not among the tools configured for the current host platform:
     - In normal mode, removes the obsolete symlink and logs progress (`[Scrim] Removed obsolete link <file_name>`).
     - In dry-run mode, logs what link would be removed (`[Scrim] Would remove obsolete link <file_name>`) without modifying the filesystem.
     If `--prune` is not specified, obsolete links are skipped and left unchanged.
  7. If all links are already correct and no changes were made (or would be made in dry-run mode), logs that fact (`[Scrim] All links are correct`).
- **Exit Status**:
  - In normal mode: exits with status `0` on success.
  - In dry-run mode:
    - Exits with status `0` if all links are already correct (no changes would be made).
    - Exits with status `2` if changes would have been made (links to create, or obsolete links to remove when `--prune` is enabled).
  - On error (in either mode): exits with non-zero status (`1`) and an error message if `<DIR>` is omitted, if `<DIR>` does not exist or is not a directory, if the `scrim` executable path cannot be determined, if conflicting files or symlinks prevent link creation, or if filesystem operations fail.
- **Fault Tolerance**:
  - Fails immediately with a non-zero exit status (`1`) and an attributed error message if any semantic configuration error exists across the aggregated configuration, making no filesystem changes.

#### Prune Command (`scrim prune [OPTIONS] [TOOL...]`)

The `scrim prune` command removes cached tool entries from `<resolved_cache_dir>/tools/` matching explicit selection criteria. It is strictly scoped to valid per-tool cache entries under `<resolved_cache_dir>/tools/`, leaves `<resolved_cache_dir>/config/` untouched, and does not attempt to clean up orphaned/temporary files or legacy pre-migration top-level entries. It is non-interactive (no confirmation prompts).

- **Options**:
  - `-n, --dry-run`: Performs a dry run without modifying the cache. Reports entries that would be removed and exits with a status code indicating whether any entries would be pruned. Exit code behavior is documented in the command's help message.
  - `-u, --unreferenced`: Selects cached entries not referenced by any platform entry across the active aggregated configuration (including fetch fallbacks on hybrid `system_path` + `url` tools).
  - `--older-than <DURATION>`: Selects cached entries whose `.url` file's `mtime` (last-used timestamp) is older than `<DURATION>`. Parsed using the `humantime` crate (`humantime::parse_duration`), accepting standard human-readable durations and compound combinations (e.g., `30d`, `2w`, `12h`, `30m`, `60s`, `1w 2d 12h`, `1w2d12h`). Zero or malformed durations are rejected with an actionable error.
  - `-a, --all`: Selects all cached entries (including actively referenced entries). Mutually exclusive with `--unreferenced` and `--older-than`.
- **Arguments**: Optional `[TOOL...]` (one or more tool names to restrict pruning to; if omitted, evaluates all tool subdirectories under `<resolved_cache_dir>/tools/`).
- **Selector Composition Rules**:
  - At least one selector flag (`--unreferenced`, `--older-than`, or `--all`) MUST be specified. Invoking `scrim prune` without a selector fails with exit status `1` and an attributed error directing the user to specify `--unreferenced`, `--older-than`, or `--all`.
  - `--unreferenced` and `--older-than` compose with logical **AND** (e.g., `scrim prune --unreferenced --older-than 30d` prunes entries that are both unreferenced AND unused for more than 30 days; `scrim prune --unreferenced go` prunes unreferenced versions of `go`; `scrim prune --all go` prunes all cached versions of `go`, including active).
  - `--all` conflicts with `--unreferenced` and `--older-than`.
- **Behavior**:
  1. Validates CLI options and parses `--older-than <DURATION>` if provided.
  2. Configuration loading and validation:
     - If `--unreferenced` is specified: loads the active aggregated configuration and validates all trusted files and tools. Fails fast with exit status `1` and makes no filesystem changes if ANY trusted configuration file had a syntactic parse/read error (warning) OR any tool has a semantic error (preventing a broken `scrim.yaml` from causing configured tools to appear unreferenced and be deleted). Trust exclusions (skipped `untrusted` files, disallowed fields stripped in `tools` mode, or ignored/invalid `trust` rules) emit attributed warnings and do NOT block `scrim prune --unreferenced`; pruning evaluates only the resultant trusted configuration. Collects all referenced `(<cache_tool_name>, <digest_algorithm>:<digest_value>)` pairs across ALL platforms declared in the active configuration, including fetch fallbacks on hybrid `system_path` + `url` tools and resolving `template` references to `<cache_tool_name>`.
     - If `[TOOL...]` is specified (with or without `--unreferenced`): loads configuration (if not already loaded) and checks each named `<TOOL>`:
       - If `<TOOL>` is defined in the active config with `template: <template_name>`, fails immediately with exit status `1` and an actionable error (e.g., `Tool '<tool>' uses template '<template_name>'; prune '<template_name>' instead`), making no filesystem changes.
       - If `<TOOL>` is neither defined in the active config nor present as a subdirectory `<resolved_cache_dir>/tools/<tool>/`, fails immediately with exit status `1` and an attributed error, making no filesystem changes. (Tools removed from `scrim.yaml` that still exist in `<resolved_cache_dir>/tools/<tool>/` and configured tools with no cached entries yet are both accepted.)
     - If neither `--unreferenced` nor `[TOOL...]` is specified (e.g., `scrim prune --all` or `scrim prune --older-than 30d`): configuration loading is skipped so cache pruning succeeds even if local configuration files are invalid.
  3. In dry-run mode, logs `[Scrim] Pruning tool cache in dry-run mode`.
  4. Scans `<resolved_cache_dir>/tools/` (either all tool subdirectories or only the named `[TOOL...]` subdirectories). If `<resolved_cache_dir>/tools/` does not exist, treats the cache as empty.
  5. For each valid cache entry (`<digest_algorithm>:<digest_value>/` with its paired `<digest_algorithm>:<digest_value>.url` file) that satisfies the active selector filters (with `--older-than` comparing `now` against `.url` `mtime`, treating future timestamps as age `0`):
     - In dry-run mode: logs `[Scrim] Would remove <tool>/<digest_algorithm>:<digest_value>`.
     - In normal mode: removes the entry safely against concurrent invocations (deletes `<digest_algorithm>:<digest_value>.url` first, then atomically renames `<digest_algorithm>:<digest_value>/` to a temporary directory in the same parent before recursively removing it so concurrent `scrim` processes never observe a partially deleted tree) and logs `[Scrim] Removed <tool>/<digest_algorithm>:<digest_value>`.
  6. In normal mode, if a `<resolved_cache_dir>/tools/<tool>/` subdirectory becomes empty after pruning its entries, removes the empty `<tool>/` directory.
  7. If no entries matched (and no errors occurred), logs `[Scrim] Nothing to prune`.
- **Exit Status**:
  - In normal mode: exits with status `0` on success.
  - In dry-run mode:
    - Exits with status `0` if nothing would be pruned.
    - Exits with status `2` if one or more entries would be pruned.
  - On error (in either mode): exits with status `1` and an attributed error message.

#### Run Command (`scrim run [OPTIONS] <TOOL> [args...]`)

The `scrim run` command executes any tool defined in the aggregated configuration directly, without requiring a symlink or hardlink to `scrim`.

- **Options**:
  - `--allow-fallback`: Treats semantic configuration errors in higher-precedence layers as attributed warnings on `stderr`, ignores the defective tool definition from that layer, and falls back to resolving the tool from lower-precedence configuration layers (or external binaries in PATH if unconfigured in lower layers).
- **Arguments**: `<TOOL>` (name of the tool to run), followed by any optional arguments `[args...]` to pass through to the executed tool.
- **Behavior**: Behaves identically to executing a configured tool via a link. Following the convention of tools like `sudo`, `--` is used to delimit the end of `scrim` options; subsequent options and arguments are passed to the command.
- **Error Handling**: Exits with non-zero status and an attributed error message if `<TOOL>` is omitted, if `<TOOL>` is not found in the configuration, if `<TOOL>` is not configured for the host platform, if `<TOOL>` contains semantic errors (unless `--allow-fallback` is specified and a fallback resolves), if invalid flags are passed to `scrim`, or if tool resolution/execution fails.

#### Which Command (`scrim which [OPTIONS] <TOOL>`)

The `scrim which` command outputs the precise absolute path of the binary that would be executed for a given tool according to the [Resolution Logic](#resolution-logic) for a target platform, but does not execute the binary or trigger downloads.

- **Options**:
  - `--platform <PLATFORM>`: Target platform to evaluate. Defaults to the current host platform.
  - `--allow-fallback`: Treats semantic configuration errors in higher-precedence layers as attributed warnings on `stderr`, ignores the defective tool definition from that layer, and falls back to resolving the tool from lower-precedence configuration layers (or external binaries in PATH if unconfigured in lower layers).
- **Arguments**: `<TOOL>` (name of the tool to look up).
- **Behavior**: Resolves `<TOOL>` for the target platform using Scrim's configuration resolution rules and prints the target executable's absolute path to standard output without executing it or fetching missing tools.
- **Error Handling**: Exits with non-zero status (`1`) and an attributed error message if `<TOOL>` is omitted, if `<TOOL>` is not found in the aggregated configuration, if `<TOOL>` is not configured for the target platform, or if configuration/resolution validation fails (unless `--allow-fallback` is specified and a fallback resolves).



### Configuration

Example `scrim.yaml`:
```yaml
trust:
  user: full # valid in system config; carte blanche shorthand
  workspace:
    - mode: tools
      path: ~/work/**
    - mode: untrusted
      path: ~/work/vendor/**
    - mode: full
      path: ~/work/core/scrim.yaml
telemetry:
  file: {} # optional; telemetry is disabled when no sinks are configured
default_platform: linux-x86_64 # optional file-level default platform syntactic sugar
imports:
  - base-tools.yaml
  - path: ../overrides/tools.yaml
    optional: true
    precedence: after
tools:
  # Uses default_platform syntactic sugar:
  node:
    system_path: /bin/node
    url: https://nodejs.org/dist/v20.10.0/node-v20.10.0-linux-x64.tar.gz
    sha256: 285c1f0624022839446d32
    archive_path: node-v20.10.0-linux-x64/bin/node

  # Explicit multi-platform matrix:
  go:
    archive_path: go/bin/go # default archive_path across platforms
    platforms:
      linux-x86_64:
        system_path: /usr/local/go/bin/go
        url: https://go.dev/dl/go1.21.5.linux-amd64.tar.gz
        sha256: 285c1f0624022839446d32
      linux-aarch64:
        system_path: /usr/local/go/bin/go
        url: https://go.dev/dl/go1.21.5.linux-arm64.tar.gz
        sha256: 9e06e39958dc1800cfc244
      macos-aarch64:
        system_path: /opt/homebrew/bin/go
        url: https://go.dev/dl/go1.21.5.darwin-arm64.tar.gz
        sha256: 7d6c5c8f285c1f06240228

  # Script or universal tool:
  local-helper:
    platforms:
      any:
        system_path: /usr/local/bin/local-helper

  # Templated tool:
  gofmt:
    template: go
    archive_path: go/bin/gofmt
```

## Architecture

### Technical Stack

- **Language**: Rust (for memory safety, speed, and static linking).
- **Build System**: Bazel (for reproducible builds).
- **Distribution**: Single static binary.

### The Proxy Mechanism
Scrim works by acting as a drop-in shim for developer tools. Unlike tools that require shell hooks, Scrim requires **zero shell configuration**. 
- Users create symlinks or hardlinks (for slightly better performance) named as the commands they wish to wrap (e.g., `node`, `go`) in a directory already in their `PATH` (e.g., `/usr/local/bin` or `~/.local/bin`).
- These links all point to the single `scrim` binary.
- `scrim` uses the `argv[0]` (the command name) to determine which tool it is proxying.
- **Exception**: If `argv[0]` is `scrim` itself, it presents a management CLI.


### Resolution Logic
When a command (e.g., `node`) is invoked, Scrim follows this resolution logic:

1.  **Configuration Layering**: Scrim resolves configurations by aggregating them across three formal configuration layer categories. The resultant configuration includes all tools found across all trusted layers. In cases where the same tool or global setting is defined in multiple layers, the layer with the highest precedence wins (i.e., precedence is evaluated on a per-tool basis), with two exceptions: `telemetry` sinks are strictly additive across layers (higher layers cannot disable or override lower-layer sinks), and `trust` rules accumulate sequentially in layer and import precedence order using last-matching-rule-wins evaluation. The configuration layer categories, in increasing order of precedence, are:
    1. **`system` (`/etc/scrim/scrim.yaml`)**: System-level configuration (and its transitive `imports`). The system config path is supplied explicitly by the application entrypoint (`system_config_path: &Path` per the No Global State principle for hermetic testing).
    2. **`user` (`<resolved_config_dir>/scrim/scrim.yaml`)**: User-level configuration (and its transitive `imports`). Following the [XDG Base Directory Specification][xdg-basedir], `<resolved_config_dir>` is determined by:
        1. Environment variable: `XDG_CONFIG_HOME`, if set, non-empty, and an absolute path.
        2. Default location: `~/.config` (falling back to `./.config` if `$HOME` is unset).
    3. **`workspace` (Recursive Search)**: Search upwards from the current working directory (CWD) for `scrim.yaml` files (and their transitive `imports`). To minimize filesystem overhead, the search automatically stops when it encounters a known repository boundary (e.g., a `.git` directory). Configuration files found in child directories take precedence over those found in their parent directories (evaluated shallowest-to-deepest).
    - **Category Membership of Imports**: Any configuration file loaded via `imports` effectively belongs to the importing file's category (`system`, `user`, or `workspace`) and inherits its effective trust mode regardless of where the imported file resides on disk.
    - **Layer Deduplication**:
      - If the lexically normalized `user` config path matches the lexically normalized `system` config path (default `/etc/scrim/scrim.yaml`, e.g., if `XDG_CONFIG_HOME=/etc`), it is skipped as the `user` layer rather than loaded twice.
      - The lexically normalized `system` config path and `user` config path are excluded from upward `workspace` discovery so invoking Scrim inside `/etc/scrim` or `$XDG_CONFIG_HOME/scrim` does not re-discover them as `workspace` files.
2.  **Configuration Rules**:
    - **Note**: The configuration uses YAML and separates global settings (like `trust` and `telemetry`) from tool-specific configurations.
    - **Trust & Layer Delegation**: Configuration layers govern what lower layers may define via explicit trust delegation.
        - **Motivation & Scope**: The trust mechanism prevents arbitrary code checkouts from silently altering which tools are fetched and executed (or injecting host-level settings) through the installed Scrim, and may also prevent user configurations from altering that behavior through the installed Scrim (expected to be a rarer use case). It is strictly a guardrail to prevent accidents and surprises during good-faith use of Scrim, not a broad system security boundary: Scrim does not and cannot control what tools are fetched or executed in the broadest sense—barring external policy, a user is free to install any Scrim binary (including one patched to override trust), and a user or an arbitrary checkout's build can execute any tool directly with or without Scrim.
        - **Default Trust Posture**:
          - `system` is always trusted in `full` mode.
          - When the `system` config file (default `/etc/scrim/scrim.yaml`) does **not** exist on disk: the default trust modes are `user: full` and `workspace: untrusted`.
          - When the `system` config file (default `/etc/scrim/scrim.yaml`) **does** exist on disk (whether it parses cleanly, omits `trust`, or fails to read or parse): the default trust modes are `user: untrusted` and `workspace: untrusted` (fail-closed; `system` MUST explicitly delegate trust to lower layers).
        - **Trust Modes** (designed as an extensible enum; initially three modes):
          1. `full`: A configuration file may define anything valid for its layer (`tools`, `default_platform`, `imports`, `telemetry`, `trust`, and any future global/host-level settings).
          2. `tools`: A configuration file may only define `tools`, `default_platform`, and `imports`. Broad or host-level settings (`telemetry`, `trust`, and any future items such as cache behavior or network proxy configuration) are disallowed.
          3. `untrusted`: A configuration file MUST NOT be read, parsed, or cached at all.
        - **Delegation Chain & Layer Precedence**:
          - Only `full`-trusted files may declare `trust` rules (`tools` mode cannot delegate trust).
          - `system` may declare `trust.user` and `trust.workspace`.
          - A `full`-trusted `user` configuration may declare `trust.workspace`.
          - A `full`-trusted `workspace` configuration may declare `trust.workspace` applying to deeper child `workspace` configurations (since `workspace` files are evaluated shallowest-to-deepest, parent before child).
          - `trust.user` is only valid in the `system` layer; if declared in `user` or `workspace` (even in `full` mode), Scrim emits an attributed warning on `stderr` and ignores `trust.user` while preserving all other valid settings (including `trust.workspace`).
          - Standard layer precedence applies: a `full`-trusted higher-precedence layer (`user` over `system`, or a parent `workspace` over `user`/`system`) may refine or override `workspace` trust rules in either direction. To disallow user delegation through Scrim, set `trust.user` to `tools` or `untrusted`.
        - **Canonical Schema & Shorthands**:
          - Trust is configured via the top-level `trust` mapping with optional `user` and `workspace` keys (`trust: {}` is valid and adds no rules; unknown keys or bare `null` values like `trust:`, `user:`, or `workspace:` are rejected as strict YAML parse errors):
            ```yaml
            trust:
              user:
                - mode: full
              workspace:
                - mode: tools
                  path: ~/work/**
                - mode: untrusted
                  path: ~/work/vendor/**
            ```
          - Canonically, each layer key maps to an ordered sequence of structured rule objects `{ mode: <full|tools|untrusted>, path?: <path_or_glob> }`.
            - `mode` is required (`full`, `tools`, or `untrusted`).
            - `path` is optional; omitting `path` delegates _carte blanche_ to that layer. Paths specified in trust rules do NOT need to exist on disk for a configuration to be valid.
          - **Shorthands**: Each layer key also accepts a bare mode scalar (`user: full`, `workspace: tools`, `workspace: untrusted`) as shorthand for `[{ mode: <mode> }]`, or a single rule object (`workspace: { mode: tools, path: ~/work/** }`) as shorthand for a 1-element sequence.
          - **Canonical Output**: `scrim config` always serializes effective `trust` rules in canonical sequence-of-objects form with lexically normalized paths (omitting `path` on _carte blanche_ rules), and omits `trust` when no explicit rules were declared.
        - **Path Normalization & Pattern Matching**:
          - **Pattern Syntax**: Modeled on Bazel / Git glob patterns (using a standard Rust globbing crate such as `globset` with literal path separators so `*` does not match `/`):
            - `*` matches zero or more characters within a single path segment.
            - `**` matches zero or more path segments recursively.
            - `?` matches a single non-separator character.
            - Exact file paths (without wildcards) match only that exact normalized path.
          - **Lexical Normalization**: Trust path patterns and candidate configuration file paths are normalized purely lexically (no `fs::canonicalize()` / symlink dereferencing, avoiding extra hot-path syscalls and keeping symlinked configs such as Nix, Home Manager, or GNU Stow working):
            1. Leading `~` (`~` or `~/...`) expands using `home_dir` (`$HOME` captured in `AppEnvironment`).
            2. Relative paths resolve relative to the directory containing the configuration file declaring the rule (matching `imports` semantics and enabling portable parent-workspace rules such as `services/**`).
            3. `.` and `..` components are collapsed lexically.
            4. **macOS System Prefix Equivalence (macOS only)**: Because `/tmp`, `/var`, and `/etc` are standard OS symlinks to `/private/tmp`, `/private/var`, and `/private/etc` on macOS while `getcwd()` returns `/private/...`, trust pattern matching and layer deduplication on macOS lexically map leading `/tmp`, `/var`, and `/etc` (exact or followed by `/`) to `/private/tmp`, `/private/var`, and `/private/etc` without filesystem syscalls. Canonical `scrim config` serialization preserves the user's lexically normalized rule paths without injecting `/private`.
          - **Explicit Globs Required (No Trailing-Slash Shorthand)**: Patterns ending in `/`, empty `path: ""`, invalid glob syntax, or leading `~` when `$HOME` is unset are rejected per Global Settings Fault Tolerance: Scrim emits an attributed warning on `stderr` and discards only the invalid rule entry, keeping remaining valid rules intact.
          - **`XDG_CONFIG_HOME` Interaction**: `trust.user` rules match against `<resolved_config_dir>/scrim/scrim.yaml`. _Carte blanche_ `trust.user` matches any `XDG_CONFIG_HOME` path; when `system` specifies path-based `trust.user` rules (e.g., `~/.config/scrim/scrim.yaml`), any non-matching user config path (such as via a custom `XDG_CONFIG_HOME`) falls back to the layer default (`untrusted`).
        - **Rule Evaluation Order (Last Match Wins)**:
          - Trust rules accumulate sequentially in layer and import precedence order: within a single file, `precedence: before` imports → the file's own `trust` rules → `precedence: after` imports; across layers, `system` → `user` → `workspace` configs shallowest-to-deepest (so each `full`-trusted `workspace` config's `trust.workspace` rules are accumulated into the effective policy and apply to any subsequent deeper `workspace` configs).
          - For any candidate `user` or `workspace` file, accumulated rules for its layer are evaluated in order and the **last matching rule** determines its effective trust mode (if no rule matches, the layer default applies). Because evaluation is sequential, a `full`-trusted `user` config (or parent `workspace` config) appends its `trust.workspace` rules after lower-precedence rules before deeper files are evaluated; `tools` and `untrusted` files contribute no trust rules.
        - **Trust Violations & Warnings**:
          - Trust violations MUST NOT cause any command or proxy invocation to fail on those grounds.
          - **`untrusted` files**: Whenever an existing `user` or `workspace` configuration file resolves to `untrusted`, Scrim skips reading, parsing, and caching it and ALWAYS emits an attributed warning on `stderr` (e.g., `[Scrim] Warning: Ignoring untrusted configuration file '<path>'`).
          - **`tools`-mode disallowed fields**: When a `tools`-trusted file (including any file imported by a `tools`-trusted file) contains known disallowed top-level fields (`telemetry`, `trust`, or future privileged/host-level settings), Scrim skips deserializing those fields' values, emits an attributed warning on `stderr` indicating that the resultant configuration excludes untrusted elements, and loads all allowed fields (`tools`, `default_platform`, `imports`). Unknown or misspelled top-level keys remain strict YAML parse errors.
    - **Telemetry Configuration**: Telemetry is configured via the top-level `telemetry` mapping, which groups sinks by sink type (currently `file`). Telemetry is disabled when no sinks are configured across any layer.
        - **Canonical Schema & Shorthands**:
          - Each sink type under `telemetry` (currently `file`) is canonically a sequence of structured sink objects:
            ```yaml
            telemetry:
              file:
                - {}                                 # default XDG state log path
                - path: /var/log/scrim/telemetry.log # explicit absolute path
            ```
          - **Shorthands**: For convenience, `file` accepts either a sequence or a single entry, and each entry may be either a structured object (`{}` or `{ path: <path> }`) or a string shorthand representing `path` (e.g., `file: {}`, `file: /var/log/scrim/telemetry.log`, or `- /var/log/scrim/telemetry.log`). Bare `null` (`file:`) is rejected as a parse error.
          - **Deprecated Boolean Shorthand**: The legacy boolean form (`telemetry: true` / `telemetry: false`) is **deprecated** (kept for backward compatibility during pre-v1 migration without emitting a runtime deprecation warning). `telemetry: true` adds a single default-path `file` sink (`file: [{}]`); `telemetry: false` is a no-op that adds no sinks and cannot disable sinks from lower layers.
          - **Canonical Output**: `scrim config` always serializes `telemetry` in canonical sequence-of-objects form (e.g., `telemetry:\n  file:\n    - {}`), and omits `telemetry` when no sinks are configured.
        - **File Sink Path & Default Destination**:
          - When `path` is omitted (`{}`), the destination defaults to `<resolved_state_dir>/scrim/telemetry.log`. Following the [XDG Base Directory Specification][xdg-basedir], `<resolved_state_dir>` is determined by:
            1. Environment variable: `XDG_STATE_HOME`, if set, non-empty, and an absolute path.
            2. Default location: `~/.local/state` (falling back to `./.local/state` if `$HOME` is unset).
          - When `path` is specified, it MUST be an absolute path. Relative or empty paths are rejected per Global Settings Fault Tolerance: Scrim emits an attributed warning to `stderr` and discards only the invalid sink entry, keeping all other valid sinks intact.
        - **Additive Layering & Deduplication**:
          - Telemetry sinks are strictly additive across configuration layers (system, user, workspace) and `imports`. Higher layers can only add sinks; they cannot disable or override lower-layer sinks.
          - Identical sink entries are deduplicated (preserving order) during configuration merging, and resolved file destinations are deduplicated at execution time so a single invocation never writes duplicate log entries to the same file.
    - **Configuration Imports**: A configuration file may specify an `imports` list to include definitions from other configuration files.
        - **Syntax**: Entries in `imports` can be either a string shorthand representing the relative or absolute path (e.g., `- base-tools.yaml` or `- shared/tools.yaml`) or a structured object:
          ```yaml
          imports:
            - path: <path>
              optional: false     # default: false (fails if file does not exist)
              precedence: before  # default: before; options are "before" or "after"
          ```
        - **Path Resolution**: Relative paths specified in `path` (or string shorthand) MUST be resolved relative to the directory containing the configuration file declaring the import, never relative to the current working directory.
        - **Missing Files**: If an imported file does not exist:
          - If `optional` is `false` (the default), Scrim MUST reject the configuration with an actionable error.
          - If `optional` is `true`, Scrim silently ignores the missing file and proceeds.
        - **Precedence Order**:
          - Imports with `precedence: before` (the default) are evaluated before the importing file's own tool and setting definitions, acting as defaults that the importing file can override.
          - Imports with `precedence: after` are evaluated after the importing file's own definitions, taking precedence over and overriding definitions in the importing file.
          - When multiple imports share the same precedence category (`before` or `after`), they are evaluated sequentially in the order listed, with later imports taking precedence over earlier imports within that category.
          - Concretely, definitions within a single configuration file are assembled in the order:
            1. All `precedence: before` imports (in declared sequence).
            2. The current configuration file's own definitions.
            3. All `precedence: after` imports (in declared sequence).
        - **Transitive Imports & Cycle Detection**: Imported files may themselves contain `imports`. Scrim tracks the canonical paths of configuration files currently in the active import stack; if a circular import is detected, Scrim MUST abort with an actionable error indicating the cycle.
        - **Category & Trust Inheritance**: Imported files effectively belong to the importing file's category (`system`, `user`, or `workspace`) and inherit its effective trust mode regardless of file location on disk. Relative paths in `trust` rules declared inside an imported file resolve relative to that imported file's directory (and any `trust` rules contributed by an imported file obey its `precedence: before` / `after` ordering). Because `untrusted` files are never read or parsed, their `imports` are never evaluated.
    - **Platforms and Architectures**:
      - **Target Platform Strings**: Platform identifiers use the hyphen-delimited format `<os>-<arch>` (e.g. `linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64`).
      - **Canonical Names**:
        - Supported OS names follow Bazel conventions: `linux`, `macos`.
        - Supported CPU architectures follow Bazel conventions: `x86_64`, `aarch64`.
      - **Synonyms & Actionable Errors**: Common synonyms (e.g., `arm64`, `amd64`, `x86-64`, `x64`, `darwin`, `osx`, or underscore-delimited combinations like `linux_x86_64`) are strictly disallowed. When encountered, Scrim produces an actionable error message explaining the invalid token, suggesting the canonical replacement, and listing the valid options.
      - **Wildcard Stand-in (`any`)**:
        - The `any` token can stand in for OS, CPU architecture, or both:
          - `${os}-any`: Matches any CPU architecture on that OS (e.g., `linux-any`).
          - `any-${arch}`: Matches that CPU architecture on any OS (e.g., `any-x86_64`).
          - `any`: Universal match (any OS, any CPU).
      - **Platform Matching Precedence**: For a host with OS $H_{os}$ and architecture $H_{arch}$, Scrim evaluates tool platform entries in strict priority order:
        1. Exact match: `${H_{os}}-${H_{arch}}` (e.g. `linux-x86_64`)
        2. OS wildcard match: `${H_{os}}-any` (e.g. `linux-any`)
        3. Arch wildcard match: `any-${H_{arch}}` (e.g. `any-x86_64`)
        4. Universal match: `any` (or `any-any`)
        If no matching platform block is present, the tool is considered unconfigured for that platform.
      - **Default Platform Syntactic Sugar**:
        - A configuration file may define a top-level `default_platform: <os>-<arch>`.
        - `default_platform` is strictly file-scoped: it applies only to tools declared directly within that configuration file and does NOT propagate across `imports` or configuration layers.
        - When `default_platform` is present in a file, any tool in that file that specifies platform-specific properties (`system_path`, `url`, `sha256`, `sha512`) directly at the tool level is automatically transformed to define those properties under `platforms: { <default_platform>: ... }`.
        - **No-Mixing Rule**: A tool must define its platform properties EITHER directly via `default_platform` OR inside a `platforms` block. Mixing platform properties directly at the tool level alongside an explicit `platforms` block within the same tool is strictly forbidden and rejected with a configuration validation error.
      - **Archive Path Scoping**:
        - `archive_path` may be specified at the tool level (serving as the default across all platforms for that tool) and/or within a specific platform block (overriding the tool-level default for that platform).
        - For templated tools, `archive_path` may also be defined at either the tool level or within a platform block, overriding the inherited archive path from the template.
    - **Supported Digests**: Scrim supports cryptographic checksums using `sha256` or `sha512`.
    - **Tool Templates**: A tool can specify a `template: <tool_name>` property to inherit the fetch configuration (`url` and configured digest) and `archive_path` of another tool configuration, minimizing repetition and preventing mismatches within toolchains. Template chains are not allowed; a templated entry must directly reference a concrete tool configuration. Template resolution evaluates the referenced tool for the target platform using standard tool resolution rules.
    
    - **Configuration Validation & Fault Tolerance**:
      - To enforce the actionable UX principles, Scrim explicitly rejects invalid configurations with clear, attributed error messages rather than silently ignoring properties.
      - **Syntactic Parse Tolerance**: If a configuration file encounters a YAML parse error or read failure (across `system`, `user`, and `workspace` layers, as well as imported files), Scrim emits an attributed warning to standard error, discards that specific file entirely, and proceeds using lower-precedence configuration layers and remaining imports. This limits the blast radius of defective files in the workspace, allowing proxy shims to remain functional if definitions exist in lower-precedence files or PATH. When the `system` config file (default `/etc/scrim/scrim.yaml`) exists on disk and fails to read or parse, it is discarded with a warning and default trust for `user` and `workspace` remains `untrusted` (fail-closed).
      - **Lazy Validation**: Configuration parsing and layering strictly parse and merge configuration structures without eagerly validating all tool definitions. File-scoped desugaring (applying `default_platform`) is processed per-file during configuration loading, while semantic tool validation is evaluated lazily on demand when a specific tool is resolved or executed. For commands requiring full configuration inspection (`scrim links`, `scrim config`, `scrim fetch --all`, and `scrim prune --unreferenced`), all tools are validated during command execution (and `scrim prune --unreferenced` additionally fails fast on syntactic parse warnings in trusted files).
      - **Semantic Error Isolation**: Semantic configuration errors (such as missing mandatory digests, invalid platform identifiers, mutually exclusive fields, empty configurations, or mixing tool-level platform properties with a `platforms` map) are strictly isolated to the affected tool definition. A semantic defect in tool $A$ MUST NOT invalidate the configuration or prevent another tool $B$ from resolving or executing.
      - **Global Settings Fault Tolerance**: Semantic errors in global settings (such as an invalid top-level `default_platform`, malformed `telemetry` sink entries, invalid `trust` rules—such as invalid glob syntax, trailing `/`, empty `path`, or `~` when `$HOME` is unset—or `trust.user` declared in `user`/`workspace` layers) emit an attributed warning to standard error, ignore the invalid entry or setting, and fall back to the setting's default or lower-precedence layer. Similarly, disallowed top-level settings (`telemetry`, `trust`) encountered in `tools` mode are stripped with an exclusion warning while keeping allowed fields intact.
      - **Principle of Least Surprise for Broken Tools**: If a tool $A$ has a semantic error in a higher-precedence configuration layer, invoking tool $A$ (via proxy shim or `scrim run`) MUST fail fast with an actionable error describing the defect rather than silently falling back to a lower-precedence layer or PATH. Silently falling back would mask configuration mistakes and risk executing an unexpected or incompatible binary. To allow manual recovery or inspection when desired, `scrim run`, `scrim which`, `scrim config`, and `scrim fetch` support the `--allow-fallback` flag to treat such semantic errors as attributed warnings on standard error and fall back to lower-precedence layers (with `run` and `which` also falling back to PATH, while `config` and `fetch` fall back to lower-precedence config layers only).
      - Specifically, validation enforces:
        1. YAML parsing must be strict: unknown or misspelled fields must be rejected with an error rather than silently ignored. (Such errors cause the file to be discarded with a warning; in `tools` mode, known disallowed fields such as `telemetry` and `trust` are recognized as disallowed rather than unknown and skipped with a warning while preserving allowed fields.)
        2. `system_path` may be specified alongside fetch-related properties (`url` or `template`, along with `archive_path`). In this mode, `system_path` is preferred if the target executable exists on the system at execution time; if the file at `system_path` does not exist, Scrim falls back to fetching the tool. However, `system_path` cannot be combined with partial fetch definitions (all required fetch properties must still be validly specified).
        3. `template` is mutually exclusive with `url` and digests.
        4. Exactly one digest must be specified when fetching (digest algorithms are mutually exclusive).
        5. If a platform definition specifies `url` or a digest, both `url` and a digest must be present (neither can be provided without the other).
        6. `archive_path` cannot be provided if the tool doesn't resolve to a fetchable archive (i.e., no `url` or `template` is provided). If `archive_path` is omitted, Scrim defaults to `<tool_name>` at the root of the extracted directory for standard archives (`.tar.gz`, `.zip`, `.tar.xz`, etc.), and to `AppRun` at the root of the extracted directory for AppImage packages (`.AppImage`, `.appimage`).
        7. `system_path` MUST be an absolute path. Relative paths in `system_path` are rejected with an actionable error.
        8. Empty tool configurations are invalid. Every tool must specify a `system_path`, a `url` (with a digest), or a `template` (either via `default_platform` or under `platforms`). If neither `default_platform` nor `platforms` is provided when platform-specific fields are defined, configuration validation fails with an actionable error.
        9. Mixing tool-level platform properties with a `platforms` map within the same tool is forbidden.

    - **Configuration Caching**:
      - To eliminate YAML parsing overhead on repeat invocations, Scrim caches parsed configuration ASTs in binary format (`bincode`) under `<resolved_cache_dir>/config/`.
      - **Trust Isolation**: `untrusted` files are NEVER read from or written to the configuration cache.
      - **Per-File Caching**: Caching operates on individual trusted configuration files (`/etc/scrim/scrim.yaml`, `$XDG_CONFIG_HOME/scrim/scrim.yaml`, workspace `scrim.yaml` files, and imported files). Each configuration file's parsed representation is cached independently, keyed by the SHA-256 hash of `(canonical_path, layer_category, effective_trust_mode)` (`<sha256(...)>.bin`), preventing trust-mode transitions or cross-layer imports of the same file from leaking untrusted elements or thrashing cache entries. Cached files store raw (unexpanded) `trust` rule paths so `~` expansion always reflects the current `$HOME`.
      - **Freshness & Invalidation**: When reading a configuration file, Scrim inspects the cache entry header:
        - Scrim compares the recorded source file modification time (`mtime`) and file size (`size`), along with the layer category and effective trust mode, against the current load context and filesystem `stat` of the source YAML file.
        - The cache entry also records an incremented cache schema version and Scrim version/commit identifier. If the Scrim binary or cache format changes, existing cache entries are automatically treated as misses.
        - If `mtime`, `size`, layer/trust metadata, and version match, Scrim deserializes the cached AST directly via `bincode`, bypassing YAML text tokenization and parsing entirely.
        - If the cache entry is missing, corrupted, or stale, Scrim parses the YAML file (respecting the effective trust mode), applies file-scoped desugaring, and writes an updated cache entry.
      - **Atomic Updates & Concurrency**: Cache writes use atomic replacement: Scrim writes the binary payload to a unique temporary file in the cache directory and renames it to the target cache filename. This prevents concurrent proxy processes from observing partially written cache files.
      - **Post-Fork Background Persistence**: On tool execution paths (proxy shims and `scrim run`), all work related to persisting cache updates—including binary serialization via `bincode`, temporary file creation, and atomic filesystem renames—is deferred to run post-`fork()` in the background child process. The parent process immediately calls `execve()` for the target tool without waiting for cache encoding or disk I/O. For commands without tool execution (e.g., `scrim config`, `scrim links`, `scrim fetch`, `scrim prune`), cache writes occur synchronously.
      - **Fault Tolerance**: Configuration caching is strictly an optimization. If cache reads or writes fail for any reason (e.g., read-only filesystem, permission denial, corrupted binary data), Scrim fails open: it silently falls back to standard YAML parsing and execution proceeds without interruption.

3.  **Execution**:
    - If the tool specifies both a `system_path` and fetch configuration (or template):
      - At execution time, Scrim checks whether the executable at `system_path` exists on the filesystem. If it exists, Scrim uses the local executable directly.
      - If the file at `system_path` does not exist, Scrim falls back to fetching the tool as described below.
    - If only `system_path` is specified, execute it directly.
    - If only fetch configuration (or `template`) is specified (or when falling back from a missing `system_path`), the resolved version needs to be **Fetched**: check the tools cache directory (`<resolved_cache_dir>/tools/`). Following the [XDG Base Directory Specification][xdg-basedir], the base cache directory `<resolved_cache_dir>` is `<resolved_xdg_cache_home>/scrim`, where `<resolved_xdg_cache_home>` is resolved as:
        1. Environment variable: `XDG_CACHE_HOME`, if set, non-empty, and an absolute path.
        2. Default location: `~/.cache` (falling back to `./.cache` if `$HOME` is unset).

      Tool cache entries are partitioned by `<cache_tool_name>` under `<resolved_cache_dir>/tools/<cache_tool_name>/`, where `<cache_tool_name>` is the referenced template's name if the tool specifies `template: <name>`, or the tool's own name otherwise (so templated tools such as `gofmt` with `template: go` share `<resolved_cache_dir>/tools/go/` without duplicating downloads or storage). Two entries must exist in `<resolved_cache_dir>/tools/<cache_tool_name>/` for a cache hit: a subdirectory named `<digest_algorithm>:<digest_value>`, and a file named `<digest_algorithm>:<digest_value>.url` which must contain the specified URL. Caching by both `<digest_algorithm>:<digest_value>` and `url` ensures that updating the tool's `url` in `scrim.yaml` without changing the digest will not continue executing the old version.
    - If missing or if the cached URL does not match the configured `url`, Scrim continues to download the tool from the specified `url`. During download, Scrim computes the actual digest in a streaming manner using the specified digest algorithm. If the computed digest does not match the configured digest, Scrim aborts execution and reports an actionable verification error displaying the algorithm, expected digest, and actual digest, facilitating easy configuration updates. If the digest matches, Scrim records the URL in `<resolved_cache_dir>/tools/<cache_tool_name>/<digest_algorithm>:<digest_value>.url` (supporting multiple verified source URLs, such as mirrors, on separate lines), extracts the archive (if applicable), and executes the tool. Fetching is implemented entirely using native Rust crates (`ureq`, `sha2`, `tar`, `flate2`, `zip`, `lzma-rs`, `backhand`) to eliminate external shell command dependencies (`curl`, digest utilities, `tar`, `unzip`, `xz`, `unsquashfs`, FUSE) and ensure Scrim is a truly self-contained binary.
        - **Concurrency Safety & Cache Poisoning**: To prevent multiple Scrim processes from corrupting the cache or using a partially downloaded file, downloads are written to a temporary file (`tempfile::NamedTempFile`) inside `<resolved_cache_dir>/tools/<cache_tool_name>/` (with temporary unpack directories created in the same parent) and only atomically persisted to the final cache destination upon successful verification.
        - **LRU Timestamp Tracking (`mtime` on `.url`)**: The modification time (`mtime`) of `<digest_algorithm>:<digest_value>.url` serves as the cache entry's last-used (LRU) timestamp for `scrim prune --older-than`. It is initialized when `.url` is written on fetch, refreshed synchronously on `scrim fetch` cache hits, and refreshed post-fork in the background auxiliary child whenever a cached tool is executed (keeping LRU updates completely off the execution hot path).
        - **Streaming Hash Optimization**: To maximize performance during fetching, the cryptographic digest is computed in memory via a custom streaming writer concurrently with the download stream, completely eliminating the penalty of double-reading the payload from disk.
        - **System & Custom Root Certificate Support (TLS / Proxies)**: To support enterprise networks, corporate TLS inspection/intercepting proxies, and hermetic sandboxes, tool downloads over HTTPS respect host system trust stores and custom certificate authorities specified via `SSL_CERT_FILE` (or system CA bundles / OS trust stores such as `/etc/ssl/certs/ca-certificates.crt` on Linux and Keychain on macOS). `SSL_CERT_FILE` is captured at the application entrypoint (`AppEnvironment`) and passed explicitly to the fetcher; when set and non-empty, Scrim loads PEM root certificates from that file into `ureq`'s `RootCerts::Specific` (ensuring consistent `SSL_CERT_FILE` support on both Linux and macOS, since `rustls-platform-verifier`'s Apple `SecTrust` backend does not consult `SSL_CERT_FILE`). When unset or empty, `ureq` is configured with the `platform-verifier` feature and `RootCerts::PlatformVerifier` to validate certificates against the host OS trust store.
        - **IPv4 & IPv6 Dual-Stack Support**: The HTTP fetching client supports both IPv4 and IPv6 network connectivity, resolving dual-stack endpoints and handling IPv6 literal addresses in URLs (e.g., `http://[::1]:<port>/...`).
        - **Archive Format Support**: Scrim supports compressed archives and packages for fetched tools, automatically recognized by file extension (ignoring URL query parameters):
            - **Gzip-compressed tar archives**: `.tar.gz`, `.tgz` (decompressed via `flate2` and extracted via `tar`).
            - **Zip archives**: `.zip` (extracted via `zip`).
            - **XZ-compressed tar archives**: `.tar.xz`, `.txz`, `.xz` (decompressed via pure-Rust `lzma-rs` and extracted via `tar`).
            - **AppImage packages**: `.AppImage`, `.appimage`. Scrim supports Type 2 AppImages by natively parsing the ELF headers to locate the embedded SquashFS filesystem offset, and extracting the filesystem using pure Rust without requiring external tools or FUSE (`libfuse`). Type 1 AppImages (ISO 9660 based) are deprecated and explicitly rejected with an actionable error. If `archive_path` is omitted in the tool configuration, Scrim automatically defaults to executing `AppRun` at the root of the extracted image.
            All archives are unpacked into a temporary directory before atomic relocation to the cache path, and target binaries are verified to exist, checked not to be symlinks outside of the extracted directory, and marked executable (`0o755`).

4.  **PATH Fallback for Undefined Proxy Commands**:
    When Scrim is invoked as a proxy shim (i.e. `argv[0]` is `<tool>`, not `scrim`) and the tool is not defined in the aggregated configuration across any layer:
    - Scrim inspects the `PATH` environment variable (captured at application entrypoint in `AppEnvironment`) to search for an external executable matching the command name.
    - **Loop Prevention**: Scrim iterates through the directories in `PATH` in order. To prevent infinite loops caused by re-executing Scrim itself (such as the invoked symlink, hardlink, or any other links in `PATH` pointing to the `scrim` binary), Scrim compares each candidate's file identity (device and inode, or canonical path) against the currently running `scrim` executable. Any candidate resolving to the `scrim` binary is skipped.
    - **Execution**: If a valid executable file is found in a subsequent `PATH` directory, Scrim resolves to this binary, records telemetry if enabled, and executes it directly via `execve`.
    - **Command Not Found (Exit Status 127)**: Following standard POSIX shell conventions ([POSIX.1-2017 Section 2.8.2 "Exit Status for Commands"][posix-shell-exit]), if no matching executable is found across all directories in `PATH`, Scrim terminates with exit status `127` and an attributed error: `[Scrim] <tool_name>: command not found`.
    - **Execution Failure (Exit Status 126)**: Following standard POSIX command execution conventions ([POSIX.1-2017 Section 2.8.2 "Exit Status for Commands"][posix-shell-exit]), if an executable has been resolved but execution fails when invoking `execve`, Scrim terminates with exit status `126`.
    - **Scope**: PATH fallback applies strictly to proxy invocations (`argv[0] != "scrim"`). Management CLI commands (`scrim run`, `scrim which`, `scrim fetch`) operate strictly on tools declared in the aggregated configuration; attempting to run, query, or fetch an unconfigured tool via the management CLI terminates with exit status `1` and an error indicating the tool was not found in config.

### Execution
To minimize overhead, Scrim will use `execve` (on Unix) to replace the current process with the target tool process. This ensures there is no "parent" Scrim process hanging around during tool execution. If `execve` returns (indicating invocation failure for any reason, such as permission denial, format error, or corrupted binary), Scrim reports an attributed error and terminates with exit status `126` following standard POSIX conventions ([POSIX.1-2017 Section 2.8.2][posix-shell-exit]).

### Auxiliary Background Tasks (Telemetry & Cache Persistence)
Telemetry gathering, configuration cache updates, and tool cache LRU timestamp updates run as non-blocking background tasks during tool execution.
- **Constraint**: Must never block or cause the tool to fail.
- **Implementation**:
    - If no telemetry sinks are configured, no configuration files require cache updates, and no cached tool LRU timestamp update is needed (e.g., `system_path` or `PATH` fallback invocations), Scrim skips forking completely (no `fork()`).
    - Otherwise, Scrim calls `fork()` **once** before executing the target tool.
    - The **Parent** process immediately calls `execve()` for the target tool to preserve the original PID and environment.
    - The **Child** process detaches inherited standard I/O (`stdin`, `stdout`, and `stderr` redirected to `/dev/null` or closed) so callers capturing output via pipes never block waiting for EOF from the child. It then executes any pending auxiliary work:
        1. **Configuration Cache Persistence**: Serializes newly parsed configuration ASTs via `bincode` and atomically writes them to `<resolved_cache_dir>/config/`.
        2. **Telemetry Logging**: Creates any missing parent directories, formats the JSON log entry once, and appends it to each unique resolved file sink.
        3. **Tool Cache LRU Timestamp Update**: Updates the modification time (`mtime`) of the executed cached tool's `.url` file to the current time to track recency for `scrim prune --older-than`.
        All filesystem, serialization, and I/O errors in the child process are silently ignored.
    - The child process terminates immediately via `_exit(0)`.
    - All directory creation, binary serialization, and file I/O occur strictly in the background child process, keeping auxiliary operations completely decoupled from the target tool's blocking execution path.
- **PATH Fallback Invocations**:
    - When a tool is executed via PATH fallback (for undefined tools), telemetry usage is recorded if at least one telemetry sink is configured in the active configuration.
    - The telemetry log entry retains the standard JSON structure (`tool`, `target`, `timestamp`), recording the tool name and the resolved path to the system binary (e.g., `{"tool": "node", "target": "/usr/bin/node", "timestamp": "..."}`).

### Logging & User Communication
Scrim avoids heavy external logging crates. Instead, it uses a lightweight, internal logging module with custom macros (e.g., `scrim_error!`, `scrim_progress!`) to ensure consistent attribution.

## Build & Project Structure
- Use Bazel with `rules_rust` for building the project.
- **Static Linking via musl**: Bazel and `rules_rust` are configured to target `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` to eliminate runtime dynamic C library dependencies and ensure universal portability across Linux distributions.
- **Global Allocator for musl (`dlmalloc`)**: musl libc's default allocator (`mallocng`) services application memory via `mmap` and aggressively unmaps empty size classes. In short-lived CLI and proxy workflows with high volumes of allocations during configuration parsing, this causes significant system call churn. On `musl` targets (`target_env = "musl"`), Scrim configures `dlmalloc` (`dlmalloc::GlobalDlmalloc`) as the global allocator to eliminate this system call overhead on startup without introducing C dependencies.
- **Modular Build Files & Packaging**: To maintain a clean architecture, avoid monolithic build files or libraries. Logical domains are partitioned into distinct Bazel packages with their own `BUILD.bazel` files.
- **Target Ordering within Build Files**: Within each `BUILD.bazel` file, targets must be ordered hierarchically with the highest-level targets first and lower-level dependencies below. Relevant test targets (`rust_test`) must be placed directly beneath their corresponding libraries.
- **Visibility Protection**: Packages must enforce least privilege through Bazel target visibilities. Targets should only be visible to packages that strictly require them, protecting architectural boundaries from inappropriate coupling.
- **Binary Version Stamping**: Release binaries are stamped with the Git commit hash using Bazel workspace status stamping (`--workspace_status_command`). A workspace status script (`tools/workspace_status.sh`) provides `STABLE_GIT_COMMIT`, which `rules_rust` embeds into the binary during stamped builds (`--stamp`). In unstamped builds, the commit hash is omitted.

### CI/CD
CI and releases are automated via GitHub Actions.
- The pipeline triggers on branch pushes as well as on version tags (e.g., `v*`).
- Branch pushes build and test the codebase to validate commits and maintain warm Bazel caches (Bazelisk, repository, and disk cache).
- It runs all unit and integration tests on both Linux and Darwin runners, and runs the manual performance validation test on Linux runners, ensuring regressions are not published.
- It builds statically linked Linux release binaries for `linux-x86_64` and `linux-aarch64`, and Darwin release binaries for `darwin-arm64` and `darwin-x86_64` using Bazel with workspace stamping enabled (`--stamp`), uploading the binaries as GitHub Actions workflow artifacts (`scrim-linux`, `scrim-darwin`) on every run.
- The binaries are published as GitHub Release artifacts (`scrim-linux-x86_64`, `scrim-linux-aarch64`, `scrim-darwin-arm64`, and `scrim-darwin-x86_64`) alongside the source code only when triggered by a version tag.
- Build status for `main` is tracked via a workflow status badge in `README.md`.

### Directory Layout
The project enforces the following prescriptive layout:
- `/src/`: Contains the executable binary target package (`/src/bin/`) and modular library subpackages corresponding to distinct architectural concerns (e.g., CLI parsing, configuration, caching/fetching, linking, logging, path lookup, resolution, telemetry, versioning).
- `/tests/`: Contains standard unit and integration tests as well as validation tests for benchmarks thresholds.
    - Benchmark threshold tests must be marked as `manual` and `exclusive` as they are not correctness tests and require dedicated machine resources to minimize timing noise and flakiness.
- `/benches/`: Contains the statistical microbenchmark harness code.
- `/tools/`: Contains build and workspace automation scripts (e.g., workspace status script for binary stamping).

## Testing & Performance

Performance is a primary design goal. To ensure Scrim remains thin and fast, we will implement rigorous performance monitoring.

### Performance Thresholds
- **Hot Path Overhead**: The net time added by Scrim (above executing the target binary directly) when a tool is already resolved (no fetch required) should be **< 2ms** on a realistic 50-tool configuration on an unthrottled CPU. This ensures that when tools are called in rapid, repeated succession (such as during builds), the cumulative overhead remains negligible. This threshold is currently enforced in CI on Linux (`opt + musl` static binary); reducing macOS dynamic-linking and code-signing startup overhead to meet the threshold on Darwin is tracked under [Future Work](#future-work).

### Microbenchmarks
- We use `criterion` to measure both isolated subsystems and End-to-End (E2E) hot-path proxy overhead:
    - **Config resolution (`config_resolution`)**: Layered discovery across user config (with `imports` and workspace trust), upward workspace search stopping at a `.git` boundary, and merging.
    - **Config parsing (`config_parsing_minimal`, `config_parsing_realistic`)**: YAML deserialization and file-scoped normalization for both a minimal (2-tool) config and a realistic 50-tool multi-platform config, exercising the release allocator behavior.
    - **Tool resolution (`resolve_tool`)**: Resolving a templated tool across a multi-platform configuration.
    - **E2E minimal shim overhead (`e2e_shim_minimal`)**: Net time added by Scrim proxying the host `true` binary (`/bin/true` on Linux, `/usr/bin/true` on macOS) via a 1-tool `system_path` configuration (user config trusting the workspace fixture) with telemetry disabled (baseline shim floor).
    - **E2E realistic shim overhead (`e2e_shim_realistic`)**: Net time added by Scrim proxying a cached fetched binary (host `true` binary copy + verified `.url` file) resolved via a `template` across layered user (which trusts the benchmark workspace fixture) + imported (50-tool) + nested workspace configs with a `.git` boundary and **file telemetry enabled** (writing to an isolated temporary log file, verifying telemetry does not regress hot-path latency).
- **Measurement Methodology & Isolation**:
    - E2E benchmarks measure **net added overhead** (`shim - direct`) using paired, interleaved executions inside Criterion's `iter_custom` (alternating direct host `true` and shim runs within each measurement batch, alternating execution order across iterations, and accumulating `shim_duration - direct_duration`). This cancels process-spawn baseline cost and prevents CPU frequency or load drift between baseline and shim measurements.
    - All benchmarks run in isolated temporary environments with explicit `HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, and `.git` boundaries so host configuration, caches, and telemetry logs never influence results or leak outside the fixture.
- **Release-Representative Build**:
    - Benchmarks and performance validation MUST execute against an optimized (`-c opt`), release-representative build matching the host OS's shipping binaries: statically linked `musl` (`//:musl_host`) on Linux, and `-c opt` on the host platform on macOS. This is enforced automatically in Bazel via a platform-aware build configuration transition on the benchmark binary dependency of the performance validation test, while keeping standard unit and integration tests fast under default test settings.
- Benchmarks are integrated into the Bazel build pipeline.

### Testing Strategy
- **Unit Tests**: Every core module must have high test coverage, maintained via localized unit tests within each package. Unit tests MUST live in separate `*_test.rs` source files (following Bazel naming conventions) and be declared as standalone `rust_test` targets using `srcs` rather than inline `#[cfg(test)]` modules inside production source files.
- **Integration Tests**: Bazel `sh_test` or `rust_test` targets that simulate:
    - Deeply nested project structures.
    - Missing configurations (falling back to global defaults).
    - Failed fetches and fallback behavior.
- **Telemetry Validation**: Tests to ensure that telemetry failure never impacts the main execution flow.
- **Performance Threshold Validation**: There must be a separate "manual" test target (tagged `manual` and `exclusive` to ensure isolated execution without noise from concurrent actions) which builds and runs the `criterion` benchmark suite in `-c opt` release-representative mode (`musl` on Linux, host platform on macOS), prints a summary of all benchmark results (`median` and `mean`), and automatically fails if the median net added overhead of `e2e_shim_realistic` exceeds the `< 2ms` threshold.

### Bug Regression Testing
- **Regression Prevention**: If a bug is discovered, a dedicated regression test must be written that clearly reproduces and elucidates the bug, ensuring it never returns.

## Future Work
- **Cache Inspection**: Commands or flags to inspect cached tools and report cache disk usage.
- **Home Directory Search Boundary**: Stop upward directory traversal for `scrim.yaml` at `$HOME` to prevent scanning system directories when outside of a repository.
- **Additional Telemetry Sinks**: Extend `telemetry` with additional non-file sink types (e.g., HTTP/OTLP endpoints or external command hooks) alongside `file`.
- **Configurable `file` Telemetry Format**: Support configuring the format and fields written by `file` telemetry sinks rather than hardcoding the JSON fields.
- **macOS Startup Performance & Code Signing**: Investigate and reduce macOS per-invocation process-launch overhead—including Apple Developer ID code signing/notarization for release binaries and avoiding eager dynamic linkage of `Security.framework`/`CoreFoundation.framework` on the hot path—so Darwin meets the `< 2ms` hot-path threshold and enables CI performance validation on macOS.

[xdg-basedir]: https://specifications.freedesktop.org/basedir/0.8/ "XDG Base Directory Specification (version 0.8)"
[posix-shell-exit]: https://pubs.opengroup.org/onlinepubs/9699919799/utilities/V3_chap02.html#tag_18_08_02 "IEEE Std 1003.1-2017 (POSIX.1) Shell Command Language - Exit Status for Commands"
