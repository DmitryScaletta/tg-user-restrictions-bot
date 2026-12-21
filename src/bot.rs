use teloxide::prelude::*;
use teloxide::types::{MessageId, UpdateKind};
use tracing::{debug, info, trace, warn};

use crate::admin;
use crate::app::App;
use crate::commands;
use crate::model::{Handle, Kind, MemberKey, MemberState};
use crate::permissions::apply_permissions;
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
        trace!(chat = chat.0, "ignoring message from unlisted group");
        return;
    }

    if let Some(user) = msg.from.as_ref()
        && let Some(username) = user.username.as_deref()
    {
        let handle = Handle::new(username);
        trace!(%handle, user = user.id.0, "remembered handle");
        app.handles.remember(handle, user.id).await;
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

    if !is_edit
        && let Some(text) = msg.text()
        && commands::is_restrict_command(text)
    {
        if is_admin {
            admin::on_command(app, &msg, text).await;
        } else {
            debug!(
                chat = chat.0,
                user = msg.from.as_ref().map(|user| user.id.0),
                "ignoring restriction command from non-admin"
            );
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
        rules::try_accept_edit(&state, &content)
    } else {
        rules::try_accept_new(&mut state, &content)
    };

    if accepted {
        if state.has_restrictions() {
            if is_edit {
                info!(
                    chat = key.chat.0,
                    user = key.user.0,
                    message = msg.id.0,
                    "accepted edit"
                );
            } else {
                info!(
                    chat = key.chat.0,
                    user = key.user.0,
                    message = msg.id.0,
                    media = ?content.media,
                    messages_used = state.usage.get(&Kind::Messages).copied().unwrap_or(0),
                    media_used = content
                        .media
                        .and_then(|kind| state.usage.get(&kind).copied()),
                    "usage increased"
                );
            }
            app.storage.save_member(key, &state).await;
            if day_changed || (!is_edit && just_used_up_limit(&state, &content)) {
                apply_permissions(app, key, &state).await;
            }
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

/// Whether this message used up a Limit, so Telegram permissions must be re-synced.
/// Only called on accepted messages, so a counted Kind that allows no more just reached its Limit.
fn just_used_up_limit(state: &MemberState, content: &Content) -> bool {
    rules::consumed_kinds(content).any(|kind| state.allows_no_more(kind))
}

/// Deletes a rejected message; a changed day is saved and re-synced even when the message is rejected.
async fn delete_rejected_message(
    app: &App,
    key: MemberKey,
    state: &MemberState,
    day_changed: bool,
    id: MessageId,
) {
    if day_changed && state.has_restrictions() {
        app.storage.save_member(key, state).await;
        apply_permissions(app, key, state).await;
    }
    if let Err(err) = app.bot.delete_messages(key.chat, vec![id]).await {
        warn!(%err, "failed to delete message");
    }
}
