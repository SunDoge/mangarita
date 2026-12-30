//! Accounts, their availability and the reader selection are saved atomically.
//! Neither the project file nor the non-secret settings file contains a key.
use super::{Error, write_json};
use manga_ai::{DEEPSEEK_BASE_URL, DEEPSEEK_FLASH, Protocol};
use serde::{Deserialize, Serialize};
use std::path::Path;
use zeroize::Zeroizing;

fn default_enabled() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Provider {
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub name: String,
    /// The selected template, independent of the user-editable name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    pub protocol: Protocol,
    pub base_url: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: Zeroizing<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<manga_ai::CustomHeader>,
}

/// A shortcut for creating a connection. Persist the actual model and endpoint,
/// so changing defaults never silently redirects a saved key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub protocol: Protocol,
    pub base_url: &'static str,
    pub model: &'static str,
}

impl Preset {
    pub const DEEPSEEK: Self = Self {
        name: "DeepSeek",
        protocol: Protocol::OpenAi,
        base_url: DEEPSEEK_BASE_URL,
        model: DEEPSEEK_FLASH,
    };
    pub const OPENROUTER: Self = Self {
        name: "OpenRouter",
        protocol: Protocol::OpenAi,
        base_url: manga_ai::OPENROUTER_BASE_URL,
        model: manga_ai::OPENROUTER_TEXT_MODEL,
    };
    pub const OPENAI: Self = Self {
        name: "OpenAI",
        protocol: Protocol::OpenAi,
        base_url: manga_ai::OPENAI_BASE_URL,
        model: "gpt-4.1-mini",
    };
    pub const ANTHROPIC: Self = Self {
        name: "Anthropic",
        protocol: Protocol::Anthropic,
        base_url: manga_ai::ANTHROPIC_BASE_URL,
        model: "claude-haiku-4-5",
    };
    pub const ALL: [Self; 4] = [
        Self::DEEPSEEK,
        Self::OPENROUTER,
        Self::OPENAI,
        Self::ANTHROPIC,
    ];

    pub fn provider(self) -> Provider {
        Provider {
            enabled: true,
            name: self.name.into(),
            preset: Some(self.name.into()),
            protocol: self.protocol,
            base_url: self.base_url.into(),
            model: self.model.into(),
            api_key: Zeroizing::default(),
            headers: Vec::new(),
        }
    }
}

impl Provider {
    // A custom endpoint stays editable, even if it happens to use an official URL.
    // If a saved preset has since changed, keep showing the actual connection.
    pub fn matching_preset(&self) -> Option<Preset> {
        let name = self.preset.as_deref()?;
        Preset::ALL
            .into_iter()
            .find(|p| p.name == name && p.protocol == self.protocol && p.base_url == self.base_url)
    }
}

// Indexes are local to this list. Jobs snapshot the selected connection.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Providers {
    active: Option<usize>,
    providers: Vec<Provider>,
}

impl From<Preset> for Providers {
    fn from(preset: Preset) -> Self {
        Self {
            active: Some(0),
            providers: vec![preset.provider()],
        }
    }
}

impl Providers {
    pub fn active(&self) -> Option<&Provider> {
        self.providers.get(self.active?).filter(|p| p.enabled)
    }

    pub fn index(&self) -> Option<usize> {
        self.active
    }

    pub fn entries(&self) -> &[Provider] {
        &self.providers
    }

    /// Keep the original indexes when the reader hides disabled connections.
    pub fn enabled(&self) -> impl Iterator<Item = (usize, &Provider)> {
        self.providers.iter().enumerate().filter(|(_, p)| p.enabled)
    }

    pub fn select(&mut self, index: usize) -> Result<(), Error> {
        if !self.providers.get(index).is_some_and(|p| p.enabled) {
            return Err(Error::Invalid);
        }
        self.active = Some(index);
        Ok(())
    }

    pub fn set_enabled(&mut self, index: usize, enabled: bool) -> Result<(), Error> {
        self.providers.get_mut(index).ok_or(Error::Invalid)?.enabled = enabled;
        // Never silently redirect the next page of OCR text to another service.
        if !enabled && self.active == Some(index) {
            self.active = None;
        }
        Ok(())
    }

