mod components;
mod event;
mod message_loop;
mod render;
mod sources;
mod state;

use std::collections::HashSet;

use event::{Event, Topic};
use sources::Sources;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    // Until components exist and declare their own subscriptions.
    let topics = HashSet::from([Topic::Time]);
    let sources = Sources::start(&topics)?;

    log::info!("WindUp started, Ctrl+C to quit");
    message_loop::run(|msg| {
        if let Some(event) = sources.translate(msg) {
            handle(event);
        }
    })?;
    log::info!("WindUp stopped");
    Ok(())
}

fn handle(event: Event) {
    log::info!("{event:?}");
}
