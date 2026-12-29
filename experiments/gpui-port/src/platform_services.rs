//! Window-scoped GPUI services for the experiment. See platform_services/README.md.
pub mod admission;
#[cfg(feature = "core-adapter")]
pub mod artwork;
#[cfg(feature = "core-adapter")]
pub mod clipboard_worker;
pub mod exit;
#[cfg(feature = "core-adapter")]
pub mod host_bridge;
pub mod lifecycle;
pub mod paths;
pub mod png;
#[cfg(all(feature = "core-adapter", target_os = "linux"))]
pub mod publication;
#[cfg(feature = "core-adapter")]
pub mod storage;
pub mod transfer;

use crate::dispatch::SessionToken;
use admission::{Gate, Held, Revision};
use gpui::{AnyWindowHandle, App, PathPromptOptions, Window};
use paths::{Asset, Destination};
use std::{future::Future, path::Path};

pub type Document = Revision<SessionToken>;
pub type Pending<T> = Held<SessionToken, T>;

pub use admission::Error;

/// One per live window. Keep on the UI thread, even while an owned task is pending.
/// Cancelling invalidates its receipt, without pretending to dismiss an OS modal.
pub struct Services {
    window: AnyWindowHandle,
    gate: Gate<SessionToken>,
    closing: bool,
}

impl Services {
    pub fn new(window: &Window) -> Self {
        Self { window: window.window_handle(), gate: Gate::default(), closing: false }
    }

    pub fn busy(&self) -> bool {
        self.closing || self.gate.busy()
    }

    pub fn cancel(&self) {
        self.gate.cancel();
    }

    fn check_window(&self, window: &Window) -> Result<(), Error> {
        if window.window_handle() != self.window {
            return Err(Error::WrongWindow);
        }
        Ok(())
    }

    fn reserve(&mut self, window: &Window, current: Document) -> Result<Pending<()>, Error> {
        self.check_window(window)?;
        if self.closing || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        self.gate.begin(current).ok_or(Error::Busy)
    }

    /// Start on the event thread. The returned future owns its receiver and
    /// carries no App or Window borrow. Dispatch the receipt to the worker.
    pub fn open(
        &mut self,
        window: &Window,
        app: &App,
        current: Document,
    ) -> Result<impl Future<Output = Result<Pending<Asset>, Error>> + use<>, Error> {
        let held = self.reserve(window, current)?;
        let result =
            app.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        Ok(async move {
            let paths = admission::selected(result.await)?;
            let asset = Asset::single(&paths)?;
            Ok(held.with(asset))
        })
    }

    /// Save As proposes an exact .procraft destination. Never rewrite the
    /// suffix after the platform may already have asked about overwriting.
    pub fn save_as(
        &mut self,
        window: &Window,
        app: &App,
        current: Document,
        directory: &Path,
        suggested_name: &str,
    ) -> Result<impl Future<Output = Result<Pending<Destination>, Error>> + use<>, Error> {
        if !current.has_canvas() {
            return Err(Error::NoCanvas);
        }
        paths::check_suggestion(directory, suggested_name)?;
        let held = self.reserve(window, current)?;
        let result = app.prompt_for_new_path(directory, Some(suggested_name));
        Ok(async move {
            let path = admission::selected(result.await)?;
            Ok(held.with(Destination::new(path)?))
        })
    }

    /// Final UI handoff. Compare to a fresh worker revision, never just the
    /// revision captured when opening the chooser.
    pub fn deliver<T, R>(
        &self,
        window: &mut Window,
        current: Document,
        item: Pending<T>,
        apply: impl FnOnce(T, &mut Window) -> R,
    ) -> Result<R, Error> {
        self.check_window(window)?;
        Ok(item.finish(&self.gate, &current, |value| apply(value, window))?)
    }
}
