# 62. A Next.js app

An in-memory control plane on :4790, an agent srv_nx running apps in containers with its data in `/tmp/wn`, and its
router on :8090. acme/shop is a Next.js 15.5 app made with `npm install next react react-dom` and nothing else: no
`vercel.json`, no Procfile. It has a home page with a `next/image`, an `/isr` page with `export const revalidate = 5`,
and a route handler at `/api/hello`; `package-lock.json` is committed and `node_modules` is not.

```sh
weft projects create shop --repo acme/shop; weft deploy shop; weft deployments logs shop <its id>
r(){ curl -s -H "Host: shop.weft.localhost" "http://127.0.0.1:8090$1" "${@:2}"; }  # weft-bare-host: own control plane (#1554)
r /; r /api/hello; r /isr; sleep 7; r /isr; sleep 2; r /isr
r '/_next/image?url=%2Fphoto.png&w=64&q=75' -H 'Accept: image/webp' -D -    # twice
weft projects update shop --freeze-production 1    # then wait, then r /isr
```

The build ran `npm install` and `next build` in its container and listed `/` and `/isr` as static (`/isr` revalidating
every 5 s) and `/api/hello` as dynamic; its container started 25 s after the deploy was made. Through the router, `/` was the page ("Next.js on
Weft", with `/_next/image` URLs in its `srcset`), `/_next/static/chunks/*.js` answered 200, and `/api/hello` answered
`{"hello":"world","from":"/api/hello"}`. `/isr` first said it was rendered at 12:04:48, the build's own render; the
requests 7 s and 9 s after it said 12:05:15 and 12:05:22: Next.js rendered the page again in its container and kept
it in the revision's `.next`, which the container may change.
`/_next/image` answered `image/webp`, 252 bytes, `x-nextjs-cache: MISS`, then `HIT`, from
`.next/cache/images` in the revision's folder. With production set to freeze after a minute, its container stopped
(CRIU cannot run here: "the agent lacks CAP_SYS_RESOURCE"), and the next request to `/isr` woke it in 0.86 s, a 200
with its page; `/api/hello` and `/` then answered in 51 and 6 ms. The build folder was 541 MB, 491 MB of it
`node_modules` and 48 MB Next.js's webpack cache. Last run 5 December 2026.

## Last run

- Date: 2026-12-05
- Flow: A Next.js app: the real Next.js 15.5 with no deploy config, built in a container and served through the router: a page, a route handler, an ISR page rendered again in its container, `/_next/image` answering WebP from its cache, then frozen after a minute idle and woken by the next request
- Result: Pass (decision 0075)
