//! Widget permissions (ADR-0007). A widget gets exactly what its manifest
//! declares; every provider subscription and every command is checked.

use arc_contracts::{WidgetCommand, WidgetManifest, WidgetProviderId};

/// One capability from the vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Permission {
    /// CPU, memory and GPU load.
    SystemMetrics,
    /// What is playing (title, artist, app).
    MediaRead,
    /// Play, pause, next, previous.
    MediaControl,
    /// Volume and mute.
    AudioVolume,
    /// Approximate location (city level).
    LocationCoarse,
    /// Notification contents.
    NotificationsRead,
    ClipboardWrite,
    /// HTTPS requests to one host, through ARC Core.
    Network(String),
    /// Persisted state up to this many bytes.
    Storage(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PermissionError {
    #[error("unknown permission `{0}`")]
    Unknown(String),
    #[error("widget `{widget}` lacks permission `{permission}`")]
    Missing { widget: String, permission: String },
}

/// Longest host name accepted in `network:<host>`.
const MAX_HOST_LEN: usize = 253;

impl Permission {
    pub fn parse(raw: &str) -> Result<Self, PermissionError> {
        let unknown = || PermissionError::Unknown(raw.to_owned());
        Ok(match raw {
            "system.metrics" => Self::SystemMetrics,
            "media.read" => Self::MediaRead,
            "media.control" => Self::MediaControl,
            "audio.volume" => Self::AudioVolume,
            "location:coarse" => Self::LocationCoarse,
            "notifications.read" => Self::NotificationsRead,
            "clipboard.write" => Self::ClipboardWrite,
            _ => {
                if let Some(host) = raw.strip_prefix("network:") {
                    if !is_valid_host(host) {
                        return Err(unknown());
                    }
                    Self::Network(host.to_ascii_lowercase())
                } else if let Some(bytes) = raw.strip_prefix("storage:") {
                    Self::Storage(bytes.parse().map_err(|_| unknown())?)
                } else {
                    return Err(unknown());
                }
            }
        })
    }

    pub fn as_string(&self) -> String {
        match self {
            Self::SystemMetrics => "system.metrics".into(),
            Self::MediaRead => "media.read".into(),
            Self::MediaControl => "media.control".into(),
            Self::AudioVolume => "audio.volume".into(),
            Self::LocationCoarse => "location:coarse".into(),
            Self::NotificationsRead => "notifications.read".into(),
            Self::ClipboardWrite => "clipboard.write".into(),
            Self::Network(host) => format!("network:{host}"),
            Self::Storage(bytes) => format!("storage:{bytes}"),
        }
    }
}

/// A DNS name: labels of letters, digits and hyphens. No wildcards, ports,
/// paths or IP literals: a manifest names each host it talks to.
fn is_valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST_LEN
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && !host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
}

/// What reading from a provider needs.
pub fn for_provider(provider: WidgetProviderId) -> Permission {
    match provider {
        WidgetProviderId::SystemMetrics => Permission::SystemMetrics,
        WidgetProviderId::Media => Permission::MediaRead,
    }
}

/// What a command needs.
pub fn for_command(command: WidgetCommand) -> Permission {
    match command {
        WidgetCommand::MediaPlayPause | WidgetCommand::MediaNext | WidgetCommand::MediaPrevious => {
            Permission::MediaControl
        }
    }
}

/// Checks `needed` against the manifest. Unknown entries in the manifest
/// never grant anything (the registry rejects them anyway).
pub fn check(manifest: &WidgetManifest, needed: &Permission) -> Result<(), PermissionError> {
    let granted = manifest
        .permissions
        .iter()
        .filter_map(|p| Permission::parse(p).ok())
        .any(|p| &p == needed);
    if granted {
        Ok(())
    } else {
        Err(PermissionError::Missing {
            widget: manifest.id.clone(),
            permission: needed.as_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;

    #[test]
    fn vocabulary_round_trips() {
        for raw in [
            "system.metrics",
            "media.read",
            "media.control",
            "audio.volume",
            "location:coarse",
            "notifications.read",
            "clipboard.write",
            "network:api.open-meteo.com",
            "storage:65536",
        ] {
            let p = Permission::parse(raw).expect(raw);
            assert_eq!(p.as_string(), raw);
        }
    }

    #[test]
    fn bad_permissions_are_rejected() {
        for raw in [
            "",
            "system.*",
            "network:",
            "network:*.example.com",
            "network:localhost",
            "network:127.0.0.1",
            "network:example.com:443",
            "network:example.com/path",
            "network:-bad.com",
            "storage:-1",
            "storage:lots",
            "shell.execute",
        ] {
            assert!(Permission::parse(raw).is_err(), "{raw} should be rejected");
        }
    }

    #[test]
    fn network_hosts_are_case_insensitive() {
        assert_eq!(
            Permission::parse("network:API.Example.com"),
            Ok(Permission::Network("api.example.com".into()))
        );
    }

    #[test]
    fn commands_need_their_permission() {
        let media = builtin::media();
        assert!(check(&media, &for_command(WidgetCommand::MediaNext)).is_ok());
        let monitor = builtin::system_monitor();
        assert_eq!(
            check(&monitor, &for_command(WidgetCommand::MediaPlayPause)),
            Err(PermissionError::Missing {
                widget: "arc.system-monitor".into(),
                permission: "media.control".into()
            })
        );
        assert!(check(&monitor, &for_provider(WidgetProviderId::SystemMetrics)).is_ok());
        assert!(check(&monitor, &for_provider(WidgetProviderId::Media)).is_err());
    }
}
