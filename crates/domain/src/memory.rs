//! How much memory each running instance of a project's app gets (decision 0257): each project says it for its
//! production and for its previews apart. Left to the default, production gets 512 MB and a preview 256.

use super::{PREVIEW_MEMORY_MB, PRODUCTION_MEMORY_MB};
use crate::env::EnvTarget;

/// The least an app may be given: a plain Node server answers in it.
pub const LEAST_MEMORY_MB: u32 = 128;
/// The most an app may be given: 64 GB.
pub const MOST_MEMORY_MB: u32 = 65_536;

/// The memory one environment's app gets: a whole number of megabytes from `LEAST_MEMORY_MB` to `MOST_MEMORY_MB`, or
/// what the platform gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryFigure(Option<u32>);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not an amount of memory Weft gives an app: a whole number of megabytes from {LEAST_MEMORY_MB} to \
     {MOST_MEMORY_MB}, or `default`"
)]
pub struct MemoryFigureError(pub String);

impl MemoryFigure {
    /// What the platform gives: 512 MB for production, 256 for a preview.
    pub const DEFAULT: Self = Self(None);

    /// `default`, or a whole number of megabytes in digits alone.
    pub fn parse(text: &str) -> Result<Self, MemoryFigureError> {
        let figure = text.trim();
        if figure == "default" {
            return Ok(Self::DEFAULT);
        }
        // Rust's own reading of a number takes `+512` too.
        let digits = figure.bytes().all(|b| b.is_ascii_digit());
        let megabytes = figure.parse::<u32>().ok().filter(|_| digits).filter(|mb| Self::is_given(*mb));
        megabytes.map(|mb| Self(Some(mb))).ok_or_else(|| MemoryFigureError(text.to_owned()))
    }

    /// As a store keeps it: nothing for the default, else the megabytes.
    #[must_use]
    pub const fn stored(self) -> Option<u32> {
        self.0
    }

    /// What `stored` made. A number no figure has, as a later release may keep one, reads as the default.
    #[must_use]
    pub fn from_stored(stored: Option<u32>) -> Self {
        Self(stored.filter(|mb| Self::is_given(*mb)))
    }

    fn is_given(megabytes: u32) -> bool {
        (LEAST_MEMORY_MB..=MOST_MEMORY_MB).contains(&megabytes)
    }
}

impl std::fmt::Display for MemoryFigure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            None => f.write_str("default"),
            Some(megabytes) => write!(f, "{megabytes}"),
        }
    }
}

/// The memory a project's production and its previews get.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MemoryFigures {
    pub previews: MemoryFigure,
    pub production: MemoryFigure,
}

impl MemoryFigures {
    /// How many megabytes an app of `environment` gets: its figure, or the platform's where it has none.
    #[must_use]
    pub fn megabytes(&self, environment: EnvTarget) -> u64 {
        let (figure, default) = match environment {
            EnvTarget::Production => (self.production, PRODUCTION_MEMORY_MB),
            EnvTarget::Preview => (self.previews, PREVIEW_MEMORY_MB),
        };
        figure.stored().map_or(default, u64::from)
    }
}

/// Both in megabytes, and which of them the project left to the platform: "production 1024 MB, previews 256 MB (default)".
impl std::fmt::Display for MemoryFigures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let default = |figure: MemoryFigure| if figure == MemoryFigure::DEFAULT { " (default)" } else { "" };
        let (production, previews) =
            (self.megabytes(EnvTarget::Production), self.megabytes(EnvTarget::Preview));
        write!(
            f,
            "production {production} MB{}, previews {previews} MB{}",
            default(self.production),
            default(self.previews)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figure(text: &str) -> MemoryFigure {
        MemoryFigure::parse(text).unwrap()
    }

    #[test]
    fn reads_default_and_whole_megabytes_from_128_to_65536() {
        assert_eq!(figure("default"), MemoryFigure::DEFAULT);
        for (text, megabytes) in [("128", 128), ("129", 129), (" 2048 ", 2048), ("65536", 65_536)] {
            assert_eq!(figure(text).stored(), Some(megabytes), "{text}");
        }
    }

    fn refuses(text: &str) {
        let said = MemoryFigure::parse(text).unwrap_err().to_string();
        let words = "is not an amount of memory Weft gives an app: a whole number of megabytes from 128 to 65536, or `default`";
        assert_eq!(said, format!("`{text}` {words}"));
    }

    #[test]
    fn refuses_64() {
        refuses("64");
    }

    #[test]
    fn refuses_127_one_less_than_the_least() {
        refuses("127");
    }

    #[test]
    fn refuses_65537_one_more_than_the_most() {
        refuses("65537");
    }

    #[test]
    fn refuses_a_part_of_a_megabyte() {
        refuses("128.5");
    }

    #[test]
    fn refuses_a_unit() {
        refuses("1GB");
    }

    #[test]
    fn refuses_a_number_below_nothing() {
        refuses("-1");
    }

    #[test]
    fn refuses_an_empty_text() {
        refuses("");
    }

    #[test]
    fn refuses_a_sign_and_a_number_no_integer_holds() {
        refuses("+512");
        refuses("99999999999");
    }

    #[test]
    fn an_environment_gets_its_figure_or_512_for_production_and_256_for_previews() {
        let none = MemoryFigures::default();
        assert_eq!(none.megabytes(EnvTarget::Production), 512);
        assert_eq!(none.megabytes(EnvTarget::Preview), 256);
        let production = MemoryFigures { production: figure("2048"), ..none };
        assert_eq!(production.megabytes(EnvTarget::Production), 2048);
        assert_eq!(production.megabytes(EnvTarget::Preview), 256, "the previews' is their own");
        let previews = MemoryFigures { previews: figure("128"), ..none };
        assert_eq!(previews.megabytes(EnvTarget::Production), 512, "production's is its own");
        assert_eq!(previews.megabytes(EnvTarget::Preview), 128);
    }

    #[test]
    fn names_both_figures_and_which_were_left_to_weft() {
        let said = |production, previews| {
            MemoryFigures { production: figure(production), previews: figure(previews) }.to_string()
        };
        assert_eq!(said("default", "default"), "production 512 MB (default), previews 256 MB (default)");
        assert_eq!(said("512", "128"), "production 512 MB, previews 128 MB");
    }

    #[test]
    fn is_kept_and_read_back_unchanged() {
        for text in ["default", "128", "65536"] {
            assert_eq!(MemoryFigure::from_stored(figure(text).stored()), figure(text));
            assert_eq!(figure(text).to_string(), text);
        }
        for outside in [0, 127, 65_537] {
            assert_eq!(MemoryFigure::from_stored(Some(outside)), MemoryFigure::DEFAULT, "{outside}");
        }
    }
}
