//! Helpers shared by the WinRT sources.

use std::sync::mpsc::Sender;

use windows::Foundation::TypedEventHandler;
use windows::core::RuntimeType;

/// A handler that only hands a command to the source's own thread: WinRT raises events on its
/// thread pool, where waiting for asynchronous calls would hold up other events.
pub fn forward<S, A, C>(
    commands: &Sender<C>,
    command: impl Fn() -> C + Send + 'static,
) -> TypedEventHandler<S, A>
where
    S: RuntimeType + 'static,
    A: RuntimeType + 'static,
    C: Send + 'static,
{
    let commands = commands.clone();
    TypedEventHandler::new(move |_, _| {
        let _ = commands.send(command());
        Ok(())
    })
}
