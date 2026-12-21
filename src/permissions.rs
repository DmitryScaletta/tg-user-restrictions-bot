use teloxide::prelude::*;
use teloxide::types::{ChatId, ChatPermissions, UserId};
use tracing::warn;

use crate::bot::App;
use crate::model::{Kind, MemberState, Restriction};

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
    let restrictions = &state.restrictions;
    let full = |kind: Kind| restrictions.get(&kind) == Some(&Restriction::Full);

    if full(Kind::Messages) {
        return ChatPermissions::empty();
    }

    let mut permissions = defaults;

    if full(Kind::Photo) {
        permissions.remove(ChatPermissions::SEND_PHOTOS);
    }
    if full(Kind::Video) {
        permissions.remove(ChatPermissions::SEND_VIDEOS);
    }
    if full(Kind::Circles) {
        permissions.remove(ChatPermissions::SEND_VIDEO_NOTES);
    }
    if full(Kind::Audio) {
        permissions.remove(ChatPermissions::SEND_AUDIOS);
    }
    if full(Kind::Voice) {
        permissions.remove(ChatPermissions::SEND_VOICE_NOTES);
    }
    if full(Kind::Files) {
        permissions.remove(ChatPermissions::SEND_DOCUMENTS);
    }
    if full(Kind::Polls) {
        permissions.remove(ChatPermissions::SEND_POLLS);
    }
    if full(Kind::Stickers) && full(Kind::Gifs) {
        permissions.remove(ChatPermissions::SEND_OTHER_MESSAGES);
    }
    permissions
}

pub async fn apply_permissions(app: &App, chat: ChatId, user: UserId, state: &MemberState) {
    let defaults = match app.bot.get_chat(chat).await {
        Ok(info) => info.permissions().unwrap_or_else(default_permissions),
        Err(err) => {
            warn!(%err, chat = chat.0, "failed to get chat permissions; using default permissions");
            default_permissions()
        }
    };
    let permissions = allowed_permissions(state, defaults);
    let request = app
        .bot
        .restrict_chat_member(chat, user, permissions)
        .use_independent_chat_permissions(true);
    if let Err(err) = request.await {
        warn!(%err, chat = chat.0, user = user.0, "failed to update telegram permissions");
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
        assert_eq!(allowed_permissions(&state, defaults), ChatPermissions::empty());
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
