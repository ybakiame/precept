//! Product source identity, independent of the checkout served by the daemon.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Development,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub channel: Channel,
    #[serde(deserialize_with = "revision")]
    pub revision: Option<String>,
    pub dirty: Option<bool>,
}

fn revision<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(d)?;
    if let Some(sha) = &value
        && (!matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(serde::de::Error::custom("invalid build revision"));
    }
    Ok(value)
}

impl Build {
    pub fn current() -> Self {
        Self {
            channel: if option_env!("PRECEPT_RELEASE_BUILD") == Some("1") {
                Channel::Release
            } else {
                Channel::Development
            },
            revision: option_env!("PRECEPT_SOURCE_REV").map(str::to_owned),
            dirty: option_env!("PRECEPT_SOURCE_DIRTY").and_then(|v| v.parse().ok()),
        }
    }
    pub fn label(&self) -> String {
        let channel = match self.channel {
            Channel::Development => "dev",
            Channel::Release => "release",
        };
        let revision = self
            .revision
            .as_deref()
            .and_then(|s| s.get(..12))
            .unwrap_or("unknown");
        let suffix = match self.dirty {
            Some(true) => "-dirty",
            Some(false) => "",
            None => "-unverified",
        };
        format!("{channel}-{revision}{suffix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn build_metadata_accepts_only_source_identifiers() {
        let current = Build::current();
        assert_eq!(
            serde_json::from_value::<Build>(serde_json::to_value(&current).unwrap()).unwrap(),
            current
        );
        let mut value = serde_json::to_value(&current).unwrap();
        value["revision"] = serde_json::json!("private/value");
        assert!(serde_json::from_value::<Build>(value).is_err());
        let unknown = Build {
            channel: Channel::Development,
            revision: None,
            dirty: None,
        };
        assert_eq!(unknown.label(), "dev-unknown-unverified");
    }
}