    pub fn save_entry(&mut self, editing: Option<usize>, mut entry: Provider) -> Result<(), Error> {
        self.check_entry(editing.unwrap_or(self.providers.len()), &entry)?;
        if let Some(index) = editing {
            let current = self.providers.get_mut(index).ok_or(Error::Invalid)?;
            entry.enabled = current.enabled;
            *current = entry;
        } else {
            if self.providers.is_empty() && entry.enabled {
                self.active = Some(0);
            }
            self.providers.push(entry);
        }
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> Result<(), Error> {
        if index >= self.providers.len() {
            return Err(Error::Invalid);
        }
        self.providers.remove(index);
        self.active = match self.active {
            Some(i) if i == index => None,
            Some(i) if i > index => Some(i - 1),
            other => other,
        };
        Ok(())
    }

    fn check_entry(&self, index: usize, entry: &Provider) -> Result<(), Error> {
        if entry.name.trim().is_empty() || entry.name.chars().any(char::is_control) {
            return Err(Error::Provider {
                reason: "请填写服务商名称。",
            });
        }
        if self
            .providers
            .iter()
            .enumerate()
            .any(|(i, p)| i != index && p.name.trim().eq_ignore_ascii_case(entry.name.trim()))
        {
            return Err(Error::Provider {
                reason: "服务商名称已存在，请换一个名称。",
            });
        }
        if entry.model.trim().is_empty() {
            return Err(Error::Provider {
                reason: "请填写模型 ID。",
            });
        }
        manga_ai::validate_headers(&entry.headers).map_err(|source| Error::Api { source })?;
        // A blank key is a deliberate way to remove a saved credential.
        if entry.api_key.is_empty() {
            entry.protocol.endpoint(&entry.base_url)
        } else {
            entry.protocol.request_url(&entry.base_url, &entry.api_key)
        }
        .map_err(|source| Error::Api { source })?;
        Ok(())
    }

    fn validate(&self) -> Result<(), Error> {
        if self.active.is_some() && self.active().is_none() {
            return Err(Error::Invalid);
        }
        for (index, provider) in self.providers.iter().enumerate() {
            self.check_entry(index, provider)?;
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, Error> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => return Err(Error::Io { source }),
        };
        let profiles: Self = serde_json::from_slice(&bytes).map_err(|_| Error::Credentials)?;
        profiles.validate()?;
        Ok(profiles)
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        self.validate()?;
        write_json(self, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_protocol_profiles_survive_switch_rename_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.json");
        assert!(Providers::load(&path).unwrap().active().is_none());
        let mut book = Providers::load(&path).unwrap();
        assert!(book.remove(0).is_err());
        let mut first = Preset::DEEPSEEK.provider();
        assert!(book.save_entry(Some(0), first.clone()).is_err());
        first.api_key = Zeroizing::new("fixture-token".into());
        book.save_entry(None, first).unwrap();
        for (name, preset, token) in [
            ("Main", Preset::OPENAI, "one"),
            ("Backup", Preset::OPENROUTER, "two"),
            ("Claude", Preset::ANTHROPIC, "three"),
        ] {
            let mut item = preset.provider();
            item.name = name.into();
            item.api_key = Zeroizing::new(token.into());
            book.save_entry(None, item).unwrap();
        }
        book.select(2).unwrap();
        book.save(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let mut book = Providers::load(&path).unwrap();
        assert_eq!(book.active().unwrap().name, "Backup");
        assert_eq!(book.active().unwrap().api_key.as_str(), "two");
        let mut entry = book.active().unwrap().clone();
        entry.name = "main".into();
        assert!(book.save_entry(Some(2), entry.clone()).is_err());
        entry.name = "New".into();
        entry.api_key = Zeroizing::default();
        book.save_entry(Some(2), entry).unwrap();
        book.save(&path).unwrap();
        let mut book = Providers::load(&path).unwrap();
        assert_eq!(book.active().unwrap().name, "New");
        assert!(book.active().unwrap().api_key.is_empty());
        book.remove(2).unwrap();
        assert!(book.active().is_none());
        book.select(0).unwrap();
        assert_eq!(book.active().unwrap().api_key.as_str(), "fixture-token");
        assert!(book.select(3).is_err());
        book.select(2).unwrap();
        assert_eq!(book.active().unwrap().protocol, Protocol::Anthropic);
        assert_eq!(book.active().unwrap().api_key.as_str(), "three");
        assert_eq!(book.entries()[1].api_key.as_str(), "one");
    }

    #[test]
    fn availability_is_independent_of_selection_and_survives_edits_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.json");
        let mut book = Providers::default();
        for preset in Preset::ALL {
            book.save_entry(None, preset.provider()).unwrap();
        }
        assert_eq!(book.active().unwrap().name, "DeepSeek");
        book.select(2).unwrap();
        book.set_enabled(1, false).unwrap();
        assert!(book.select(1).is_err());
        assert!(book.set_enabled(4, false).is_err());
        book.save_entry(Some(1), Preset::OPENROUTER.provider())
            .unwrap();
        assert_eq!(
            book.enabled().map(|(i, _)| i).collect::<Vec<_>>(),
            [0, 2, 3]
        );
        book.remove(0).unwrap();
        assert_eq!(book.index(), Some(1));
        assert_eq!(book.active().unwrap().name, "OpenAI");
        book.set_enabled(1, false).unwrap();
        book.save(&path).unwrap();
        let mut book = Providers::load(&path).unwrap();
        assert!(book.active().is_none());
        assert_eq!(book.enabled().count(), 1);
        book.set_enabled(0, true).unwrap();
        assert!(book.active().is_none());
        book.select(0).unwrap();
        assert_eq!(book.active().unwrap().name, "OpenRouter");
    }

    #[test]
    fn never_guess_an_alternative_provider_for_invalid_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credentials.json");
        for malformed in [
            r#"{"providers":[],"active":1}"#,
            r#"{"active":1}"#,
            r#"{"deepseek_api_key":"old"}"#,
            "not json",
        ] {
            std::fs::write(&path, malformed).unwrap();
            assert!(Providers::load(&path).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), malformed);
        }
    }
}
