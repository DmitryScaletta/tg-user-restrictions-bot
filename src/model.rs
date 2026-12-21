use std::collections::BTreeMap;
use std::fmt;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use strum::{EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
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

    /// Telegram permission this kind maps to when it allows no more.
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

#[derive(Debug, Clone, Copy)]
pub enum SetValue {
    /// No value given: fully restricted.
    Full,
    /// `off` or `disable`: remove the restriction.
    Clear,
    /// A positive number: limit per day.
    Limit(u32),
}

#[derive(Debug, Clone, Copy)]
pub enum Op {
    /// `all`: every Kind fully restricted.
    AllFull,
    /// `all off` / `all disable`: clear every Restriction.
    AllClear,
    Set(Kind, SetValue),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MemberState {
    /// Active restrictions; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub restrictions: BTreeMap<Kind, Restriction>,
    /// Accepted counts today; unset kinds are absent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub usage: BTreeMap<Kind, u32>,
    /// Day the usage belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<Date>,
    /// Last known `@handle`, refreshed whenever the state is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<Handle>,
}

impl MemberState {
    /// Only restricted Members are stored.
    pub fn has_restrictions(&self) -> bool {
        !self.restrictions.is_empty()
    }

    /// Applies a parsed command operation to the Restrictions.
    pub fn apply(&mut self, op: Op) {
        match op {
            Op::AllFull => {
                for kind in Kind::iter() {
                    self.restrictions.insert(kind, Restriction::Full);
                }
            }
            Op::AllClear => self.restrictions.clear(),
            Op::Set(kind, SetValue::Clear) => {
                self.restrictions.remove(&kind);
            }
            Op::Set(kind, SetValue::Full) => {
                self.restrictions.insert(kind, Restriction::Full);
            }
            Op::Set(kind, SetValue::Limit(max)) => {
                self.restrictions.insert(kind, Restriction::Limit(max));
            }
        }
    }

    #[cfg(test)]
    pub fn from_ops(ops: &[Op]) -> Self {
        let mut state = Self::default();
        for op in ops {
            state.apply(*op);
        }
        state
    }

    pub fn reset_usage(&mut self) {
        self.usage.clear();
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

    /// Whether no more of this Kind is allowed today:
    /// fully restricted, or a Limit whose Usage is used up.
    pub fn allows_no_more(&self, kind: Kind) -> bool {
        match self.restrictions.get(&kind) {
            None => false,
            Some(Restriction::Full) => true,
            Some(Restriction::Limit(max)) => self.usage.get(&kind).copied().unwrap_or(0) >= *max,
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Option<Date> {
        text.parse().ok()
    }

    #[test]
    fn json_roundtrip_preserves_day_and_handle() {
        let state = MemberState {
            day: day("2026-12-21"),
            handle: Some(Handle::new("@Bob")),
            ..MemberState::default()
        };
        let json = serde_json::to_string(&state).unwrap_or_default();
        assert!(json.contains("\"day\":\"2026-12-21\""));
        assert!(json.contains("\"handle\":\"bob\""));
        let back: Option<MemberState> = serde_json::from_str(&json).ok();
        assert!(match back {
            Some(state) => {
                state.day == day("2026-12-21") && state.handle == Some(Handle::new("bob"))
            }
            None => false,
        });
    }

    #[test]
    fn allows_no_more_covers_full_and_used_up_limits() {
        let mut state = MemberState::from_ops(&[
            Op::Set(Kind::Photo, SetValue::Full),
            Op::Set(Kind::Messages, SetValue::Limit(2)),
        ]);
        assert!(state.allows_no_more(Kind::Photo));
        assert!(!state.allows_no_more(Kind::Video));
        assert!(!state.allows_no_more(Kind::Messages));
        state.add_usage(Kind::Messages, 1);
        assert!(!state.allows_no_more(Kind::Messages));
        state.add_usage(Kind::Messages, 1);
        assert!(state.allows_no_more(Kind::Messages));
        state.reset_usage();
        assert!(!state.allows_no_more(Kind::Messages));
    }

    #[test]
    fn json_strips_unset_kinds() {
        let state = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        let json = serde_json::to_string(&state).unwrap_or_default();
        assert!(json.contains("\"photo\":{\"limit\":5}"));
        assert!(!json.contains("text"));
        assert!(!json.contains("messages"));
    }
}
