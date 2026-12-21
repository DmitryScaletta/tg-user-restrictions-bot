use std::time::Duration;

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use tracing::{info, warn};

use crate::bot::App;
use crate::permissions::apply_permissions;

pub async fn run_rollover(app: &App) {
    let mut reset = 0usize;
    for (chat, user, mut state) in app.storage.all_members().await {
        let today = app.config.today(chat);
        if state.day.as_deref() == Some(today.as_str()) {
            continue;
        }
        state.reset_usage();
        state.day = Some(today.clone());
        app.storage.save_member(chat, user, &state).await;
        apply_permissions(app, chat, user, &state).await;
        reset = reset.saturating_add(1);
    }
    if reset > 0 {
        info!(members = reset, "rollover applied");
    }
}

pub async fn rollover_loop(app: App) {
    loop {
        let wait = app
            .config
            .groups
            .values()
            .map(|group| duration_until_next_midnight(&group.timezone))
            .min()
            .unwrap_or(Duration::from_secs(60));
        tokio::time::sleep(wait).await;
        info!("daily rollover");
        run_rollover(&app).await;
    }
}

fn duration_until_next_midnight(timezone: &TimeZone) -> Duration {
    let now = ZonedDateTime::now().with_time_zone(timezone.clone());
    let next = now
        .date()
        .tomorrow()
        .and_then(|date| date.to_zoned_datetime(timezone.clone()));
    match next {
        Ok(next) => {
            let diff = now.duration_until(&next);
            if diff.is_negative() {
                Duration::from_secs(60)
            } else {
                diff.unsigned_abs().saturating_add(Duration::from_secs(1))
            }
        }
        Err(err) => {
            warn!(%err, "cannot compute next midnight; retrying in an hour");
            Duration::from_secs(3600)
        }
    }
}
