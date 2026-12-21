use teloxide::prelude::*;
use teloxide::types::{MessageEntityKind, User, UserId};
use tracing::{debug, info};

use crate::app::App;
use crate::commands::{self, Action};
use crate::feedback;
use crate::model::{Handle, MemberKey};
use crate::permissions::apply_permissions;

/// Resolved Target: id, Feedback label, and its Handle when known.
struct Target {
    user: UserId,
    label: String,
    handle: Option<Handle>,
}

/// Runs an Admin command: resolves the Target, applies the change and sends Feedback.
pub async fn on_command(app: &App, msg: &Message, text: &str) {
    let chat = msg.chat.id;
    let mention = text_mention(msg);
    let cleaned = match &mention {
        Some(mention) => commands::strip_utf16_span(text, mention.offset, mention.length),
        None => text.to_string(),
    };
    let parsed = match commands::parse(&cleaned) {
        Ok(parsed) => parsed,
        Err(err) => {
            debug!(chat = chat.0, %err, "command parse error");
            app.feedback(chat, msg.id, format!("Error: {err}")).await;
            return;
        }
    };

    let target = match resolve_target(app, msg, &parsed.target, mention.as_ref()).await {
        Ok(target) => target,
        Err(message) => {
            debug!(chat = chat.0, error = %message, "cannot resolve target");
            app.feedback(chat, msg.id, message).await;
            return;
        }
    };
    if let Some(handle) = &target.handle {
        app.handles.remember(handle.clone(), target.user).await;
    }

    let key = MemberKey {
        chat,
        user: target.user,
    };
    let today = app.config.today(chat);
    let mut state = app.storage.get_member(key).await.unwrap_or_default();

    let reply = match &parsed.action {
        Action::Usage => feedback::usage(&target.label, &state, today),
        Action::Apply(ops) => {
            state.ensure_day(today);
            if let Some(handle) = target.handle {
                state.handle = Some(handle);
            }
            let before = state.restrictions.clone();
            for op in ops {
                state.apply(*op);
            }
            let changed = state.restrictions != before;
            info!(
                chat = chat.0,
                admin = msg.from.as_ref().map(|user| user.id.0),
                target = target.user.0,
                target_label = %target.label,
                ops = ?ops,
                changed,
                "admin restriction command"
            );
            app.storage.save_member(key, &state).await;
            if changed {
                apply_permissions(app, key, &state).await;
            }
            feedback::restrictions(&target.label, &state)
        }
    };
    app.feedback(chat, msg.id, reply).await;
}

/// Resolves the Target from a `@handle`, a mention or a reply.
async fn resolve_target(
    app: &App,
    msg: &Message,
    handle: &Option<Handle>,
    mention: Option<&Mention>,
) -> Result<Target, String> {
    if let Some(handle) = handle {
        return match app.handles.resolve(handle).await {
            Some(user) => Ok(Target {
                user,
                label: handle.to_string(),
                handle: Some(handle.clone()),
            }),
            None => Err(format!(
                "Unknown {handle} (the bot has not seen this user). \
                 Reply to the member's message instead."
            )),
        };
    }
    if let Some(mention) = mention {
        return Ok(target_from_user(&mention.user));
    }
    if let Some(reply) = msg.reply_to_message() {
        return match reply.from.as_ref() {
            Some(user) => Ok(target_from_user(user)),
            None => Err("Reply target has no user".to_string()),
        };
    }
    Err(
        "Specify a target: @username, mention the member, or reply to the member's message."
            .to_string(),
    )
}

fn target_from_user(user: &User) -> Target {
    Target {
        user: user.id,
        label: display_user(user),
        handle: user.username.as_deref().map(Handle::new),
    }
}

/// A `text_mention` entity in the command message: the mentioned user and its UTF-16 span.
struct Mention {
    user: User,
    offset: usize,
    length: usize,
}

fn text_mention(msg: &Message) -> Option<Mention> {
    msg.entities()?
        .iter()
        .find_map(|entity| match &entity.kind {
            MessageEntityKind::TextMention { user } => Some(Mention {
                user: user.clone(),
                offset: entity.offset,
                length: entity.length,
            }),
            _ => None,
        })
}

fn display_user(user: &User) -> String {
    match user.username.as_deref() {
        Some(username) => format!("@{username}"),
        None => format!("user {}", user.id.0),
    }
}
