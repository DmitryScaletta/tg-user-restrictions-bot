use std::collections::HashMap;
use std::sync::Arc;

use teloxide::types::UserId;
use tokio::sync::Mutex;

use crate::model::Handle;

/// In-memory `Handle` → Member id cache, seeded from stored Members and messages the bot sees.
#[derive(Clone, Default)]
pub struct Handles(Arc<Mutex<HashMap<Handle, UserId>>>);

impl Handles {
    pub fn new(map: HashMap<Handle, UserId>) -> Self {
        Self(Arc::new(Mutex::new(map)))
    }

    pub async fn remember(&self, handle: Handle, user: UserId) {
        self.0.lock().await.insert(handle, user);
    }

    pub async fn resolve(&self, handle: &Handle) -> Option<UserId> {
        self.0.lock().await.get(handle).copied()
    }
}
