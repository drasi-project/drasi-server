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

//! Server settings that are a literal or an environment variable.
//!
//! A Server-wide setting (`host`, `port`, `logLevel`, telemetry endpoints)
//! is written as a plain value, as `${VAR}` / `${VAR:-default}`, or as
//! `{kind: EnvironmentVariable, name, default}`. Graph definitions use
//! DrasiLib's own reference forms instead.

use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// A literal value or an environment variable reference.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue<T>
where
    T: Serialize + DeserializeOwned + Clone,
{
    /// An environment variable, with the value used when it is unset.
    EnvironmentVariable {
        name: String,
        default: Option<String>,
    },
    /// A literal value.
    Static(T),
}

impl<T> Serialize for ConfigValue<T>
where
    T: Serialize + DeserializeOwned + Clone,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        match self {
            ConfigValue::EnvironmentVariable { name, default } => {
                let mut map = serializer.serialize_map(Some(2 + usize::from(default.is_some())))?;
                map.serialize_entry("kind", "EnvironmentVariable")?;
                map.serialize_entry("name", name)?;
                if let Some(default) = default {
                    map.serialize_entry("default", default)?;
                }
                map.end()
            }
            ConfigValue::Static(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T> Deserialize<'de> for ConfigValue<T>
where
    T: Serialize + DeserializeOwned + Clone + 'static,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::Error;
        let value = serde_json::Value::deserialize(deserializer)?;
        if let Some(kind) = value.get("kind").and_then(serde_json::Value::as_str) {
            if kind != "EnvironmentVariable" {
                return Err(D::Error::custom(format!(
                    "unknown kind `{kind}`; a Server setting is a value or an EnvironmentVariable"
                )));
            }
            let name = value
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| D::Error::missing_field("name"))?;
            let default = value
                .get("default")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            return Ok(ConfigValue::EnvironmentVariable {
                name: name.to_string(),
                default,
            });
        }
        if let serde_json::Value::String(text) = &value {
            if let Some(reference) = parse_environment_reference(text) {
                return Ok(reference);
            }
        }
        serde_json::from_value(value)
            .map(ConfigValue::Static)
            .map_err(|error| D::Error::custom(format!("invalid value: {error}")))
    }
}

fn parse_environment_reference<T>(text: &str) -> Option<ConfigValue<T>>
where
    T: Clone + Serialize + DeserializeOwned,
{
    let inner = text.strip_prefix("${")?.strip_suffix('}')?;
    Some(match inner.split_once(":-") {
        Some((name, default)) => ConfigValue::EnvironmentVariable {
            name: name.to_string(),
            default: Some(default.to_string()),
        },
        None => ConfigValue::EnvironmentVariable {
            name: inner.to_string(),
            default: None,
        },
    })
}

impl<T> Default for ConfigValue<T>
where
    T: Serialize + DeserializeOwned + Clone + Default,
{
    fn default() -> Self {
        ConfigValue::Static(T::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_references_round_trip() {
        let value: ConfigValue<u16> =
            serde_json::from_str(r#""${PORT:-8080}""#).expect("deserialize");
        assert_eq!(
            value,
            ConfigValue::EnvironmentVariable {
                name: "PORT".into(),
                default: Some("8080".into())
            }
        );
        let written = serde_json::to_string(&value).expect("serialize");
        assert_eq!(
            serde_json::from_str::<ConfigValue<u16>>(&written).expect("round trip"),
            value
        );
        assert!(
            serde_json::from_str::<ConfigValue<u16>>(r#"{"kind":"Secret","name":"x"}"#).is_err()
        );
        let literal: ConfigValue<u16> = serde_json::from_str("9000").expect("deserialize");
        assert_eq!(literal, ConfigValue::Static(9000));
    }
}
