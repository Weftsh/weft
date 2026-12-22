//! How much an agent may say: every text and list in the body of a route in `AGENT_ROUTES` is one of these, so no
//! server fills the store, nor has the control plane ask it a question for each of a million made-up names. A test
//! holds every body to it (`agent_bodies_tests`). Text too long is cut (`Text`, `weft_domain::text`) and a list too long
//! read as far as it goes (`First`), rather than refuse all that came with it: the agent may be of another release than
//! this control plane. Only a list its sender splits (`Batch`) is refused when it is too long.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use serde::de::{Error, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
pub use weft_domain::Text;

/// An id or a digest: longer than any of Weft's (64 characters, `weft_domain::ids`), so one cut here names nothing.
pub type Name = Text<160>;
/// A host name: longer than DNS allows one to be.
pub type Host = Text<300>;
/// A word of a few: a state, a version.
pub type Word = Text<64>;
/// Why something is as it is, for a person to read.
pub type Why = Text<4_096>;
/// The longest line of a log kept, in bytes; longer ones are cut.
pub const LONGEST_LINE: usize = 4_096;
/// The most entries of a batch one call carries.
pub const MOST_AT_ONCE: usize = 1_000;

/// A list in a body, held to its first `MOST`: those past them are read over (`CUT`), or refuse the body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct List<T, const MOST: usize, const CUT: bool>(Vec<T>);

/// A list its sender splits, so a longer one is a mistake, refused and never half kept.
pub type Batch<T> = List<T, MOST_AT_ONCE, false>;
/// A list whose first `MOST` are read.
pub type First<T, const MOST: usize> = List<T, MOST, true>;

impl<T, const MOST: usize, const CUT: bool> List<T, MOST, CUT> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T, const MOST: usize> List<T, MOST, false> {
    /// `items` as batches of at most `MOST`, in order: none for none.
    pub fn split(items: impl IntoIterator<Item = T>) -> Vec<Self> {
        let mut items = items.into_iter().peekable();
        let mut batches = Vec::new();
        while items.peek().is_some() {
            batches.push(Self(items.by_ref().take(MOST).collect()));
        }
        batches
    }
}

impl<T, const MOST: usize> From<Vec<T>> for List<T, MOST, true> {
    fn from(mut items: Vec<T>) -> Self {
        items.truncate(MOST);
        Self(items)
    }
}

impl<T, const MOST: usize, const CUT: bool> Default for List<T, MOST, CUT> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const MOST: usize, const CUT: bool> Deref for List<T, MOST, CUT> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T, const MOST: usize, const CUT: bool> IntoIterator for List<T, MOST, CUT> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl<'de, T: Deserialize<'de>, const MOST: usize, const CUT: bool> Deserialize<'de> for List<T, MOST, CUT> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Items<T, const MOST: usize, const CUT: bool>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>, const MOST: usize, const CUT: bool> Visitor<'de> for Items<T, MOST, CUT> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "a list of at most {MOST}")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut read: A) -> Result<Vec<T>, A::Error> {
                let mut items = Vec::new();
                while items.len() < MOST {
                    let Some(item) = read.next_element()? else { return Ok(items) };
                    items.push(item);
                }
                while read.next_element::<IgnoredAny>()?.is_some() {
                    if !CUT {
                        return Err(A::Error::custom(format!("at most {MOST} at a time")));
                    }
                }
                Ok(items)
            }
        }

        from.deserialize_seq(Items::<T, MOST, CUT>(PhantomData)).map(Self)
    }
}

/// Hosts' TLS standings as an agent says them, each held as it is kept.
pub(crate) fn tls<'de, D: Deserializer<'de>, const MOST: usize>(
    from: D,
) -> Result<First<crate::TlsHostStatus, MOST>, D::Error> {
    let said = First::<crate::TlsHostStatus, MOST>::deserialize(from)?;
    Ok(List(said.into_iter().map(crate::TlsHostStatus::bounded).collect()))
}

/// `running` as an agent says it, held as a deployment keeps it.
pub(crate) fn running<'de, D: Deserializer<'de>>(from: D) -> Result<Option<weft_domain::Running>, D::Error> {
    Ok(Option::<weft_domain::Running>::deserialize(from)?.map(weft_domain::Running::bounded))
}

/// A smoke test as an agent says it, held as a deployment keeps it.
pub(crate) fn smoke<'de, D: Deserializer<'de>>(from: D) -> Result<weft_domain::SmokeTest, D::Error> {
    weft_domain::SmokeTest::deserialize(from).map(weft_domain::SmokeTest::bounded)
}

/// What an app wrote to its disk as an agent says it, held as it is measured.
pub(crate) fn writes<'de, D: Deserializer<'de>>(from: D) -> Result<weft_domain::DiskWrites, D::Error> {
    weft_domain::DiskWrites::deserialize(from).map(weft_domain::DiskWrites::bounded)
}

/// A server's hygiene report as its agent says it, held as it is kept.
pub(crate) fn hygiene<'de, D: Deserializer<'de>>(from: D) -> Result<crate::HygienePayload, D::Error> {
    crate::HygienePayload::deserialize(from).map(crate::HygienePayload::bounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_is_split_by_its_sender_and_refused_whole_when_it_was_not() {
        let batches = Batch::split(0..2_500);
        assert_eq!(batches.iter().map(|b| b.len()).collect::<Vec<_>>(), [1_000, 1_000, 500]);
        assert_eq!(batches[2].first(), Some(&2_000), "in order");
        assert!(Batch::<u32>::split(Vec::new()).is_empty(), "nothing to send is no call");
        let wire = serde_json::to_string(&batches[0]).unwrap();
        assert_eq!(serde_json::from_str::<Batch<u32>>(&wire).unwrap(), batches[0]);
        let over = serde_json::to_string(&(0..1_001).collect::<Vec<u32>>()).unwrap();
        let refused = serde_json::from_str::<Batch<u32>>(&over).unwrap_err().to_string();
        assert!(refused.contains("at most 1000 at a time"), "{refused}");
    }

    #[test]
    fn a_list_read_as_far_as_it_goes_keeps_its_first_and_reads_over_the_rest() {
        let read: First<Text<3>, 2> = serde_json::from_str(r#"["one", "two", "three", "four"]"#).unwrap();
        assert_eq!(read, First::from(vec![Text::from("one"), Text::from("two")]));
        assert_eq!(First::<_, 2>::from(vec![1, 2, 3]).to_vec(), [1, 2]);
    }
}

#[cfg(test)]
#[path = "agent_bodies_tests.rs"]
mod agent_bodies_tests;
