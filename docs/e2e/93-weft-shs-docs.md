# 93. weft.sh's docs

```sh
pnpm --dir web/site build
PORT=4455 node web/site/tests/serve.mjs   # then Playwright's Chrome on /docs, /docs/guide and /docs/self-hosting
pnpm --dir web/site lighthouse
```

Each page at 1280 and 390 px scrolled sideways by 0 px and loaded nothing that failed. Then a reader's walk on a
phone, the pages served in two pieces as the Lighthouse gate serves them: the home page's Docs
went to /docs ("Docs", its quick start beside the guides), "The guide" to /docs/guide ("The Weft guide"), "Firewall
and rate limits" in its list of sections put that heading 24 px from the top, "self-hosting" in its first paragraph
went to /docs/self-hosting ("Self-hosting Weft"), and "quick start" there to /docs#quick-start with the Quick start
heading in view. /docs/self-hosting.md began "# Self-hosting Weft" and linked `/docs/guide.md`, `/docs#quick-start`
and `/docs/guide.md#on-every-push-with-a-comment-on-each-pull-request`; llms.txt listed both guides' Markdown before
the agent skill and the reference. Lighthouse as a phone: performance and accessibility 100 on /docs (LCP 776 ms),
/docs/guide (906 ms) and /docs/self-hosting (757 ms).
Last run 7 December 2026.

## Last run

- Date: 2026-12-07
- Flow: weft.sh's docs (decision 0104): the site built, /docs, /docs/guide and /docs/self-hosting in Chrome at 1280 and 390 px with nothing scrolling sideways and nothing failing to load; a reader's walk on a phone from the home page's Docs through the guide, a section from its list, self-hosting from its first paragraph and on to /docs#quick-start; each guide as Markdown with its links sent to the site, both listed in llms.txt; Lighthouse 100 on all three pages
- Result: Pass (decision 0104)
