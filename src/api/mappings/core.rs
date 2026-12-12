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

//! Resolution of Server settings written as [`ConfigValue`]s.

use std::collections::HashMap;
use std::str::FromStr;

use serde::{de::DeserializeOwned, Serialize};
use thiserror::Error;

use crate::api::models::ConfigValue;

#[derive(Debug, Error)]
pub enum ResolverError {
    #[error("Environment variable '{0}' not found and no default provided")]
    EnvVarNotFound(String),

    #[error("Failed to parse value: {0}")]
    ParseError(String),
}

/// Resolves Server settings from the process environment, or from fixed
/// overrides in place of it.
#[derive(Debug, Clone, Default)]
pub struct DtoMapper {
    overrides: Option<HashMap<String, String>>,
}

impl DtoMapper {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resolve environment variables from `overrides` only.
    pub fn with_overrides(overrides: HashMap<String, String>) -> Self {
        Self {
            overrides: Some(overrides),
        }
    }

    fn variable(&self, name: &str) -> Option<String> {
        match &self.overrides {
            Some(overrides) => overrides.get(name).cloned(),
            None => std::env::var(name).ok(),
        }
    }

    /// Resolve a string setting.
    pub fn resolve_string(&self, value: &ConfigValue<String>) -> Result<String, ResolverError> {
        self.resolve_typed(value)
    }

    /// Resolve a setting, parsing an environment value as `T`.
    pub fn resolve_typed<T>(&self, value: &ConfigValue<T>) -> Result<T, ResolverError>
    where
        T: Serialize + DeserializeOwned + Clone + FromStr,
        T::Err: std::fmt::Display,
    {
        match value {
            ConfigValue::Static(value) => Ok(value.clone()),
            ConfigValue::EnvironmentVariable { name, default } => {
                let text = self
                    .variable(name)
                    .or_else(|| default.clone())
                    .ok_or_else(|| ResolverError::EnvVarNotFound(name.clone()))?;
                text.parse::<T>().map_err(|error| {
                    ResolverError::ParseError(format!("'{text}' from '{name}': {error}"))
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_replace_the_environment_and_defaults_fill_gaps() {
        let mapper = DtoMapper::with_overrides(HashMap::from([("PORT".into(), "9000".into())]));
        let port: ConfigValue<u16> = ConfigValue::EnvironmentVariable {
            name: "PORT".into(),
            default: None,
        };
        assert_eq!(mapper.resolve_typed(&port).expect("port"), 9000);
        let host: ConfigValue<String> = ConfigValue::EnvironmentVariable {
            name: "HOST".into(),
            default: Some("localhost".into()),
        };
        assert_eq!(mapper.resolve_string(&host).expect("host"), "localhost");
        let missing: ConfigValue<String> = ConfigValue::EnvironmentVariable {
            name: "MISSING".into(),
            default: None,
        };
        assert!(mapper.resolve_string(&missing).is_err());
    }
}
