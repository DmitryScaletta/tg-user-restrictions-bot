use std::collections::HashMap;
use std::sync::Arc;

use teloxide::prelude::*;
use teloxide::types::{ChatId, MessageEntityKind, MessageId, ReplyParameters, UpdateKind, User, UserId};
use tokio::sync::Mutex;
use tracing::{info, warn};

use crate::albums::{AlbumBuffer, on_album_item};
use crate::commands::{self, Action};
use crate::config::Config;
use crate::model::MemberState;
use crate::permissions::apply_permissions;
use crate::rules;
use crate::storage::Storage;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone)]
pub struct App {
    pub bot: Bot,
    pub config: Arc<Config>,
    pub storage: Storage,
    pub handles: Arc<Mutex<HashMap<String, UserId>>>,
    pub(crate) albums: AlbumBuffer,
}

impl App {
    pub fn new(bot: Bot, config: Config, storage: Storage, handles: HashMap<String, UserId>) -> Self {
        Self {
            bot,
            config: Arc::new(config),
            storage,
            handles: Arc::new(Mutex::new(handles)),
            albums: AlbumBuffer::default(),
        }
    }

    async fn remember_handle(&self, username: &str, user: UserId) {
        let key = username.to_ascii_lowercase();
        let mut handles = self.handles.lock().await;
        if handles.get(&key).copied() == Some(user) {
            return;
        }
        handles.insert(key.clone(), user);
        drop(handles);
        self.storage.save_handle(&key, user).await;
    }

    async fn resolve_handle(&self, username: &str) -> Option<UserId> {
        let key = username.to_ascii_lowercase();
        if let Some(user) = self.handles.lock().await.get(&key).copied() {
            return Some(user);
        }
        let user = self.storage.get_handle(&key).await?;
        self.handles.lock().await.insert(key, user);
        Some(user)
    }

    async fn feedback(&self, chat: ChatId, reply_to: MessageId, text: String) {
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

pub async fn handle_update(update: Update, app: App) -> Result<(), BoxError> {
    match &update.kind {
        UpdateKind::Message(msg) => on_message(&app, msg.clone(), false).await,
        UpdateKind::EditedMessage(msg) => on_message(&app, msg.clone(), true).await,
        _ => {}
    }
    Ok(())
}

async fn on_message(app: &App, msg: Message, is_edit: bool) {
    let chat = msg.chat.id;
    if !app.config.handles_group(chat) {
        return;
    }

    if let Some(user) = msg.from.as_ref()
        && let Some(username) = user.username.as_deref()
    {
        app.remember_handle(username, user.id).await;
    }

    // Admin = an env-listed handle, or the Group's own anonymous identity.
    let from_group = msg.sender_chat.as_ref().is_some_and(|sender| sender.id == chat);
    let from_listed_admin = msg
        .from
        .as_ref()
        .and_then(|user| user.username.as_deref())
        .is_some_and(|username| app.config.is_admin(chat, username));
    let is_admin = from_group || from_listed_admin;

    let text = msg.text().or_else(|| msg.caption());

    if !is_edit
        && let Some(text) = text
        && commands::is_restrict_command(text)
    {
        if is_admin {
            on_command(app, &msg, text).await;
        }
        return;
    }

    // Admins, bots and messages without a user (channel/service) are exempt.
    let from_user = msg.from.as_ref();
    if is_admin || from_user.is_none() || from_user.is_some_and(|user| user.is_bot) {
        return;
    }

    if !is_edit && msg.media_group_id().is_some() {
        on_album_item(app, msg).await;
    } else {
        on_member_message(app, msg, is_edit).await;
    }
}

async fn on_member_message(app: &App, msg: Message, is_edit: bool) {
    let Some(user) = msg.from.as_ref() else {
        return;
    };
    let chat = msg.chat.id;
    let today = app.config.today(chat);
    let mut state = app.storage.get_member(chat, user.id).await.unwrap_or_default();
    let day_changed = state.ensure_day(&today);

    let content = rules::content_of(std::slice::from_ref(&msg));
    let accepted = if is_edit {
        rules::try_accept_edit(&mut state, &content, msg.id.0)
    } else {
        rules::try_accept_new(&mut state, &content, Some(msg.id.0))
    };

    if accepted {
        if !state.is_empty() {
            app.storage.save_member(chat, user.id, &state).await;
        }
    } else {
        info!(chat = chat.0, user = user.id.0, message = msg.id.0, "rejecting message");
        delete_rejected_messages(app, chat, user.id, &state, day_changed, vec![msg.id]).await;
    }
}

/// Deletes rejected messages; a changed day is saved even when the message is rejected.
pub(crate) async fn delete_rejected_messages(
    app: &App,
    chat: ChatId,
    user: UserId,
    state: &MemberState,
    day_changed: bool,
    ids: Vec<MessageId>,
) {
    if day_changed && !state.is_empty() {
        app.storage.save_member(chat, user, state).await;
    }
    if let Err(err) = app.bot.delete_messages(chat, ids).await {
        warn!(%err, "failed to delete message");
    }
}

/// A `text_mention` entity in the command message: the mentioned user and its text span.
fn text_mention(msg: &Message) -> Option<(User, usize, usize)> {
    msg.entities()?.iter().find_map(|entity| match &entity.kind {
        MessageEntityKind::TextMention { user } => {
            Some((user.clone(), entity.offset, entity.length))
        }
        _ => None,
    })
}

async fn on_command(app: &App, msg: &Message, text: &str) {
    let chat = msg.chat.id;
    let mention = text_mention(msg);
    let cleaned = match &mention {
        Some((_, offset, length)) => commands::strip_utf16_span(text, *offset, *length),
        None => text.to_string(),
    };
    let parsed = match commands::parse(&cleaned) {
        Ok(parsed) => parsed,
        Err(err) => {
            app.feedback(chat, msg.id, format!("Error: {err}")).await;
            return;
        }
    };

    let (target, label) = if let Some(handle) = &parsed.target {
        match app.resolve_handle(handle).await {
            Some(user) => (user, format!("@{handle}")),
            None => {
                let message = format!(
                    "Unknown @{handle} (the bot has not seen this user). Reply to the member's message instead."
                );
                app.feedback(chat, msg.id, message).await;
                return;
            }
        }
    } else if let Some((user, _, _)) = &mention {
        (user.id, display_user(user))
    } else if let Some(reply) = msg.reply_to_message() {
        match reply.from.as_ref() {
            Some(user) => (user.id, display_user(user)),
            None => {
                app.feedback(chat, msg.id, "Reply target has no user".to_string()).await;
                return;
            }
        }
    } else {
        let message =
            "Specify a target: @username, mention the member, or reply to the member's message."
                .to_string();
        app.feedback(chat, msg.id, message).await;
        return;
    };

    let today = app.config.today(chat);
    let mut state = app.storage.get_member(chat, target).await.unwrap_or_default();

    let feedback = match &parsed.action {
        Action::Usage => commands::format_usage(&state, &label, &today),
        Action::Apply(ops) => {
            state.ensure_day(&today);
            let before = state.restrictions.clone();
            commands::apply(&mut state, ops);
            app.storage.save_member(chat, target, &state).await;
            if state.restrictions != before {
                apply_permissions(app, chat, target, &state).await;
            }
            commands::format_restrictions(&state, &label)
        }
    };
    app.feedback(chat, msg.id, feedback).await;
}

fn display_user(user: &teloxide::types::User) -> String {
    match user.username.as_deref() {
        Some(username) => format!("@{username}"),
        None => format!("user {}", user.id.0),
    }
}
