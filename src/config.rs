use std::collections::{HashMap, HashSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use teloxide::types::ChatId;

use crate::model::Handle;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing env var {0}")]
    Missing(&'static str),
    #[error("invalid TG_GROUPS: {0}")]
    BadGroups(String),
    #[error("invalid timezone in TG_GROUPS: {0}")]
    BadTimezone(String),
}

#[derive(Debug)]
pub struct GroupConfig {
    pub admins: HashSet<Handle>,
    pub timezone: TimeZone,
}

#[derive(Debug)]
pub struct Config {
    pub bot_token: String,
    pub storage: String,
    /// Only these groups are handled.
    pub groups: HashMap<ChatId, GroupConfig>,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let bot_token = env_required("BOT_TOKEN")?;
        let storage = env_required("STORAGE")?;

        let raw_groups = env_required("TG_GROUPS")?;
        let groups = parse_groups(&raw_groups)?;

        Ok(Self {
            bot_token,
            storage,
            groups,
        })
    }

    pub fn is_admin(&self, group: ChatId, username: &str) -> bool {
        let handle = Handle::new(username);
        self.groups
            .get(&group)
            .is_some_and(|config| config.admins.contains(&handle))
    }

    /// Today's date in the group's timezone.
    pub fn today(&self, group: ChatId) -> Date {
        let timezone = self
            .groups
            .get(&group)
            .map(|config| config.timezone.clone())
            .unwrap_or_else(TimeZone::system);
        jiff::ZonedDateTime::now().with_time_zone(timezone).date()
    }
}

fn env_required(name: &'static str) -> Result<String, ConfigError> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(ConfigError::Missing(name)),
    }
}

/// Parses newline-separated entries of `id;@admin,@admin;timezone` (timezone optional).
fn parse_groups(raw: &str) -> Result<HashMap<ChatId, GroupConfig>, ConfigError> {
    let mut groups = HashMap::new();
    for entry in raw.lines() {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let mut parts = entry.split(';');
        let Some(id) = parts.next() else {
            return Err(ConfigError::BadGroups(entry.to_string()));
        };
        let id: i64 = id
            .trim()
            .parse()
            .map_err(|_err| ConfigError::BadGroups(entry.to_string()))?;
        let Some(admins) = parts.next() else {
            return Err(ConfigError::BadGroups(entry.to_string()));
        };
        let admins: HashSet<Handle> = admins
            .split(',')
            .map(Handle::new)
            .filter(|handle| !handle.as_str().is_empty())
            .collect();
        let timezone = match parts.next().map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => {
                TimeZone::get(name).map_err(|err| ConfigError::BadTimezone(err.to_string()))?
            }
            None => TimeZone::system(),
        };
        if parts.next().is_some() {
            return Err(ConfigError::BadGroups(entry.to_string()));
        }
        groups.insert(ChatId(id), GroupConfig { admins, timezone });
    }
    if groups.is_empty() {
        return Err(ConfigError::BadGroups(raw.to_string()));
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_groups_with_and_without_timezone() {
        let raw = "-1001;@Alice, @bob;Europe/Moscow
-1002;@carol;
-1003;;Asia/Tokyo";
        let Ok(groups) = parse_groups(raw) else {
            return;
        };
        assert_eq!(groups.len(), 3);
        let Some(first) = groups.get(&ChatId(-1001)) else {
            return;
        };
        assert!(first.admins.contains(&Handle::new("alice")));
        assert!(first.admins.contains(&Handle::new("bob")));
        assert_eq!(first.timezone.iana_name(), Some("Europe/Moscow"));
        let Some(second) = groups.get(&ChatId(-1002)) else {
            return;
        };
        assert!(second.admins.contains(&Handle::new("carol")));
        // empty timezone field = system timezone
        let Some(third) = groups.get(&ChatId(-1003)) else {
            return;
        };
        assert!(third.admins.is_empty());
        assert_eq!(third.timezone.iana_name(), Some("Asia/Tokyo"));
    }

    #[test]
    fn rejects_bad_groups() {
        assert!(matches!(
            parse_groups("not-an-id;@a"),
            Err(ConfigError::BadGroups(_))
        ));
        assert!(matches!(
            parse_groups("-1001"),
            Err(ConfigError::BadGroups(_))
        ));
        assert!(matches!(
            parse_groups("-1001;@a;UTC;extra"),
            Err(ConfigError::BadGroups(_))
        ));
        assert!(matches!(
            parse_groups("-1001;@a;Not/AZone"),
            Err(ConfigError::BadTimezone(_))
        ));
        let blank = format!("{} \n{}", "\n", "");
        assert!(matches!(
            parse_groups(&blank),
            Err(ConfigError::BadGroups(_))
        ));
    }
}
