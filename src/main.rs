mod albums;
mod bot;
mod commands;
mod config;
mod model;
mod permissions;
mod rollover;
mod rules;
mod storage;

use std::collections::HashMap;

use teloxide::dispatching::Dispatcher;
use teloxide::types::UserId;
use teloxide::{Bot, dptree};
use tracing_subscriber::EnvFilter;

use crate::bot::App;
use crate::config::Config;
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
    let bot = Bot::new(&config.bot_token);
    let storage = Storage::connect(&config.storage).await?;
    let handles: HashMap<String, UserId> = storage.all_handles().await.into_iter().collect();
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
