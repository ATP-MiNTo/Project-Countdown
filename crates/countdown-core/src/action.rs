use serde::{Deserialize, Serialize};

/// What happens when the timer ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    #[default]
    Hibernate,
    Shutdown,
}

impl Action {
    /// Noun used in titles, such as "Shutdown in 10 seconds".
    pub fn title(self) -> &'static str {
        match self {
            Self::Hibernate => "Hibernate",
            Self::Shutdown => "Shutdown",
        }
    }
}
