//! The title of the warning notification and the arguments it carries.

use crate::action::Action;

pub fn warning_title(action: Action, seconds: u64) -> String {
    let unit = if seconds == 1 { "second" } else { "seconds" };
    format!("{} in {seconds} {unit}", action.title())
}

/// The timer a notification belongs to, and what was clicked on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    Open(u64),
    Cancel(u64),
}

impl Activation {
    pub fn encode(self) -> String {
        match self {
            Self::Open(generation) => format!("open:{generation}"),
            Self::Cancel(generation) => format!("cancel:{generation}"),
        }
    }

    pub fn decode(text: &str) -> Option<Self> {
        let (verb, generation) = text.split_once(':')?;
        let generation = generation.parse().ok()?;
        match verb {
            "open" => Some(Self::Open(generation)),
            "cancel" => Some(Self::Cancel(generation)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(warning_title(Action::Shutdown, 5), "Shutdown in 5 seconds");
        assert_eq!(warning_title(Action::Hibernate, 1), "Hibernate in 1 second");
        assert_eq!(
            warning_title(Action::Hibernate, 10),
            "Hibernate in 10 seconds"
        );
    }

    #[test]
    fn round_trip_and_junk() {
        for activation in [Activation::Open(7), Activation::Cancel(u64::MAX)] {
            assert_eq!(Activation::decode(&activation.encode()), Some(activation));
        }
        for junk in ["", "cancel", "cancel:", "cancel:x", "stop:1"] {
            assert_eq!(Activation::decode(junk), None, "{junk}");
        }
    }
}
