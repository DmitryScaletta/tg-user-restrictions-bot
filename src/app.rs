use std::collections::HashMap;
use std::sync::Arc;

use teloxide::prelude::*;
use teloxide::types::{ChatId, MessageId, ReplyParameters, UserId};
use tracing::warn;

use crate::config::Config;
use crate::handles::Handles;
use crate::model::Handle;
use crate::storage::Storage;

#[derive(Clone)]
pub struct App {
    pub bot: Bot,
    pub config: Arc<Config>,
    pub storage: Storage,
    pub handles: Handles,
}

impl App {
    pub fn new(
        bot: Bot,
        config: Config,
        storage: Storage,
        handles: HashMap<Handle, UserId>,
    ) -> Self {
        Self {
            bot,
            config: Arc::new(config),
            storage,
            handles: Handles::new(handles),
        }
    }

    /// Sends a silent reply to an Admin command.
    pub async fn feedback(&self, chat: ChatId, reply_to: MessageId, text: String) {
        let request = self
            .bot
            .send_message(chat, text)
            .reply_parameters(ReplyParameters::new(reply_to))
            .disable_notification(true);
        if let Err(err) = request.await {
            warn!(%err, "failed to send feedback");
        }
    }
}
