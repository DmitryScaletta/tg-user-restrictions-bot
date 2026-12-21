use std::time::Duration;

use redis::AsyncCommands;
use teloxide::types::{ChatId, UserId};
use tracing::warn;

use super::StorageError;
use crate::model::{MemberKey, MemberState};

const REDIS_RETRIES: u32 = 3;
const REDIS_RETRY_BASE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct RedisStorage {
    conn: redis::aio::ConnectionManager,
}

fn member_field(key: MemberKey) -> String {
    format!("{}:{}", key.chat.0, key.user.0)
}

fn member_key(key: MemberKey) -> String {
    format!("tgur:member:{}", member_field(key))
}

const MEMBERS_SET: &str = "tgur:members";

impl RedisStorage {
    pub(super) async fn connect(url: &str) -> Result<Self, StorageError> {
        let client =
            redis::Client::open(url).map_err(|err| StorageError::Redis(err.to_string()))?;
        let config = redis::aio::ConnectionManagerConfig::new()
            .set_number_of_retries(2)
            .set_connection_timeout(Some(Duration::from_secs(3)))
            .set_response_timeout(Some(Duration::from_secs(3)));
        let conn = redis::aio::ConnectionManager::new_with_config(client, config)
            .await
            .map_err(|err| StorageError::Redis(err.to_string()))?;
        Ok(Self { conn })
    }

    pub(super) async fn get_member(&self, key: MemberKey) -> Option<MemberState> {
        let key = member_key(key);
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

    pub(super) async fn save_member(&self, key: MemberKey, state: &MemberState) {
        let Ok(json) = serde_json::to_string(state) else {
            warn!("cannot serialize member state");
            return;
        };
        let member = member_field(key);
        let key = member_key(key);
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

    pub(super) async fn remove_member(&self, key: MemberKey) {
        let member = member_field(key);
        let key = member_key(key);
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

    pub(super) async fn all_members(&self) -> Vec<(MemberKey, MemberState)> {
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
            let key = MemberKey {
                chat: ChatId(group_id),
                user: UserId(user_id),
            };
            if let Some(state) = self.get_member(key).await {
                out.push((key, state));
            }
        }
        out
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
