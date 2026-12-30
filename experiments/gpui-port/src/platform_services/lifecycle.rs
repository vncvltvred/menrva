//! GPUI requests and observations stay on the owning window's event thread.
use super::{
    Document, Error, Pending, Services,
    exit::{self, Exit},
};
use gpui::{App, PromptButton, PromptLevel, Window};
use std::{future::Future, rc::Rc};

pub struct Clearance(Exit);

/// Install once at window creation. Veto first, then let the host drain
/// input and pending actions before requesting a decision from Services.
/// Never borrow a rendering entity recursively inside the close callback.
pub fn intercept_close(window: &Window, app: &App, request: impl Fn(&mut Window, &mut App) + 'static) {
    let request = Rc::new(request);
    window.on_window_should_close(app, move |window, app| {
        let request = Rc::clone(&request);
        window.defer(app, move |window, app| request(window, app));
        false
    });
}

pub(super) fn ask_discard(
    window: &mut Window,
    app: &mut App,
    current: Document,
) -> impl Future<Output = Result<(), Error>> + use<> {
    let dirty = current.dirty();
    let prompt = dirty.then(|| {
        window.prompt(
            PromptLevel::Warning,
            "Discard unsaved changes?",
            Some("Keep editing to save your artwork first."),
            &[PromptButton::cancel("Keep editing"), PromptButton::new("Discard changes")],
            app,
        )
    });
    async move {
        let answer = match prompt {
            Some(receiver) => Some(receiver.await.map_err(|_| Error::Disconnected)?),
            None => None,
        };
        exit::confirmed(dirty, answer)
    }
}

impl Services {
    /// Request activation without overriding other apps. Observe the OS
    /// response separately through Window::is_window_active.
    pub fn activate(&self, window: &Window, app: &App) -> Result<(), Error> {
        self.check_window(window)?;
        app.activate(false);
        window.activate_window();
        Ok(())
    }

    /// One deliberate toggle per action. Never synthesize success or retry
    /// on a timer while the platform is still transitioning.
    pub fn toggle_fullscreen(&self, window: &Window) -> Result<(), Error> {
        self.check_window(window)?;
        if self.busy() || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        window.toggle_fullscreen();
        Ok(())
    }

    pub fn window_state(&self, window: &Window) -> Result<WindowState, Error> {
        self.check_window(window)?;
        Ok(WindowState { active: window.is_window_active(), fullscreen: window.is_fullscreen() })
    }

    /// Call after worker drain. Freeze mutation and retain the old session
    /// until cancellation or a fresh successful finish_exit check.
    pub fn request_exit(
        &mut self,
        window: &mut Window,
        app: &mut App,
        current: Document,
        exit: Exit,
    ) -> Result<impl Future<Output = Result<Pending<Clearance>, Error>> + use<>, Error> {
        exit.check_scope(app.windows() == [self.window])?;
        let held = self.reserve(window, current)?;
        let confirmation = ask_discard(window, app, current);
        Ok(async move {
            confirmation.await?;
            Ok(held.with(Clearance(exit)))
        })
    }

    /// Acknowledge the worker's final barrier only after all input, GPU,
    /// storage and session owners are safe to release. No work is launched
    /// here. An app-wide quit must still account for every live window.
    pub fn finish_exit(
        &mut self,
        window: &mut Window,
        app: &App,
        current: Document,
        permission: Pending<Clearance>,
        barrier: Barrier,
    ) -> Result<(), Error> {
        self.check_window(window)?;
        if barrier != Barrier::Drained || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        let closing = &mut self.closing;
        permission.finish(&self.gate, &current, |Clearance(exit)| {
            exit.check_scope(app.windows() == [window.window_handle()])?;
            *closing = true;
            match exit {
                Exit::CloseWindow => window.remove_window(),
                Exit::Quit => app.quit(),
            }
            Ok(())
        })?
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowState {
    pub active: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Barrier {
    Pending,
    Drained,
}
