mod admin;
mod app;
mod bot;
mod commands;
mod config;
mod feedback;
mod handles;
mod model;
mod permissions;
mod rollover;
mod rules;
mod storage;

use std::collections::HashMap;

use teloxide::dispatching::Dispatcher;
use teloxide::types::UserId;
use teloxide::{Bot, dptree};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::app::App;
use crate::config::Config;
use crate::model::Handle;
use crate::storage::Storage;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_err| EnvFilter::new("info")),
        )
        .init();

    let config = Config::from_env()?;
    info!(groups = config.groups.len(), "starting bot");
    let bot = Bot::new(&config.bot_token);
    let storage = Storage::connect(&config.storage).await?;
    let members = storage.all_members().await;
    let handles: HashMap<Handle, UserId> = members
        .iter()
        .filter_map(|(key, state)| state.handle.clone().map(|handle| (handle, key.user)))
        .collect();
    info!(
        members = members.len(),
        handles = handles.len(),
        "loaded stored members"
    );
    let app = App::new(bot, config, storage, handles);

    rollover::run_rollover(&app).await;
    drop(tokio::spawn(rollover::rollover_loop(app.clone())));

    let handler = dptree::entry().endpoint(bot::handle_update);
    Dispatcher::builder(app.bot.clone(), handler)
        .dependencies(dptree::deps![app])
        .enable_ctrlc_handler()
        .build()
        .dispatch()
        .await;

    Ok(())
}
