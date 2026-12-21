use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use teloxide::types::{ChatId, UserId};
use tracing::warn;

use super::StorageError;
use crate::model::{MemberKey, MemberState};

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileData {
    #[serde(default)]
    members: BTreeMap<String, BTreeMap<String, MemberState>>,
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
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| {
                StorageError::File(format!("cannot parse {}: {err}", path.display()))
            })?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => FileData::default(),
            Err(err) => {
                return Err(StorageError::File(format!(
                    "cannot read {}: {err}",
                    path.display()
                )));
            }
        };
        Ok(Self {
            path,
            data: Arc::new(Mutex::new(data)),
        })
    }

    fn lock(&self) -> Option<MutexGuard<'_, FileData>> {
        match self.data.lock() {
            Ok(guard) => Some(guard),
            Err(_err) => {
                warn!("file storage lock poisoned");
                None
            }
        }
    }

    pub(super) fn get_member(&self, key: MemberKey) -> Option<MemberState> {
        let data = self.lock()?;
        member_entry(&data.members, key).cloned()
    }

    pub(super) fn save_member(&self, key: MemberKey, state: &MemberState) {
        let Some(mut data) = self.lock() else {
            return;
        };
        data.members
            .entry(key.chat.0.to_string())
            .or_default()
            .insert(key.user.0.to_string(), state.clone());
        self.persist(&data);
    }

    pub(super) fn remove_member(&self, key: MemberKey) {
        let Some(mut data) = self.lock() else {
            return;
        };
        let changed = match data.members.get_mut(&key.chat.0.to_string()) {
            Some(members) => members.remove(&key.user.0.to_string()).is_some(),
            None => false,
        };
        if changed {
            self.persist(&data);
        }
    }

    pub(super) fn all_members(&self) -> Vec<(MemberKey, MemberState)> {
        let Some(data) = self.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (group, members) in &data.members {
            let Ok(chat) = group.parse::<i64>() else {
                continue;
            };
            for (user, state) in members {
                let Ok(user) = user.parse::<u64>() else {
                    continue;
                };
                let key = MemberKey {
                    chat: ChatId(chat),
                    user: UserId(user),
                };
                out.push((key, state.clone()));
            }
        }
        out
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

fn member_entry(
    members: &BTreeMap<String, BTreeMap<String, MemberState>>,
    key: MemberKey,
) -> Option<&MemberState> {
    members
        .get(&key.chat.0.to_string())
        .and_then(|group| group.get(&key.user.0.to_string()))
}
