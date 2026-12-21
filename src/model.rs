use std::collections::BTreeMap;
use std::fmt;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use strum::{EnumIter, EnumString, IntoStaticStr};
use teloxide::types::{ChatId, ChatPermissions, Message, UserId};

/// Telegram handle, normalized: lowercase, without the leading `@`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Handle(String);

impl<'de> Deserialize<'de> for Handle {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::new(&raw))
    }
}

impl Handle {
    pub fn new(raw: &str) -> Self {
        Self(raw.trim().trim_start_matches('@').to_ascii_lowercase())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "@{}", self.0)
    }
}

/// Identifies a Member within a Group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemberKey {
    pub chat: ChatId,
    pub user: UserId,
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    EnumIter,
    EnumString,
    IntoStaticStr,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case", ascii_case_insensitive)]
pub enum Kind {
    Messages,
    Text,
    Photo,
    Video,
    Circles,
    Audio,
    Files,
    Polls,
    Stickers,
    Gifs,
    Voice,
}

impl Kind {
    pub fn from_name(name: &str) -> Option<Self> {
        name.parse().ok()
    }

    pub fn name(self) -> &'static str {
        self.into()
    }

    /// Media kind carried by a single message, if any.
    pub fn of_message(msg: &Message) -> Option<Self> {
        if msg.photo().is_some() {
            Some(Self::Photo)
        } else if msg.video().is_some() {
            Some(Self::Video)
        } else if msg.video_note().is_some() {
            Some(Self::Circles)
        } else if msg.audio().is_some() {
            Some(Self::Audio)
        } else if msg.voice().is_some() {
            Some(Self::Voice)
        } else if msg.animation().is_some() {
            Some(Self::Gifs)
        } else if msg.sticker().is_some() {
            Some(Self::Stickers)
        } else if msg.poll().is_some() {
            Some(Self::Polls)
        } else if msg.document().is_some() {
            Some(Self::Files)
        } else {
            None
        }
    }

    /// Telegram permission this kind maps to when fully restricted.
    /// `None` for kinds Telegram does not distinguish:
    /// `Messages` blocks all sending, `Stickers`/`Gifs` share one permission.
    pub fn telegram_permission(self) -> Option<ChatPermissions> {
        match self {
            Self::Photo => Some(ChatPermissions::SEND_PHOTOS),
            Self::Video => Some(ChatPermissions::SEND_VIDEOS),
            Self::Circles => Some(ChatPermissions::SEND_VIDEO_NOTES),
            Self::Audio => Some(ChatPermissions::SEND_AUDIOS),
            Self::Voice => Some(ChatPermissions::SEND_VOICE_NOTES),
            Self::Files => Some(ChatPermissions::SEND_DOCUMENTS),
            Self::Polls => Some(ChatPermissions::SEND_POLLS),
            Self::Messages | Self::Text | Self::Stickers | Self::Gifs => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Restriction {
    /// Fully restricted: nothing of this kind is allowed.
    Full,
    /// At most N per day.
    Limit(u32),
}

impl Restriction {
    fn describe(self, kind: Kind) -> String {
        match self {
            Self::Full => "blocked".to_string(),
            Self::Limit(max) if kind == Kind::Text => format!("max {max} chars"),
            Self::Limit(max) => format!("max {max} per day"),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemberState {
    /// Active restrictions; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub restrictions: BTreeMap<Kind, Restriction>,
    /// Accepted counts today; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub usage: BTreeMap<Kind, u32>,
    /// Media kind consumed by a single message, for edit deltas.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media_by_message: BTreeMap<i32, Kind>,
    /// Day the usage belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<Date>,
    /// Last known `@handle`, refreshed whenever the state is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<Handle>,
}

impl MemberState {
    /// Nothing worth keeping: no restrictions.
    pub fn is_empty(&self) -> bool {
        self.restrictions.is_empty()
    }

    pub fn reset_usage(&mut self) {
        self.usage.clear();
        self.media_by_message.clear();
        self.day = None;
    }

    /// Resets usage when `today` differs from the stored day; returns whether it did.
    pub fn ensure_day(&mut self, today: Date) -> bool {
        if self.day == Some(today) {
            return false;
        }
        self.reset_usage();
        self.day = Some(today);
        true
    }

    pub fn check_text(&self, len: usize) -> bool {
        match self.restrictions.get(&Kind::Text) {
            None => true,
            Some(Restriction::Full) => len == 0,
            Some(Restriction::Limit(max)) => match u32::try_from(len) {
                Ok(len) => len <= *max,
                Err(_err) => false,
            },
        }
    }

    pub fn check_limit(&self, kind: Kind, add: u32) -> bool {
        match self.restrictions.get(&kind) {
            None => true,
            Some(Restriction::Full) => false,
            Some(Restriction::Limit(max)) => {
                let used = self.usage.get(&kind).copied().unwrap_or(0);
                used.saturating_add(add) <= *max
            }
        }
    }

    pub fn add_usage(&mut self, kind: Kind, add: u32) {
        self.usage
            .entry(kind)
            .and_modify(|used| *used = used.saturating_add(add))
            .or_insert(add);
    }

    pub fn format_usage(&self, label: &str, today: Date) -> String {
        let usage_current = self.day == Some(today);
        let mut lines: Vec<String> = Vec::new();
        for (kind, restriction) in &self.restrictions {
            let Restriction::Limit(max) = restriction else {
                continue;
            };
            if *kind == Kind::Text {
                continue;
            }
            let used = if usage_current {
                self.usage.get(kind).copied().unwrap_or(0)
            } else {
                0
            };
            lines.push(format!("- {}: {used}/{max}", kind.name()));
        }
        if lines.is_empty() {
            return format!("Usage today for {label}: none");
        }
        let mut out = format!("Usage today for {label}:");
        for line in lines {
            out.push('\n');
            out.push_str(&line);
        }
        out
    }

    pub fn format_restrictions(&self, label: &str) -> String {
        if self.restrictions.is_empty() {
            return format!("Restrictions for {label}: none");
        }
        let mut out = format!("Restrictions for {label}:");
        for (kind, restriction) in &self.restrictions {
            let description = restriction.describe(*kind);
            out.push_str(&format!("\n- {}: {description}", kind.name()));
        }
        out
    }
}
