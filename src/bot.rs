use teloxide::prelude::*;
use teloxide::types::{MessageId, UpdateKind};
use tracing::{info, warn};

use crate::admin;
use crate::app::App;
use crate::commands;
use crate::model::{Handle, MemberKey, MemberState};
use crate::rules::{self, Content};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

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
    if !app.config.groups.contains_key(&chat) {
        return;
    }

    if let Some(user) = msg.from.as_ref()
        && let Some(username) = user.username.as_deref()
    {
        app.handles.remember(Handle::new(username), user.id).await;
    }

    // Admin = an env-listed handle, or the Group's own anonymous identity.
    let from_group = msg
        .sender_chat
        .as_ref()
        .is_some_and(|sender| sender.id == chat);
    let from_listed_admin = msg
        .from
        .as_ref()
        .and_then(|user| user.username.as_deref())
        .is_some_and(|username| app.config.is_admin(chat, username));
    let is_admin = from_group || from_listed_admin;

    let text = rules::message_text(&msg);

    if !is_edit && commands::is_restrict_command(text) {
        if is_admin {
            admin::on_command(app, &msg, text).await;
        }
        return;
    }

    // Admins, bots and messages without a user (channel/service) are exempt.
    let from_user = msg.from.as_ref();
    if is_admin || from_user.is_none() || from_user.is_some_and(|user| user.is_bot) {
        return;
    }

    on_member_message(app, msg, is_edit).await;
}

async fn on_member_message(app: &App, msg: Message, is_edit: bool) {
    let Some(user) = msg.from.as_ref() else {
        return;
    };
    let key = MemberKey {
        chat: msg.chat.id,
        user: user.id,
    };
    let today = app.config.today(key.chat);
    let mut state = app.storage.get_member(key).await.unwrap_or_default();
    if let Some(username) = user.username.as_deref() {
        state.handle = Some(Handle::new(username));
    }
    let day_changed = state.ensure_day(today);

    let content = Content::of(&msg);
    let accepted = if is_edit {
        rules::try_accept_edit(&mut state, &content, msg.id.0)
    } else {
        rules::try_accept_new(&mut state, &content, msg.id.0)
    };

    if accepted {
        if !state.is_empty() {
            app.storage.save_member(key, &state).await;
        }
    } else {
        info!(
            chat = key.chat.0,
            user = key.user.0,
            message = msg.id.0,
            "rejecting message"
        );
        delete_rejected_message(app, key, &state, day_changed, msg.id).await;
    }
}

/// Deletes a rejected message; a changed day is saved even when the message is rejected.
async fn delete_rejected_message(
    app: &App,
    key: MemberKey,
    state: &MemberState,
    day_changed: bool,
    id: MessageId,
) {
    if day_changed && !state.is_empty() {
        app.storage.save_member(key, state).await;
    }
    if let Err(err) = app.bot.delete_messages(key.chat, vec![id]).await {
        warn!(%err, "failed to delete message");
    }
}
