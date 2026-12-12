// Copyright 2025 The Drasi Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Dynamic plugin loading using the Drasi Host SDK.
//!
//! Plugins are cdylib `.so`/`.dylib`/`.dll` files that export the plugin ABI.
//! Each registers its component, bootstrap and provider factories with the
//! Server's plugin registry, from which every instance is built.

use crate::plugin_registry::PluginRegistry;
use anyhow::Result;
use drasi_host_sdk::loader::{PluginLoader, PluginLoaderConfig};
use drasi_host_sdk::plugin_types::PluginKindEntry;
use log::{debug, info, warn};
use std::path::{Path, PathBuf};

/// File patterns for discovering cdylib plugins: Unix shared libraries
/// (`libdrasi_<name>.so` / `.dylib`) and Windows DLLs (`drasi_<name>.dll`).
///
/// # Security note
///
/// `dlopen` executes shared-library constructor functions before the plugin
/// ABI is checked, so any file matched by these patterns and present in the
/// plugin directory will have its constructors run. When plugin signature
/// verification is enabled (the default), `load_plugins` only loads files
/// from the cosign-verified allowlist. **When `--skip-verification` is used or
/// `verifyPlugins: false` is set, the plugin directory must be treated as a
/// trust boundary — only place files there that you trust to execute.**
const PLUGIN_FILE_PATTERNS: &[&str] = &["libdrasi_*", "drasi_*"];

/// Statistics from a cdylib plugin loading operation.
#[derive(Debug, Default)]
pub struct PluginLoadStats {
    pub plugins_loaded: usize,
    pub plugins_failed: usize,
    /// Shared libraries in the plugin directory that match no plugin file
    /// pattern and were not attempted.
    pub plugins_skipped: usize,
    /// The factories the loaded plugins registered.
    pub factories: usize,
    /// Rejected candidates, including incompatible ABI declarations.
    pub failures: Vec<(PathBuf, String)>,
    /// Per-plugin information for orchestrator registration.
    pub loaded_plugins: Vec<StartupPluginRecord>,
}

/// Information about a single plugin loaded at startup.
#[derive(Debug, Clone)]
pub struct StartupPluginRecord {
    pub plugin_id: String,
    pub file_path: PathBuf,
    pub kinds: Vec<PluginKindEntry>,
    pub plugin_version: String,
    pub sdk_version: String,
}

/// Load cdylib plugins from a directory and register them.
///
/// When `allowed_files` is `Some`, only plugins whose filename is in the
/// allowlist are loaded (plugin verification is enabled).
pub fn load_plugins(
    dir: &Path,
    registry: &mut PluginRegistry,
    allowed_files: Option<&std::collections::HashSet<String>>,
) -> Result<PluginLoadStats> {
    if !dir.exists() {
        debug!("cdylib plugin directory does not exist: {}", dir.display());
        return Ok(PluginLoadStats::default());
    }

    info!("Loading cdylib plugins from: {}", dir.display());

    let skipped_count = count_unmatched_shared_libs(dir, PLUGIN_FILE_PATTERNS);
    if skipped_count > 0 {
        warn!(
            "{skipped_count} shared-library file(s) in '{}' did not match any plugin file pattern and will not be loaded",
            dir.display()
        );
    }

    let config = if let Some(allowed) = allowed_files {
        anyhow::ensure!(
            allowed
                .iter()
                .all(|name| !name.contains(['*', '?', '[', ']', '/', '\\'])),
            "verified plugin allowlist must contain literal filenames, not patterns"
        );
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let is_plugin = PLUGIN_FILE_PATTERNS
                    .iter()
                    .any(|pat| matches_glob(pat, &name));
                if is_plugin && !allowed.contains(&name) {
                    warn!("Skipping unverified plugin: {name} (plugin verification is enabled)",);
                }
            }
        }
        PluginLoaderConfig {
            plugin_dir: dir.to_path_buf(),
            file_patterns: allowed.iter().cloned().collect(),
        }
    } else {
        PluginLoaderConfig {
            plugin_dir: dir.to_path_buf(),
            file_patterns: PLUGIN_FILE_PATTERNS.iter().map(|s| s.to_string()).collect(),
        }
    };

    let batch = PluginLoader::new(config).load_all()?;
    let mut stats = PluginLoadStats {
        plugins_skipped: skipped_count,
        plugins_failed: batch.failures.len(),
        failures: batch.failures,
        ..PluginLoadStats::default()
    };
    for (path, error) in &stats.failures {
        warn!("Failed to load plugin '{}': {error}", path.display());
    }

    for loaded in batch.loaded {
        let metadata = loaded.plugin.metadata().clone();
        let plugin_id = drasi_host_sdk::plugin_registry::plugin_id(&metadata);
        match registry.register_plugin(loaded.plugin) {
            Ok(kinds) => {
                info!(
                    "  [cdylib] {plugin_id}: {} kinds (ABI {})",
                    kinds.len(),
                    metadata.abi_version
                );
                stats.factories += kinds.len();
                stats.plugins_loaded += 1;
                stats.loaded_plugins.push(StartupPluginRecord {
                    plugin_id,
                    file_path: loaded.file_path,
                    kinds,
                    plugin_version: metadata.plugin.version.to_string(),
                    sdk_version: metadata.abi_version.to_string(),
                });
            }
            Err(error) => {
                warn!(
                    "Failed to register plugin '{}': {error:#}",
                    loaded.file_path.display()
                );
                stats.plugins_failed += 1;
                stats
                    .failures
                    .push((loaded.file_path, format!("{error:#}")));
            }
        }
    }

    info!(
        "cdylib plugin loading complete: {} loaded, {} failed, {} kinds",
        stats.plugins_loaded, stats.plugins_failed, stats.factories
    );
    Ok(stats)
}

