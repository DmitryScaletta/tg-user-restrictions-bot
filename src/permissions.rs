use strum::IntoEnumIterator;
use teloxide::prelude::*;
use teloxide::types::ChatPermissions;
use tracing::warn;

use crate::app::App;
use crate::model::{Kind, MemberKey, MemberState, Restriction};

/// Fallback for a group's default Member permissions when Telegram does not report them.
fn default_permissions() -> ChatPermissions {
    ChatPermissions::SEND_MESSAGES
        | ChatPermissions::ADD_WEB_PAGE_PREVIEWS
        | ChatPermissions::SEND_AUDIOS
        | ChatPermissions::SEND_DOCUMENTS
        | ChatPermissions::SEND_PHOTOS
        | ChatPermissions::SEND_VIDEOS
        | ChatPermissions::SEND_VIDEO_NOTES
        | ChatPermissions::SEND_VOICE_NOTES
        | ChatPermissions::SEND_POLLS
        | ChatPermissions::SEND_OTHER_MESSAGES
}

/// The group's default permissions minus fully restricted kinds.
pub fn allowed_permissions(state: &MemberState, defaults: ChatPermissions) -> ChatPermissions {
    let full = |kind: Kind| state.restrictions.get(&kind) == Some(&Restriction::Full);

    if full(Kind::Messages) {
        return ChatPermissions::empty();
    }

    let mut permissions = defaults;
    for kind in Kind::iter() {
        if full(kind)
            && let Some(permission) = kind.telegram_permission()
        {
            permissions.remove(permission);
        }
    }
    // Stickers and Gifs share one permission, off only when both are fully restricted.
    if full(Kind::Stickers) && full(Kind::Gifs) {
        permissions.remove(ChatPermissions::SEND_OTHER_MESSAGES);
    }
    permissions
}

pub async fn apply_permissions(app: &App, key: MemberKey, state: &MemberState) {
    let defaults = match app.bot.get_chat(key.chat).await {
        Ok(info) => info.permissions().unwrap_or_else(default_permissions),
        Err(err) => {
            warn!(%err, chat = key.chat.0, "failed to get chat permissions; using defaults");
            default_permissions()
        }
    };
    let permissions = allowed_permissions(state, defaults);
    let request = app
        .bot
        .restrict_chat_member(key.chat, key.user, permissions)
        .use_independent_chat_permissions(true);
    if let Err(err) = request.await {
        warn!(%err, chat = key.chat.0, user = key.user.0, "failed to update telegram permissions");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Op, SetValue};

    fn state(ops: &[Op]) -> MemberState {
        let mut state = MemberState::default();
        commands::apply(&mut state, ops);
        state
    }

    #[test]
    fn keeps_group_defaults_and_removes_full_kinds() {
        let state = state(&[Op::Set(Kind::Photo, SetValue::Full)]);
        let defaults = ChatPermissions::SEND_MESSAGES
            | ChatPermissions::SEND_PHOTOS
            | ChatPermissions::SEND_VIDEOS
            | ChatPermissions::INVITE_USERS;
        let permissions = allowed_permissions(&state, defaults);
        assert!(permissions.can_send_messages());
        assert!(permissions.can_send_videos());
        assert!(permissions.contains(ChatPermissions::INVITE_USERS));
        assert!(!permissions.can_send_photos());
        // kinds the group did not grant stay off
        assert!(!permissions.can_send_polls());
    }

    #[test]
    fn no_restrictions_returns_group_defaults() {
        let defaults = ChatPermissions::SEND_MESSAGES | ChatPermissions::SEND_POLLS;
        assert_eq!(
            allowed_permissions(&MemberState::default(), defaults.clone()),
            defaults
        );
    }

    #[test]
    fn messages_full_clears_everything() {
        let state = state(&[Op::Set(Kind::Messages, SetValue::Full)]);
        let defaults = ChatPermissions::SEND_MESSAGES | ChatPermissions::INVITE_USERS;
        assert_eq!(
            allowed_permissions(&state, defaults),
            ChatPermissions::empty()
        );
    }

    #[test]
    fn stickers_and_gifs_off_only_when_both_are_full() {
        let defaults = ChatPermissions::SEND_MESSAGES | ChatPermissions::SEND_OTHER_MESSAGES;
        let stickers = state(&[Op::Set(Kind::Stickers, SetValue::Full)]);
        assert!(allowed_permissions(&stickers, defaults.clone()).can_send_other_messages());
        let both = state(&[
            Op::Set(Kind::Stickers, SetValue::Full),
            Op::Set(Kind::Gifs, SetValue::Full),
        ]);
        assert!(!allowed_permissions(&both, defaults).can_send_other_messages());
    }
}
