use strum::IntoEnumIterator;
use teloxide::prelude::*;
use teloxide::types::ChatPermissions;
use tracing::{info, warn};

use crate::app::App;
use crate::model::{Kind, MemberKey, MemberState};

fn sending_permissions() -> ChatPermissions {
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

/// The group's default permissions minus kinds the Member allows no more of:
/// fully restricted, or a Limit whose Usage is used up.
pub fn allowed_permissions(state: &MemberState, defaults: ChatPermissions) -> ChatPermissions {
    let no_more = |kind: Kind| state.allows_no_more(kind);

    let mut permissions = defaults;
    if no_more(Kind::Messages) {
        permissions.remove(sending_permissions());
        return permissions;
    }
    for kind in Kind::iter() {
        if no_more(kind)
            && let Some(permission) = kind.telegram_permission()
        {
            permissions.remove(permission);
        }
    }
    // Stickers and Gifs share one permission, off only when neither allows more.
    if no_more(Kind::Stickers) && no_more(Kind::Gifs) {
        permissions.remove(ChatPermissions::SEND_OTHER_MESSAGES);
    }
    permissions
}

pub async fn apply_permissions(app: &App, key: MemberKey, state: &MemberState) {
    let defaults = match app.bot.get_chat(key.chat).await {
        Ok(info) => info.permissions().unwrap_or_else(sending_permissions),
        Err(err) => {
            warn!(%err, chat = key.chat.0, "failed to get chat permissions; using defaults");
            sending_permissions()
        }
    };
    let permissions = allowed_permissions(state, defaults);
    let request = app
        .bot
        .restrict_chat_member(key.chat, key.user, permissions)
        .use_independent_chat_permissions(true);
    match request.await {
        Ok(_) => info!(
            chat = key.chat.0,
            user = key.user.0,
            "telegram permissions updated"
        ),
        Err(err) => {
            warn!(
                %err,
                chat = key.chat.0,
                user = key.user.0,
                "failed to update telegram permissions"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Op, SetValue};

    #[test]
    fn keeps_group_defaults_and_removes_full_kinds() {
        let state = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Full)]);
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
    fn messages_full_removes_sending_permissions() {
        let state = MemberState::from_ops(&[Op::Set(Kind::Messages, SetValue::Full)]);
        let defaults = ChatPermissions::SEND_MESSAGES
            | ChatPermissions::SEND_PHOTOS
            | ChatPermissions::INVITE_USERS;
        let permissions = allowed_permissions(&state, defaults);
        assert!(!permissions.can_send_messages());
        assert!(!permissions.can_send_photos());
        assert!(permissions.contains(ChatPermissions::INVITE_USERS));
    }

    #[test]
    fn reached_limit_removes_permission_like_full() {
        let defaults = ChatPermissions::SEND_MESSAGES
            | ChatPermissions::SEND_PHOTOS
            | ChatPermissions::SEND_VIDEOS;
        let mut state = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Limit(2))]);
        assert_eq!(allowed_permissions(&state, defaults.clone()), defaults);
        state.add_usage(Kind::Photo, 2);
        let permissions = allowed_permissions(&state, defaults.clone());
        assert!(permissions.can_send_messages());
        assert!(permissions.can_send_videos());
        assert!(!permissions.can_send_photos());
        // rollover restores the permission
        state.reset_usage();
        assert_eq!(allowed_permissions(&state, defaults.clone()), defaults);
    }

    #[test]
    fn reached_messages_limit_removes_sending_permissions() {
        let mut state = MemberState::from_ops(&[Op::Set(Kind::Messages, SetValue::Limit(2))]);
        state.add_usage(Kind::Messages, 2);
        let defaults = ChatPermissions::SEND_MESSAGES
            | ChatPermissions::SEND_PHOTOS
            | ChatPermissions::INVITE_USERS;
        let permissions = allowed_permissions(&state, defaults);
        assert!(!permissions.can_send_messages());
        assert!(!permissions.can_send_photos());
        assert!(permissions.contains(ChatPermissions::INVITE_USERS));
    }

    #[test]
    fn stickers_and_gifs_off_only_when_neither_allows_more() {
        let defaults = ChatPermissions::SEND_MESSAGES | ChatPermissions::SEND_OTHER_MESSAGES;
        let stickers = MemberState::from_ops(&[Op::Set(Kind::Stickers, SetValue::Full)]);
        assert!(allowed_permissions(&stickers, defaults.clone()).can_send_other_messages());
        let both = MemberState::from_ops(&[
            Op::Set(Kind::Stickers, SetValue::Full),
            Op::Set(Kind::Gifs, SetValue::Full),
        ]);
        assert!(!allowed_permissions(&both, defaults).can_send_other_messages());
    }
}
