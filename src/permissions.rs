use teloxide::prelude::*;
use teloxide::types::{ChatId, ChatPermissions, UserId};
use tracing::warn;

use crate::bot::App;
use crate::model::{Kind, MemberState, Restriction};

pub fn allowed_permissions(state: &MemberState) -> ChatPermissions {
    let restrictions = &state.restrictions;
    let full = |kind: Kind| restrictions.get(&kind) == Some(&Restriction::Full);

    if full(Kind::Messages) {
        return ChatPermissions::empty();
    }

    let mut permissions = ChatPermissions::SEND_MESSAGES
        | ChatPermissions::ADD_WEB_PAGE_PREVIEWS
        | ChatPermissions::SEND_AUDIOS
        | ChatPermissions::SEND_DOCUMENTS
        | ChatPermissions::SEND_PHOTOS
        | ChatPermissions::SEND_VIDEOS
        | ChatPermissions::SEND_VIDEO_NOTES
        | ChatPermissions::SEND_VOICE_NOTES
        | ChatPermissions::SEND_POLLS
        | ChatPermissions::SEND_OTHER_MESSAGES;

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
    let permissions = allowed_permissions(state);
    let request = app
        .bot
        .restrict_chat_member(chat, user, permissions)
        .use_independent_chat_permissions(true);
    if let Err(err) = request.await {
        warn!(%err, chat = chat.0, user = user.0, "failed to update telegram permissions");
    }
}
