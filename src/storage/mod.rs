mod file;
mod redis;

use teloxide::types::{ChatId, UserId};
use tracing::info;

use crate::model::{MemberKey, MemberState};
pub use file::FileStorage;
pub use redis::RedisStorage;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("redis: {0}")]
    Redis(String),
    #[error("file: {0}")]
    File(String),
}

#[derive(Clone)]
pub enum Storage {
    File(FileStorage),
    Redis(RedisStorage),
}

macro_rules! dispatch {
    ($self:expr, $method:ident($($arg:expr),*)) => {
        match $self {
            Self::File(file) => file.$method($($arg),*),
            Self::Redis(redis) => redis.$method($($arg),*).await,
        }
    };
}

impl Storage {
    pub async fn connect(spec: &str) -> Result<Self, StorageError> {
        if spec.starts_with("redis://") || spec.starts_with("rediss://") {
            info!("using redis storage");
            let redis = RedisStorage::connect(spec).await?;
            Ok(Self::Redis(redis))
        } else {
            info!(path = spec, "using json file storage");
            let file = FileStorage::open(spec)?;
            Ok(Self::File(file))
        }
    }

    pub async fn get_member(&self, key: MemberKey) -> Option<MemberState> {
        dispatch!(self, get_member(key))
    }

    /// Saves the member state; an empty state (no restrictions) is removed.
    pub async fn save_member(&self, key: MemberKey, state: &MemberState) {
        if state.has_restrictions() {
            dispatch!(self, save_member(key, state));
        } else {
            dispatch!(self, remove_member(key));
        }
    }

    pub async fn all_members(&self) -> Vec<(MemberKey, MemberState)> {
        dispatch!(self, all_members())
    }
}

/// Field layout shared by both backends: `chat:user`.
pub(super) fn member_field(key: MemberKey) -> String {
    format!("{}:{}", key.chat.0, key.user.0)
}

/// Parses numeric chat and user ids into a `MemberKey`.
pub(super) fn parse_member_ids(chat: &str, user: &str) -> Option<MemberKey> {
    let chat = chat.parse::<i64>().ok()?;
    let user = user.parse::<u64>().ok()?;
    Some(MemberKey {
        chat: ChatId(chat),
        user: UserId(user),
    })
}
