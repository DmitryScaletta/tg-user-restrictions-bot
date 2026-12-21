use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use strum::EnumIter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, EnumIter)]
#[serde(rename_all = "snake_case")]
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
        let kind = match name.to_ascii_lowercase().as_str() {
            "messages" => Self::Messages,
            "text" => Self::Text,
            "photo" => Self::Photo,
            "video" => Self::Video,
            "circles" => Self::Circles,
            "audio" => Self::Audio,
            "files" => Self::Files,
            "polls" => Self::Polls,
            "stickers" => Self::Stickers,
            "gifs" => Self::Gifs,
            "voice" => Self::Voice,
            _ => return None,
        };
        Some(kind)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Messages => "messages",
            Self::Text => "text",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Circles => "circles",
            Self::Audio => "audio",
            Self::Files => "files",
            Self::Polls => "polls",
            Self::Stickers => "stickers",
            Self::Gifs => "gifs",
            Self::Voice => "voice",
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemberState {
    /// Active restrictions; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub restrictions: BTreeMap<Kind, Restriction>,
    /// Accepted counts today; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub usage: BTreeMap<Kind, u32>,
    /// Media counts consumed by single messages, for edit deltas.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media: BTreeMap<i32, BTreeMap<Kind, u32>>,
    /// Day the usage belongs to, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
}

impl MemberState {
    /// Nothing worth keeping: no restrictions.
    pub fn is_empty(&self) -> bool {
        self.restrictions.is_empty()
    }

    pub fn reset_usage(&mut self) {
        self.usage.clear();
        self.media.clear();
        self.day = None;
    }

    pub fn ensure_day(&mut self, today: &str) -> bool {
        if self.day.as_deref() == Some(today) {
            return false;
        }
        self.reset_usage();
        self.day = Some(today.to_string());
        true
    }
}
