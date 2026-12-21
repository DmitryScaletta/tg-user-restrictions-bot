mod file;
mod redis;

use teloxide::types::{ChatId, UserId};
use tracing::info;

use crate::model::MemberState;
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

    pub async fn get_member(&self, group: ChatId, user: UserId) -> Option<MemberState> {
        dispatch!(self, get_member(group, user))
    }

    /// Saves the member state; an empty state (no restrictions) is removed.
    pub async fn save_member(&self, group: ChatId, user: UserId, state: &MemberState) {
        if state.is_empty() {
            dispatch!(self, remove_member(group, user));
        } else {
            dispatch!(self, save_member(group, user, state));
        }
    }

    pub async fn all_members(&self) -> Vec<(ChatId, UserId, MemberState)> {
        dispatch!(self, all_members())
    }

    pub async fn get_handle(&self, username: &str) -> Option<UserId> {
        let username = username.to_ascii_lowercase();
        dispatch!(self, get_handle(&username))
    }

    pub async fn all_handles(&self) -> Vec<(String, UserId)> {
        dispatch!(self, all_handles())
    }

    pub async fn save_handle(&self, username: &str, user: UserId) {
        let username = username.to_ascii_lowercase();
        dispatch!(self, save_handle(&username, user))
    }
}
