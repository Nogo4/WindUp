mod app;
mod components;
mod display;
mod event;
mod message_loop;
mod render;
mod sources;
mod state;

use app::App;
use components::clock::Clock;
use render::dcomp::DCompBackend;
use sources::Sources;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    display::init_dpi_awareness();
    let scale = display::system_scale();

    let mut app = App::new(Box::new(DCompBackend::new(scale)?));
    // Until the config decides which components exist.
    let clock = Clock::new(app.backend())?;
    app.mount(Box::new(clock), display::primary_screen(scale))?;

    let sources = Sources::start(&app.topics())?;

    log::info!("WindUp started, Ctrl+C to quit");
    message_loop::run(|msg| {
        if let Some(event) = sources.translate(msg) {
            app.handle(event);
        }
    })?;
    log::info!("WindUp stopped");
    Ok(())
}
