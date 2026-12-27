# A page of Chrome answers nothing, and no process is busy

Not solved: the cause is not known (#580, #1485). The log of the next one says where every thread stands.

## What was seen

`page.setViewportSize` never came back, twice, in "Slowest bars, busiest share and p50 → p95 ranges stay calm on every
width in light and dark" (`metrics.feature`), on GitHub's runner with Google Chrome 159.0.8154.58. The second time the
log said that the browser answered, the page did not, and every process waited: no endless loop in the page.

## What the log says now

`web/dashboard/tests/unanswered.ts` prints a line `threads:` for each place where threads of the page's, the drawing and
the browser's processes stand. Idle threads share a few lines. Look for the renderer whose main thread, called `chrome`,
has a line of its own, then for its `Compositor`, then for the `gpu-process`: each may wait for the next.

## From addresses to names

Google publishes the names of each version. Its server cannot be reached from the factory's machines, so do this in a
throwaway workflow on a branch of its own (`on: push` to that branch, `ubuntu-latest`), with the version the log gives
and the addresses of one line after `chrome+`. It takes 16 s a line:

```sh
v=159.0.8154.58
curl -sSfLO "https://edgedl.me.gvt1.com/chrome/linux/symbols/google-chrome-debug-info-linux64-$v.zip"
unzip -j "google-chrome-debug-info-linux64-$v.zip" debug-info/chrome.debug
addr2line -Cfse chrome.debug 0x3c2e172 0x3c2bfc5 0xadddda1 | paste - -
```

The source is at `https://raw.githubusercontent.com/chromium/chromium/<version>/<path>`. Of a page made to wait for a
request, this gave `blink::XMLHttpRequest::send`, `blink::URLLoader::LoadSynchronously`, `base::WaitableEvent::Wait`.
