use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use teloxide::types::{ChatId, UserId};
use tracing::warn;

use super::StorageError;
use crate::model::MemberState;

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileData {
    #[serde(default)]
    members: BTreeMap<String, BTreeMap<String, MemberState>>,
    #[serde(default)]
    handles: BTreeMap<String, u64>,
}

#[derive(Clone)]
pub struct FileStorage {
    path: PathBuf,
    data: Arc<Mutex<FileData>>,
}

impl FileStorage {
    pub(super) fn open(path: &str) -> Result<Self, StorageError> {
        let path = PathBuf::from(path);
        let data = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|err| StorageError::File(format!("cannot parse {}: {err}", path.display())))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => FileData::default(),
            Err(err) => return Err(StorageError::File(format!("cannot read {}: {err}", path.display()))),
        };
        Ok(Self {
            path,
            data: Arc::new(Mutex::new(data)),
        })
    }

    pub(super) fn get_member(&self, group: ChatId, user: UserId) -> Option<MemberState> {
        let data = self.data.lock().ok()?;
        data.members
            .get(&group.0.to_string())
            .and_then(|members| members.get(&user.0.to_string()))
            .cloned()
    }

    pub(super) fn save_member(&self, group: ChatId, user: UserId, state: &MemberState) {
        let Ok(mut data) = self.data.lock() else {
            warn!("file storage lock poisoned");
            return;
        };
        data.members
            .entry(group.0.to_string())
            .or_default()
            .insert(user.0.to_string(), state.clone());
        self.persist(&data);
    }

    pub(super) fn remove_member(&self, group: ChatId, user: UserId) {
        let Ok(mut data) = self.data.lock() else {
            warn!("file storage lock poisoned");
            return;
        };
        let changed = match data.members.get_mut(&group.0.to_string()) {
            Some(members) => members.remove(&user.0.to_string()).is_some(),
            None => false,
        };
        if changed {
            self.persist(&data);
        }
    }

    pub(super) fn all_members(&self) -> Vec<(ChatId, UserId, MemberState)> {
        let Ok(data) = self.data.lock() else {
            warn!("file storage lock poisoned");
            return Vec::new();
        };
        let mut out = Vec::new();
        for (group, members) in &data.members {
            let Ok(group_id) = group.parse::<i64>() else {
                continue;
            };
            for (user, state) in members {
                let Ok(user_id) = user.parse::<u64>() else {
                    continue;
                };
                out.push((ChatId(group_id), UserId(user_id), state.clone()));
            }
        }
        out
    }

    pub(super) fn get_handle(&self, username: &str) -> Option<UserId> {
        let data = self.data.lock().ok()?;
        data.handles.get(username).map(|id| UserId(*id))
    }

    pub(super) fn all_handles(&self) -> Vec<(String, UserId)> {
        let Ok(data) = self.data.lock() else {
            return Vec::new();
        };
        data.handles
            .iter()
            .map(|(name, id)| (name.clone(), UserId(*id)))
            .collect()
    }

    pub(super) fn save_handle(&self, username: &str, user: UserId) {
        let Ok(mut data) = self.data.lock() else {
            warn!("file storage lock poisoned");
            return;
        };
        if data.handles.get(username) == Some(&user.0) {
            return;
        }
        data.handles.insert(username.to_string(), user.0);
        self.persist(&data);
    }

    fn persist(&self, data: &FileData) {
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = self.path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_vec_pretty(data).map_err(std::io::Error::other)?;
            std::fs::write(&self.path, json)?;
            Ok(())
        })();
        if let Err(err) = result {
            warn!(%err, path = %self.path.display(), "failed to write storage file");
        }
    }
}