/// Returns the number of shared-library files in `dir` whose names do not
/// match any of the given `patterns`.
///
/// Only regular files are considered — directories, symlinks, and other
/// non-regular entries are excluded even if their names end in `.so`/etc.
/// Only filenames that look like shared libraries are considered; other entries
/// (README files, YAML configs, etc.) are ignored entirely.
///
/// Note: this function performs its own `read_dir` pass *before* the SDK
/// loader's pass.  The two passes are inherently sequential; a pre-flight scan
/// is the only way to obtain an accurate "unmatched" count because the SDK
/// loader does not report which files it attempted but skipped.
fn count_unmatched_shared_libs(dir: &Path, patterns: &[&str]) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let is_regular_file = e.file_type().map(|t| t.is_file()).unwrap_or(false);
            let name = e.file_name();
            let name = name.to_string_lossy();
            is_regular_file
                && is_shared_lib(&name)
                && !patterns.iter().any(|pat| matches_glob(pat, &name))
        })
        .count()
}

/// Returns `true` if `name` looks like a shared-library filename.
///
/// Recognised extensions:
/// - `.so` (Linux)
/// - `.so.<N>...` where `<N>` is a digit — versioned Linux shared libraries
///   such as `libfoo.so.1` or `libfoo.so.1.2.3`.  Backup/disabled files like
///   `libfoo.so.bak` or `libfoo.so.disabled` are intentionally excluded.
/// - `.dylib` (macOS)
/// - `.dll` (Windows)
fn is_shared_lib(name: &str) -> bool {
    if name.ends_with(".so") || name.ends_with(".dylib") || name.ends_with(".dll") {
        return true;
    }
    // Versioned Linux shared library: `.so.` followed immediately by a digit.
    if let Some((_, version)) = name.split_once(".so.") {
        return version.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    false
}

/// Simple glob pattern matching for plugin file patterns (e.g., `libdrasi_source_*`).
fn matches_glob(pattern: &str, name: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        name.starts_with(prefix)
    } else {
        name == pattern
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── matches_glob ────────────────────────────────────────────────────────

    #[test]
    fn matches_glob_prefix_wildcard() {
        assert!(matches_glob("libdrasi_*", "libdrasi_source_mock.so"));
        assert!(matches_glob("libdrasi_*", "libdrasi_reaction_log.so"));
        assert!(matches_glob("libdrasi_*", "libdrasi_secret-store_file.so"));
        assert!(matches_glob("drasi_*", "drasi_source_mock.dll"));
    }

    #[test]
    fn matches_glob_prefix_wildcard_no_false_positives() {
        assert!(!matches_glob("libdrasi_*", "notdrasi_source_mock.so"));
        assert!(!matches_glob("drasi_*", "libdrasi_source_mock.so"));
    }

    #[test]
    fn matches_glob_exact() {
        assert!(matches_glob("exact_name.so", "exact_name.so"));
        assert!(!matches_glob("exact_name.so", "other_name.so"));
    }

    // ── is_shared_lib ───────────────────────────────────────────────────────

    #[test]
    fn is_shared_lib_recognises_platforms() {
        assert!(is_shared_lib("libfoo.so"));
        assert!(is_shared_lib("libfoo.so.1"));
        assert!(is_shared_lib("libfoo.so.1.2.3"));
        assert!(is_shared_lib("libfoo.dylib"));
        assert!(is_shared_lib("foo.dll"));
    }

    #[test]
    fn is_shared_lib_ignores_backup_and_other_files() {
        // Non-library files
        assert!(!is_shared_lib("README.md"));
        assert!(!is_shared_lib("plugin.yaml"));
        assert!(!is_shared_lib("libfoo.a"));
        assert!(!is_shared_lib("libfoo.rlib"));
        // Backup / disabled files — `.so.` present but version suffix is not a digit
        assert!(!is_shared_lib("libfoo.so.bak"));
        assert!(!is_shared_lib("libfoo.so.disabled"));
        assert!(!is_shared_lib("libfoo.so.old"));
        assert!(!is_shared_lib("config.so.orig"));
    }

    // ── PLUGIN_FILE_PATTERNS covers all known plugin types ──────────────────

    #[test]
    fn plugin_file_patterns_cover_all_known_types() {
        let known_files = [
            // underscored type names — Linux
            "libdrasi_source_mock.so",
            "libdrasi_reaction_log.so",
            "libdrasi_bootstrap_postgres.so",
            "libdrasi_secret_store_file.so",
            "libdrasi_identity_provider_oidc.so",
            // hyphenated type names (OCI registry convention)
            "libdrasi_secret-store_file.so",
            // macOS variants
            "libdrasi_source_mock.dylib",
            "libdrasi_reaction_log.dylib",
            "libdrasi_secret-store_file.dylib",
            "drasi_source_mock.dylib",
            // Windows / no lib prefix
            "drasi_source_mock.dll",
            "drasi_reaction_log.dll",
            "drasi_bootstrap_postgres.dll",
            "drasi_secret_store_file.dll",
            "drasi_identity_provider_oidc.dll",
        ];
        for file in &known_files {
            let matched = PLUGIN_FILE_PATTERNS
                .iter()
                .any(|pat| matches_glob(pat, file));
            assert!(matched, "PLUGIN_FILE_PATTERNS did not match {file}");
        }
    }

    // ── count_unmatched_shared_libs ─────────────────────────────────────────

    #[test]
    fn count_unmatched_shared_libs_counts_unrecognised_libraries() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();

        // A drasi plugin — should be matched and NOT counted as skipped.
        std::fs::write(p.join("libdrasi_source_mock.so"), b"").unwrap();
        // A non-drasi shared library — should be counted as skipped.
        std::fs::write(p.join("libsomething_else.so"), b"").unwrap();
        // A non-library file — should be ignored entirely.
        std::fs::write(p.join("README.md"), b"").unwrap();
        // A backup file — not a shared lib, should not be counted.
        std::fs::write(p.join("libfoo.so.bak"), b"").unwrap();
        // A directory whose name looks like a shared lib — not a regular file,
        // should not be counted.
        std::fs::create_dir(p.join("libfake.so")).unwrap();

        let skipped = count_unmatched_shared_libs(p, PLUGIN_FILE_PATTERNS);
        assert_eq!(skipped, 1);
    }

    #[test]
    fn count_unmatched_shared_libs_returns_zero_when_all_match() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::write(p.join("libdrasi_source_mock.so"), b"").unwrap();
        std::fs::write(p.join("libdrasi_reaction_log.so"), b"").unwrap();

        let skipped = count_unmatched_shared_libs(p, PLUGIN_FILE_PATTERNS);
        assert_eq!(skipped, 0);
    }

    #[test]
    fn count_unmatched_shared_libs_returns_zero_for_missing_dir() {
        let dir = tempfile::tempdir().unwrap();
        let missing_dir = dir.path().join("missing");

        let skipped = count_unmatched_shared_libs(&missing_dir, PLUGIN_FILE_PATTERNS);
        assert_eq!(skipped, 0);
    }
}
