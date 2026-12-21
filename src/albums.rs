use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use teloxide::prelude::*;
use teloxide::types::MessageId;
use tokio::sync::Mutex;
use tracing::{info, warn};

use crate::bot::App;
use crate::rules;

const ALBUM_DEBOUNCE: Duration = Duration::from_millis(1200);

#[derive(Clone, Default)]
pub struct AlbumBuffer(Arc<Mutex<HashMap<String, AlbumEntry>>>);

struct AlbumEntry {
    messages: Vec<Message>,
    last: Instant,
    waiter: bool,
}

pub async fn on_album_item(app: &App, msg: Message) {
    let Some(group_id) = msg.media_group_id() else {
        return;
    };
    let key = format!("{}:{}", msg.chat.id.0, group_id.0);
    let spawn = {
        let mut albums = app.albums.0.lock().await;
        let entry = albums.entry(key.clone()).or_insert_with(|| AlbumEntry {
            messages: Vec::new(),
            last: Instant::now(),
            waiter: false,
        });
        entry.messages.push(msg);
        entry.last = Instant::now();
        if entry.waiter {
            false
        } else {
            entry.waiter = true;
            true
        }
    };
    if spawn {
        let app = app.clone();
        drop(tokio::spawn(async move {
            album_waiter(&app, key).await;
        }));
    }
}

async fn album_waiter(app: &App, key: String) {
    loop {
        tokio::time::sleep(ALBUM_DEBOUNCE).await;
        let batch = {
            let mut albums = app.albums.0.lock().await;
            match albums.get(&key) {
                None => None,
                Some(entry) if entry.last.elapsed() >= ALBUM_DEBOUNCE => {
                    albums.remove(&key).map(|entry| entry.messages)
                }
                Some(_) => continue,
            }
        };
        match batch {
            Some(messages) => {
                on_album(app, messages).await;
                return;
            }
            None if !app.albums.0.lock().await.contains_key(&key) => return,
            None => {}
        }
    }
}

async fn on_album(app: &App, messages: Vec<Message>) {
    let Some(first) = messages.first() else {
        return;
    };
    let chat = first.chat.id;
    let Some(user) = messages.iter().find_map(|msg| msg.from.as_ref()).cloned() else {
        return;
    };
    if user.is_bot {
        return;
    }

    let today = app.config.today(chat);
    let mut state = app.storage.get_member(chat, user.id).await.unwrap_or_default();
    let day_changed = state.ensure_day(&today);
    let content = rules::content_of(&messages);
    let accepted = rules::try_accept_new(&mut state, &content, None);

    if accepted {
        if !state.is_empty() {
            app.storage.save_member(chat, user.id, &state).await;
        }
    } else {
        if day_changed && !state.is_empty() {
            app.storage.save_member(chat, user.id, &state).await;
        }
        let ids: Vec<MessageId> = messages.iter().map(|msg| msg.id).collect();
        info!(chat = chat.0, user = user.id.0, items = ids.len(), "rejecting album");
        if let Err(err) = app.bot.delete_messages(chat, ids).await {
            warn!(%err, "failed to delete album");
        }
    }
}
