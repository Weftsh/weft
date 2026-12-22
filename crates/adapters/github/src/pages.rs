//! GitHub's lists, read whole. GitHub answers a list 100 at a time at most, and a shorter page is its last. Someone in
//! more organisations or teams than one page holds was not let into a preview that named one of the others, and a pull
//! request with more comments than that before Weft's own was given another at every deploy.

const PER_PAGE: usize = 100;
/// More pages than any list Weft reads has: a list that goes on past them is an answer Weft cannot read.
const MOST_PAGES: u32 = 50;

/// Everything the list at `path` holds, each page asked of `read`; `endless` says what is wrong with one that never ends.
pub(crate) fn every_page<T, E>(
    path: &str,
    read: impl Fn(&str) -> Result<Vec<T>, E>,
    endless: impl FnOnce(String) -> E,
) -> Result<Vec<T>, E> {
    let joined = if path.contains('?') { '&' } else { '?' };
    let mut all = Vec::new();
    for page in 1..=MOST_PAGES {
        let here = read(&format!("{path}{joined}per_page={PER_PAGE}&page={page}"))?;
        let last = here.len() < PER_PAGE;
        all.extend(here);
        if last {
            return Ok(all);
        }
    }
    Err(endless(format!("GitHub's answer to {path} goes on past {MOST_PAGES} pages")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list of `count`, and how many of its pages were asked for.
    fn read_of(count: usize) -> (Result<Vec<usize>, String>, Vec<String>) {
        let asked = std::cell::RefCell::new(Vec::new());
        let page = |path: &str| {
            asked.borrow_mut().push(path.to_owned());
            let number: usize = path.rsplit('=').next().unwrap().parse().unwrap();
            Ok((0..count).skip(PER_PAGE * (number - 1)).take(PER_PAGE).collect())
        };
        let all = every_page("/user/orgs", page, |why| why);
        (all, asked.into_inner())
    }

    #[test]
    fn reads_every_page_and_asks_for_none_past_the_last() {
        assert_eq!(read_of(0), (Ok(Vec::new()), vec!["/user/orgs?per_page=100&page=1".to_owned()]));
        for (count, pages) in [(99, 1), (100, 2), (101, 2), (250, 3)] {
            let (all, asked) = read_of(count);
            assert_eq!((all, asked.len()), (Ok((0..count).collect()), pages), "{count}");
        }
        let (all, asked) = read_of(1_000_000);
        assert!(all.unwrap_err().contains("past 50 pages"));
        assert_eq!(asked.len(), 50);
    }

    #[test]
    fn adds_the_page_to_what_a_path_asks_already() {
        let paths = std::cell::RefCell::new(Vec::new());
        let read = |path: &str| {
            paths.borrow_mut().push(path.to_owned());
            Ok::<Vec<u8>, String>(Vec::new())
        };
        every_page("/pulls?state=open", read, |why| why).unwrap();
        assert_eq!(paths.into_inner(), ["/pulls?state=open&per_page=100&page=1"]);
    }
}
