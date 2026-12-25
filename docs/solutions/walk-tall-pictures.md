# The walk got no picture of a very tall page

Solved (#957): the `website` area is in the walk's second wave, `SECOND` in `tools/walk/run.sh`.

## What was seen

`page.screenshot: Timeout 20000ms exceeded` after `fonts loaded`, in 3 of 10 runs of the walk on GitHub's runner and nowhere
else. The page is `/docs/self-hosting` (20,000 pixels tall at 1280, 40,000 at 375), with `/docs/guide` close behind.

## The cause

- **Chrome is not stuck.** The same tab gave a picture of its window in 0.3 s, and the whole page was still too slow in a
  new tab.
- **Such a picture is 3 s of work, one thread after another.** Chrome layers the page (1.6 s for this one's tables between
  code that scrolls), then its main process writes the PNG.
- **It did not get those 3 s.** Among the 27 areas of the first wave a thread had a sixth to a twelfth of a processor.

## To see it elsewhere

Have 45 busy loops beside it and `echo 0 > /proc/sys/kernel/sched_autogroup_enabled`. With that on, the kernel shares by
session, Playwright's Chrome has one of its own, and nothing is slow. `/proc/<pid>/task/<tid>/schedstat` says how long each
thread ran and how long it waited for a processor.
