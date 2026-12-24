//! How much a log line matters, and the word for it.

/// How much a line matters, those that matter most first: `Level::Warn < Level::Info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Level {
    pub const ALL: [Self; 5] = [Self::Error, Self::Warn, Self::Info, Self::Debug, Self::Trace];

    /// The word for it between a server and the control plane.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_read_from_its_word_and_from_no_other_text() {
        let words = Level::ALL.map(Level::as_str);
        assert_eq!(words, ["error", "warn", "info", "debug", "trace"]);
        assert_eq!(words.map(Level::parse), Level::ALL.map(Some));
        assert_eq!(["", "ERROR", " warn", "warning", "3"].map(Level::parse), [None; 5]);
    }
}
