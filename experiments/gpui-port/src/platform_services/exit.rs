//! A dirty answer is valid only for its associated, still-current revision.
use super::admission::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    CloseWindow,
    Quit,
}

impl Exit {
    pub fn check_scope(self, sole_window: bool) -> Result<(), Error> {
        if self == Self::Quit && !sole_window {
            return Err(Error::OtherWindows);
        }
        Ok(())
    }
}

/// The only destructive index is the explicit second button. A missing
/// receiver, a closed prompt or an unexpected index never means discard.
pub fn confirmed(dirty: bool, answer: Option<usize>) -> Result<(), Error> {
    match (dirty, answer) {
        (false, None) | (true, Some(1)) => Ok(()),
        _ => Err(Error::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::super::admission::{Gate, Revision, Stale};
    use super::*;

    #[test]
    fn unknown_save_status_and_cancelled_prompts_are_fail_closed() {
        let unknown = Revision::Canvas { session: 4, edits: 0, saved: None };
        assert!(unknown.dirty());
        assert!(!Revision::<u8>::Gallery(5).dirty());
        assert!(!Revision::Canvas { session: 4, edits: 7, saved: Some(7) }.dirty());
        for answer in [None, Some(0), Some(2), Some(usize::MAX)] {
            assert_eq!(confirmed(unknown.dirty(), answer), Err(Error::Cancelled));
        }
        assert!(confirmed(true, Some(1)).is_ok());
        assert!(confirmed(false, None).is_ok());
        assert!(confirmed(false, Some(1)).is_err());
    }

    #[test]
    fn edit_during_discard_or_new_window_during_quit_blocks_exit() -> Result<(), Error> {
        let mut gate = Gate::default();
        let before = Revision::Canvas { session: 9, edits: 10, saved: Some(7) };
        let after = Revision::Canvas { session: 9, edits: 11, saved: Some(7) };
        Exit::Quit.check_scope(true)?;
        let request = gate.begin(before).ok_or(Error::Busy)?;
        confirmed(before.dirty(), Some(1))?;
        assert!(gate.begin(after).is_none());
        let mut closed = false;
        assert_eq!(request.finish(&gate, &after, |()| closed = true), Err(Stale));
        assert!(!closed);
        assert_eq!(Exit::Quit.check_scope(false), Err(Error::OtherWindows));
        assert!(Exit::CloseWindow.check_scope(false).is_ok());
        Ok(())
    }
}
