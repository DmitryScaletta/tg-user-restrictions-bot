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
        match self {
            Self::File(file) => file.get_member(group, user),
            Self::Redis(redis) => redis.get_member(group, user).await,
        }
    }

    /// Saves the member state; an empty state (no restrictions) is removed.
    pub async fn save_member(&self, group: ChatId, user: UserId, state: &MemberState) {
        if state.is_empty() {
            match self {
                Self::File(file) => file.remove_member(group, user),
                Self::Redis(redis) => redis.remove_member(group, user).await,
            }
        } else {
            match self {
                Self::File(file) => file.save_member(group, user, state),
                Self::Redis(redis) => redis.save_member(group, user, state).await,
            }
        }
    }

    pub async fn all_members(&self) -> Vec<(ChatId, UserId, MemberState)> {
        match self {
            Self::File(file) => file.all_members(),
            Self::Redis(redis) => redis.all_members().await,
        }
    }

    pub async fn get_handle(&self, username: &str) -> Option<UserId> {
        let username = username.to_ascii_lowercase();
        match self {
            Self::File(file) => file.get_handle(&username),
            Self::Redis(redis) => redis.get_handle(&username).await,
        }
    }

    pub async fn all_handles(&self) -> Vec<(String, UserId)> {
        match self {
            Self::File(file) => file.all_handles(),
            Self::Redis(redis) => redis.all_handles().await,
        }
    }

    pub async fn save_handle(&self, username: &str, user: UserId) {
        let username = username.to_ascii_lowercase();
        match self {
            Self::File(file) => file.save_handle(&username, user),
            Self::Redis(redis) => redis.save_handle(&username, user).await,
        }
    }
}
