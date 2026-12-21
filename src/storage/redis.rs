use std::time::Duration;

use redis::AsyncCommands;
use teloxide::types::{ChatId, UserId};
use tracing::warn;

use super::StorageError;
use crate::model::MemberState;

const REDIS_RETRIES: u32 = 3;
const REDIS_RETRY_BASE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct RedisStorage {
    conn: redis::aio::ConnectionManager,
}

fn member_key(group: ChatId, user: UserId) -> String {
    format!("tgur:member:{}:{}", group.0, user.0)
}

fn handle_key(username: &str) -> String {
    format!("tgur:handle:{username}")
}

const MEMBERS_SET: &str = "tgur:members";

impl RedisStorage {
    pub(super) async fn connect(url: &str) -> Result<Self, StorageError> {
        let client = redis::Client::open(url).map_err(|err| StorageError::Redis(err.to_string()))?;
        let config = redis::aio::ConnectionManagerConfig::new()
            .set_number_of_retries(2)
            .set_connection_timeout(Some(Duration::from_secs(3)))
            .set_response_timeout(Some(Duration::from_secs(3)));
        let conn = redis::aio::ConnectionManager::new_with_config(client, config)
            .await
            .map_err(|err| StorageError::Redis(err.to_string()))?;
        Ok(Self { conn })
    }

    pub(super) async fn get_member(&self, group: ChatId, user: UserId) -> Option<MemberState> {
        let key = member_key(group, user);
        let raw: Option<String> = retry("get_member", || {
            let mut conn = self.conn.clone();
            let key = key.clone();
            async move {
                let value: Option<String> = conn.get(&key).await?;
                Ok(value)
            }
        })
        .await?;
        let raw = raw?;
        match serde_json::from_str(&raw) {
            Ok(state) => Some(state),
            Err(err) => {
                warn!(%err, %key, "cannot parse member state");
                None
            }
        }
    }

    pub(super) async fn save_member(&self, group: ChatId, user: UserId, state: &MemberState) {
        let Ok(json) = serde_json::to_string(state) else {
            warn!("cannot serialize member state");
            return;
        };
        let key = member_key(group, user);
        let member = format!("{}:{}", group.0, user.0);
        let saved = retry("save_member", || {
            let mut conn = self.conn.clone();
            let key = key.clone();
            let json = json.clone();
            let member = member.clone();
            async move {
                let _unit: () = conn.set(&key, &json).await?;
                let _unit: () = conn.sadd(MEMBERS_SET, &member).await?;
                Ok(())
            }
        })
        .await;
        if saved.is_none() {
            warn!(%key, "failed to save member state");
        }
    }

    pub(super) async fn remove_member(&self, group: ChatId, user: UserId) {
        let key = member_key(group, user);
        let member = format!("{}:{}", group.0, user.0);
        let removed = retry("remove_member", || {
            let mut conn = self.conn.clone();
            let key = key.clone();
            let member = member.clone();
            async move {
                let _unit: () = conn.del(&key).await?;
                let _unit: () = conn.srem(MEMBERS_SET, &member).await?;
                Ok(())
            }
        })
        .await;
        if removed.is_none() {
            warn!(%key, "failed to remove member state");
        }
    }

    pub(super) async fn all_members(&self) -> Vec<(ChatId, UserId, MemberState)> {
        let members: Vec<String> = match retry("all_members", || {
            let mut conn = self.conn.clone();
            async move {
                let values: Vec<String> = conn.smembers(MEMBERS_SET).await?;
                Ok(values)
            }
        })
        .await
        {
            Some(values) => values,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for member in members {
            let Some((group, user)) = member.split_once(':') else {
                continue;
            };
            let (Ok(group_id), Ok(user_id)) = (group.parse::<i64>(), user.parse::<u64>()) else {
                continue;
            };
            let (group, user) = (ChatId(group_id), UserId(user_id));
            if let Some(state) = self.get_member(group, user).await {
                out.push((group, user, state));
            }
        }
        out
    }

    pub(super) async fn get_handle(&self, username: &str) -> Option<UserId> {
        let key = handle_key(username);
        let value: Option<u64> = retry("get_handle", || {
            let mut conn = self.conn.clone();
            let key = key.clone();
            async move {
                let value: Option<u64> = conn.get(&key).await?;
                Ok(value)
            }
        })
        .await?;
        value.map(UserId)
    }

    pub(super) async fn all_handles(&self) -> Vec<(String, UserId)> {
        // Handles are only needed in memory; loading them lazily from Redis on lookup.
        Vec::new()
    }

    pub(super) async fn save_handle(&self, username: &str, user: UserId) {
        let key = handle_key(username);
        let saved = retry("save_handle", || {
            let mut conn = self.conn.clone();
            let key = key.clone();
            async move {
                let _unit: () = conn.set(&key, user.0).await?;
                Ok(())
            }
        })
        .await;
        if saved.is_none() {
            warn!(%key, "failed to save handle");
        }
    }
}

async fn retry<T, F, Fut>(what: &'static str, mut op: F) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = redis::RedisResult<T>>,
{
    let mut retries_left = REDIS_RETRIES;
    let mut delay = REDIS_RETRY_BASE_DELAY;
    loop {
        match op().await {
            Ok(value) => return Some(value),
            Err(err) => {
                warn!(%err, what, retries_left, "redis command failed");
                if retries_left == 0 {
                    return None;
                }
                retries_left = retries_left.saturating_sub(1);
                tokio::time::sleep(delay).await;
                delay = delay.saturating_mul(2);
            }
        }
    }
}
