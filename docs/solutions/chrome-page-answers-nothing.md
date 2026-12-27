# A page of Chrome answers nothing, and no process is busy

Solved for the one stack below (#1485): every Chrome that resizes pages here starts with
`--disable-main-frame-before-activation` (`web/dashboard/tests/chrome-args.ts`).

## What was seen

`page.setViewportSize` never came back, twice in CI, in "Slowest bars, busiest share and p50 → p95 ranges stay calm on
every width in light and dark" (`metrics.feature`), on GitHub's runner with Google Chrome 159.0.8154.58. The browser
answered, the page did not, and every process waited.

## The cause

Chrome waits for itself. Loading and resizing that page over and over on the runner met it 24 times in 44,231 loads,
each time with one and the same stack:

- `setViewportSize` has the page lay itself out at once: `WebFrameWidgetImpl::EnableDeviceEmulation`, ...,
  `VisualViewport::MainFrameDidChangeSize`, `cc::Layer::SetBounds`.
- `SetBounds` first waits for the frame the page handed over last (`Layer::WaitForProtectedSequenceCompletion`).
- That frame is not taken while the one before it is not shown yet (`SchedulerStateMachine::ShouldCommit`), and the
  thread that would show it, `Compositor`, is idle. What it waits for is not known.

A page hands a frame over before the last is shown only with "main frame before activation", which Chrome turns on where
there are four processors or more. With the switch there was no hang in 44,714 loads.

## Another stack, from addresses to names

When a page does not answer, `web/dashboard/tests/unanswered.ts` prints a line `threads:` for each place where threads of
the pages', the drawing and the browser's processes stand. The look at the live site (`web/site/tests/live.mjs`) prints
the same when Chrome gives no picture of a page. Idle threads share a few lines. Look for the renderer whose
main thread, called `chrome`, has a line of its own, then for its `Compositor`.

Google publishes the names of each version. Its server cannot be reached from the factory's machines, so do this in a
throwaway workflow on a branch of its own (`on: push` to that branch, `ubuntu-latest`), with the version the log gives
and the addresses of one line after `chrome+`. It takes 16 s a line:

```sh
v=159.0.8154.58
curl -sSfLO "https://edgedl.me.gvt1.com/chrome/linux/symbols/google-chrome-debug-info-linux64-$v.zip"
unzip -j "google-chrome-debug-info-linux64-$v.zip" debug-info/chrome.debug
addr2line -Cfse chrome.debug 0x3c2e172 0x3c2bfc5 0x4b6a41f | paste - -
```

The source is at `https://raw.githubusercontent.com/chromium/chromium/<version>/<path>`.
