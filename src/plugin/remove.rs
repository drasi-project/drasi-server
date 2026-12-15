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

use anyhow::Result;
use std::collections::HashSet;
use std::fs;

use drasi_server::plugin_lockfile::PluginLockfile;
use drasi_server::plugin_operations::{
    is_plugin_binary, is_wildcard_pattern, plugin_reference_from_filename, wildcard_match,
};

use crate::cli_styles;

/// Remove an installed plugin.
pub fn remove(reference: &str, plugins_dir: &std::path::Path) -> Result<()> {
    if !plugins_dir.exists() {
        println!(
            "{}",
            cli_styles::error(&format!(
                "Plugins directory does not exist: {}",
                plugins_dir.display()
            ))
        );
        return Err(super::command_failed());
    }

    let is_wildcard = is_wildcard_pattern(reference);
    let mut removed_filenames: Vec<String> = Vec::new();
    let installed = PluginLockfile::read(plugins_dir).ok().flatten();
    let matches = |value: &str| {
        if is_wildcard {
            wildcard_match(reference, value)
        } else {
            reference == value
        }
    };
    for entry in fs::read_dir(plugins_dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_plugin_binary(&name) {
            continue;
        }
        let named = plugin_reference_from_filename(&name).is_some_and(|name| matches(&name));
        let locked = installed.as_ref().is_some_and(|lockfile| {
            lockfile
                .iter()
                .any(|(key, entry)| entry.filename == name && matches(key))
        });
        if matches(&name) || named || locked {
            fs::remove_file(entry.path())?;
            println!("{}", cli_styles::success(&format!("Removed {name}")));
            removed_filenames.push(name);
        }
    }

    if removed_filenames.is_empty() {
        println!(
            "{}",
            cli_styles::error(&format!("Plugin not found: {reference}"))
        );
        return Err(super::command_failed());
    }

    // Update lockfile: remove entries by key/pattern/filename.
    let lockfile_dir = plugins_dir;
    if let Ok(Some(mut lockfile)) = PluginLockfile::read(lockfile_dir) {
        let removed_set: HashSet<&str> = removed_filenames.iter().map(String::as_str).collect();
        let mut keys_to_remove: HashSet<String> = lockfile
            .iter()
            .filter_map(|(key, entry)| {
                let reference_match = plugin_reference_from_filename(&entry.filename)
                    .as_deref()
                    .is_some_and(|kind| wildcard_match(reference, kind));
                let wildcard_entry_match = is_wildcard
                    && (wildcard_match(reference, key)
                        || wildcard_match(reference, &entry.filename)
                        || reference_match);
                let direct_key_match = !is_wildcard && key == reference;
                if removed_set.contains(entry.filename.as_str())
                    || direct_key_match
                    || wildcard_entry_match
                {
                    Some(key.clone())
                } else {
                    None
                }
            })
            .collect();

        // Keep existing stale-entry cleanup behavior.
        keys_to_remove.extend(lockfile.iter().filter_map(|(key, entry)| {
            if !plugins_dir.join(&entry.filename).exists() {
                Some(key.clone())
            } else {
                None
            }
        }));

        for key in &keys_to_remove {
            lockfile.remove(key);
        }

        if !keys_to_remove.is_empty() {
            let _ = lockfile.write(lockfile_dir);
            println!("{}", cli_styles::detail("Updated plugins.lock"));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use drasi_server::plugin_operations::{plugin_reference_from_filename, wildcard_match};

    #[test]
    fn test_plugin_reference_from_filename() {
        assert_eq!(
            plugin_reference_from_filename("libdrasi_source_postgres.so").as_deref(),
            Some("plugin/source-postgres")
        );
        assert_eq!(
            plugin_reference_from_filename("drasi_reaction_log.dll").as_deref(),
            Some("plugin/reaction-log")
        );
        assert_eq!(
            plugin_reference_from_filename("libdrasi_bootstrap_provider_postgres.dylib").as_deref(),
            Some("plugin/bootstrap-provider-postgres")
        );
        assert!(plugin_reference_from_filename("not-a-plugin.txt").is_none());
    }

    #[test]
    fn test_wildcard_match() {
        assert!(wildcard_match("plugin/source-*", "plugin/source-postgres"));
        assert!(wildcard_match(
            "plugin/*-postgres",
            "plugin/source-postgres"
        ));
        assert!(wildcard_match("libdrasi_*", "libdrasi_source_postgres.so"));
        assert!(wildcard_match(
            "plugin/source-postgre?",
            "plugin/source-postgres"
        ));
        assert!(!wildcard_match(
            "plugin/reaction-*",
            "plugin/source-postgres"
        ));
    }

    #[test]
    fn removes_current_plugin_references_without_inferring_a_role() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        for (reference, filename) in [
            ("plugin/mock", "libdrasi_mock.dylib"),
            (
                "plugin/bootstrap-provider-postgres",
                "libdrasi_bootstrap_provider_postgres.dylib",
            ),
            (
                "plugin/continuous-model-query",
                "libdrasi_continuous_model_query.dylib",
            ),
            (
                "plugin/state-store-garnet",
                "libdrasi_state_store_garnet.dylib",
            ),
        ] {
            std::fs::write(directory.path().join(filename), b"plugin")?;
            super::remove(reference, directory.path())?;
            assert!(!directory.path().join(filename).exists());
        }
        Ok(())
    }

    #[test]
    fn wildcard_removes_only_the_named_plugin_family() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        for filename in [
            "libdrasi_bootstrap_provider_http.dylib",
            "libdrasi_bootstrap_provider_postgres.dylib",
            "libdrasi_mock.dylib",
        ] {
            std::fs::write(directory.path().join(filename), b"plugin")?;
        }
        super::remove("plugin/bootstrap-provider-*", directory.path())?;
        assert!(!directory
            .path()
            .join("libdrasi_bootstrap_provider_http.dylib")
            .exists());
        assert!(!directory
            .path()
            .join("libdrasi_bootstrap_provider_postgres.dylib")
            .exists());
        assert!(directory.path().join("libdrasi_mock.dylib").exists());
        Ok(())
    }
}
