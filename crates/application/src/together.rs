//! Asks of many places side by side, up to a most, with no executor named: how a pass over everyone's servers waits as
//! long as its slowest few rather than for each in turn, where one team's silent ones hold up every other team's. What
//! is done with the answers stays one at a time, each done as it comes.

use core::future::Future;
use core::pin::Pin;
use core::task::Poll;
use std::collections::VecDeque;
use std::future::poll_fn;

/// Runs each of `work`, `most` of them under way at a time, and does `then` with what each comes to, one at a time and
/// as it comes, the rest going on meanwhile. Gives what `then` came to for each, in the order the work was given.
pub(crate) async fn together<F: Future, G: Future>(
    most: usize,
    work: impl IntoIterator<Item = F>,
    then: impl Fn(F::Output) -> G,
) -> Vec<G::Output> {
    let mut waiting = work.into_iter().enumerate();
    let mut under_way: Vec<(usize, Pin<Box<F>>)> = Vec::new();
    let mut came: VecDeque<(usize, F::Output)> = VecDeque::new();
    let mut acting: Option<(usize, Pin<Box<G>>)> = None;
    let mut done: Vec<(usize, G::Output)> = Vec::new();
    poll_fn(|cx| {
        loop {
            while under_way.len() < most.max(1)
                && let Some((place, one)) = waiting.next()
            {
                under_way.push((place, Box::pin(one)));
            }
            let before = under_way.len();
            under_way.retain_mut(|(place, one)| match one.as_mut().poll(cx) {
                Poll::Ready(came_to) => {
                    came.push_back((*place, came_to));
                    false
                }
                Poll::Pending => true,
            });
            let mut went_on = under_way.len() < before;
            if let Some((place, act)) = acting.as_mut()
                && let Poll::Ready(came_to) = act.as_mut().poll(cx)
            {
                done.push((*place, came_to));
                acting = None;
                went_on = true;
            }
            if acting.is_none()
                && let Some((place, came_to)) = came.pop_front()
            {
                acting = Some((place, Box::pin(then(came_to))));
                went_on = true;
            }
            // One that ended leaves room for the next, and one just begun is asked at once, before waiting again.
            if !went_on {
                let over = under_way.is_empty() && acting.is_none();
                return if over { Poll::Ready(()) } else { Poll::Pending };
            }
        }
    })
    .await;
    done.sort_by_key(|(place, _)| *place);
    done.into_iter().map(|(_, came_to)| came_to).collect()
}

#[cfg(test)]
mod tests {
    use core::future::ready;
    use std::cell::{Cell, RefCell};

    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn does_everything_in_order_with_no_more_together_than_its_most() {
        let (now, most) = (Cell::new(0_usize), Cell::new(0_usize));
        let work = (0..50_usize).map(|n| {
            let (now, most) = (&now, &most);
            async move {
                now.set(now.get() + 1);
                most.set(most.get().max(now.get()));
                let mut polls = 0;
                poll_fn(|_| {
                    polls += 1;
                    if polls > 50 - n { Poll::Ready(()) } else { Poll::Pending }
                })
                .await;
                now.set(now.get() - 1);
                n
            }
        });
        assert_eq!(block_on(together(8, work, ready)), (0..50).collect::<Vec<_>>());
        assert_eq!((now.get(), most.get()), (0, 8));
        assert_eq!(block_on(together(8, Vec::<core::future::Ready<()>>::new(), ready)), []);
    }

    /// The first asked answers only once the rest have been acted on, so waiting for every answer would never end; and
    /// what is done with one takes a few polls, in which no other's is begun.
    #[test]
    fn acts_on_each_as_it_comes_and_on_one_at_a_time() {
        let (acted, acting) = (RefCell::new(Vec::new()), Cell::new(false));
        let work = (0..5_usize).map(|n| {
            let acted = &acted;
            let mut polls = 0;
            poll_fn(move |_| {
                polls += 1;
                assert!(polls < 1_000, "nothing is done until every one has answered");
                if n == 0 && acted.borrow().len() < 4 { Poll::Pending } else { Poll::Ready(n) }
            })
        });
        let done = together(8, work, |n| {
            assert!(!acting.replace(true), "two at once");
            let (mut polls, acting, acted) = (0, &acting, &acted);
            poll_fn(move |_| {
                polls += 1;
                if polls < 3 {
                    return Poll::Pending;
                }
                acting.set(false);
                acted.borrow_mut().push(n);
                Poll::Ready(n * 10)
            })
        });
        assert_eq!(block_on(done), [0, 10, 20, 30, 40]);
        assert_eq!(*acted.borrow(), [1, 2, 3, 4, 0]);
    }
}
