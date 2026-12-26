//! The fixed `shutdown.exe` command lines and their failure report.

use crate::action::Action;
use serde::Serialize;

pub const PROGRAM: &str = "shutdown.exe";
const HIBERNATE_HINT: &str =
    "Hibernation may be disabled \u{2014} run 'powercfg /hibernate on' as admin.";

/// Arguments for the action. Nothing typed by a user ever ends up here.
///
/// `/t 0` matters for shutdown: any longer delay makes Windows force apps closed.
pub fn args(action: Action, force: bool) -> &'static [&'static str] {
    match (action, force) {
        (Action::Hibernate, _) => &["/h", "/f"],
        (Action::Shutdown, true) => &["/s", "/f", "/t", "0"],
        (Action::Shutdown, false) => &["/s", "/t", "0"],
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Failure {
    pub command: String,
    /// Exit code, or why the command could not be run at all.
    pub detail: String,
    pub hint: Option<&'static str>,
}

impl Failure {
    pub fn new(action: Action, force: bool, detail: String) -> Self {
        Self {
            command: format!("shutdown {}", args(action, force).join(" ")),
            detail,
            hint: (action == Action::Hibernate).then_some(HIBERNATE_HINT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_arguments() {
        assert_eq!(args(Action::Hibernate, true), ["/h", "/f"]);
        assert_eq!(args(Action::Hibernate, false), ["/h", "/f"]);
        assert_eq!(args(Action::Shutdown, true), ["/s", "/f", "/t", "0"]);
        assert_eq!(args(Action::Shutdown, false), ["/s", "/t", "0"]);
    }

    #[test]
    fn only_hibernate_has_the_hint() {
        let hibernate = Failure::new(Action::Hibernate, true, "Exit code 50".into());
        assert_eq!(hibernate.command, "shutdown /h /f");
        assert!(hibernate.hint.is_some());
        assert!(Failure::new(Action::Shutdown, false, String::new())
            .hint
            .is_none());
    }
}
