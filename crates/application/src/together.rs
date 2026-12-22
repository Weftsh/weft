//! Asks of many places side by side, up to a most, with no executor named: how a pass over everyone's servers waits as
//! long as its slowest few rather than for each in turn, where one team's silent ones hold up every other team's. What
//! is done with the answers stays one at a time, in order.

use core::future::Future;
use core::pin::Pin;
use core::task::Poll;
use std::future::poll_fn;

/// Runs each of `work`, `most` of them under way at a time, and gives what each came to, in the order given.
pub(crate) async fn together<F: Future>(most: usize, work: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut waiting = work.into_iter().enumerate();
    let mut under_way: Vec<(usize, Pin<Box<F>>)> = Vec::new();
    let mut done: Vec<(usize, F::Output)> = Vec::new();
    poll_fn(|cx| {
        loop {
            while under_way.len() < most.max(1)
                && let Some((place, one)) = waiting.next()
            {
                under_way.push((place, Box::pin(one)));
            }
            let before = under_way.len();
            let mut at = 0;
            while let Some((place, one)) = under_way.get_mut(at) {
                match one.as_mut().poll(cx) {
                    Poll::Ready(came_to) => {
                        done.push((*place, came_to));
                        drop(under_way.swap_remove(at));
                    }
                    Poll::Pending => at += 1,
                }
            }
            if under_way.is_empty() && before == 0 {
                return Poll::Ready(());
            }
            // One that ended leaves room for the next, which is started before waiting again.
            if under_way.len() == before {
                return Poll::Pending;
            }
        }
    })
    .await;
    done.sort_by_key(|(place, _)| *place);
    done.into_iter().map(|(_, came_to)| came_to).collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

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
        assert_eq!(block_on(together(8, work)), (0..50).collect::<Vec<_>>());
        assert_eq!((now.get(), most.get()), (0, 8));
        assert_eq!(block_on(together(8, Vec::<core::future::Ready<()>>::new())), []);
    }
}
