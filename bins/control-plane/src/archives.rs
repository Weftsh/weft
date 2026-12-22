//! The archives of folders in this control plane's memory at once (decision 0096): one is read whole to be hashed and
//! stored, and read whole again to be handed to the server that builds it, so what they may take together is bounded,
//! and what one team's may take of that too, whoever asks and however slowly it is sent. An archive waits its turn
//! unread, which costs nothing but its connection.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use hyper::body::{Frame, SizeHint};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;
use weft_domain::TeamId;
use weft_domain::upload::MOST_PACKED;

/// Room is counted in these, so a folder of a few kilobytes takes one and the largest takes a hundred.
const UNIT: u64 = 1024 * 1024;
/// Room for four of the largest at once, and for two of one team's.
const ALL: usize = 400;
const OF_ONE_TEAM: usize = 200;
/// How long an archive waits for room before it is turned away.
const WAITS: Duration = Duration::from_secs(60);
/// How much of an archive is handed to its connection at a time.
const PIECE: usize = 64 * 1024;
/// How long an archive has to leave: as long as the agent gives its fetch, after which nobody is reading it.
const LEAVES_WITHIN: Duration = Duration::from_secs(10 * 60);

/// The room, and each team's share of it while one of its archives holds or waits for some.
#[derive(Debug)]
pub(crate) struct Archives {
    all: Arc<Semaphore>,
    teams: Mutex<HashMap<TeamId, Weak<Semaphore>>>,
}

/// Room for one archive, given back when this is dropped.
#[derive(Debug)]
pub(crate) struct Room {
    _team: OwnedSemaphorePermit,
    _all: OwnedSemaphorePermit,
}

impl Default for Archives {
    fn default() -> Self {
        Self { all: Arc::new(Semaphore::new(ALL)), teams: Mutex::default() }
    }
}

impl Archives {
    /// Room for an archive of `team`'s of `bytes`, waited for; none when there was none for a minute. The team's own
    /// share is taken first, so a team waiting on itself holds none of what others could use.
    pub(crate) async fn room(&self, team: &TeamId, bytes: u64) -> Option<Room> {
        let units = u32::try_from(bytes.min(MOST_PACKED).div_ceil(UNIT).max(1)).ok()?;
        let share = self.share(team);
        let taken = async {
            let _team = share.acquire_many_owned(units).await.ok()?;
            let _all = Arc::clone(&self.all).acquire_many_owned(units).await.ok()?;
            Some(Room { _team, _all })
        };
        tokio::time::timeout(WAITS, taken).await.ok().flatten()
    }

    fn share(&self, team: &TeamId) -> Arc<Semaphore> {
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        // A share nobody holds or waits for goes, so the map holds only teams with an archive on its way.
        teams.retain(|_, share| share.strong_count() > 0);
        if let Some(share) = teams.get(team).and_then(Weak::upgrade) {
            return share;
        }
        let share = Arc::new(Semaphore::new(OF_ONE_TEAM));
        teams.insert(team.clone(), Arc::downgrade(&share));
        share
    }
}

/// `archive` as an answer that keeps its `room` until the last of it is with the connection: a reader that is slow
/// holds the room of its own team's archive and nothing more, and for no longer than an agent's fetch may take.
pub(crate) fn answered(archive: Vec<u8>, room: Room) -> Body {
    Body::new(Held { left: archive.into(), until: Instant::now() + LEAVES_WITHIN, _room: room })
}

struct Held {
    left: Bytes,
    until: Instant,
    _room: Room,
}

impl HttpBody for Held {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        if self.left.is_empty() {
            return Poll::Ready(None);
        }
        if Instant::now() >= self.until {
            return Poll::Ready(Some(Err(std::io::ErrorKind::TimedOut.into())));
        }
        let most = PIECE.min(self.left.len());
        Poll::Ready(Some(Ok(Frame::data(self.left.split_to(most)))))
    }

    fn is_end_stream(&self) -> bool {
        self.left.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(u64::try_from(self.left.len()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;

    use super::*;

    fn team(id: &str) -> TeamId {
        TeamId::parse(id).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn holds_four_of_the_largest_at_once_and_two_of_one_teams() {
        let archives = Archives::default();
        let first = archives.room(&team("team_a"), MOST_PACKED).await;
        let second = archives.room(&team("team_a"), MOST_PACKED).await;
        assert!(first.is_some() && second.is_some());
        assert!(
            archives.room(&team("team_a"), 1).await.is_none(),
            "a third of one team's waits a minute for room"
        );
        let third = archives.room(&team("team_b"), MOST_PACKED).await;
        let fourth = archives.room(&team("team_c"), MOST_PACKED).await;
        assert!(third.is_some() && fourth.is_some(), "other teams' are never held back by it");
        assert!(archives.room(&team("team_d"), 1).await.is_none());
        drop(third);
        assert!(archives.room(&team("team_d"), MOST_PACKED).await.is_some());
        drop((first, second));
        assert!(archives.room(&team("team_a"), MOST_PACKED).await.is_some());
        drop(fourth);
        assert_eq!(archives.all.available_permits(), ALL, "all of it came back");
        archives.share(&team("team_e"));
        assert_eq!(archives.teams.lock().unwrap().len(), 1, "a team with no archive on its way is forgotten");
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_holds_its_room_until_all_of_it_has_been_read() {
        let archives = Archives::default();
        let room = archives.room(&team("team_a"), MOST_PACKED).await.unwrap();
        let mut body = answered(vec![7; PIECE + 1], room);
        assert_eq!(body.frame().await.unwrap().unwrap().into_data().unwrap().len(), PIECE);
        assert_eq!(archives.all.available_permits(), ALL - 100);
        assert_eq!(body.collect().await.unwrap().to_bytes().len(), 1);
        assert_eq!(archives.all.available_permits(), ALL);
        let room = archives.room(&team("team_a"), MOST_PACKED).await.unwrap();
        let mut slow = answered(vec![7; 2 * PIECE], room);
        assert!(slow.frame().await.unwrap().is_ok());
        tokio::time::advance(LEAVES_WITHIN).await;
        assert!(slow.frame().await.unwrap().is_err(), "a reader slower than any agent's fetch is let go");
    }
}
