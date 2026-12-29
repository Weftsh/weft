---
name: screen-pictures
description: Take before and after pictures of a screen of Weft's dashboard or website and put them on one page. Use when asked to "show me this screen before and after", "take screenshots", "what does it look like now?", "how does it look on a phone?" or "compare it with main", and when a change to web/dashboard, web/site or web/ui is to be shown to somebody. To try what a change does, use try-a-change.
---

# Before and after pictures of a screen

The pictures are for somebody who was not there: they show the screen as it was and as it is, with nothing else different
between the two.

## Take them

1. Make a folder outside the repository (`mktemp -d`) for the pictures, and another for your script and all else.
2. Read `tools/factory/pictures.py --help`: it says how a picture is named. List every screen and state before you take
   one. A screen's code shows its states: it may have more than one "empty".
3. Before is `main`, in a tree of its own (`tools/second-tree.sh`), and after is the change.
   - The dashboard: `tools/factory/stack.sh` starts the programs of the checkout you are in (read its `--help`, and run it
     in the background). Bring `main` up, take its pictures, then the change on the same data (`--keep-data`).
     Add yourself with `weft members add <login>`; the GitHub stand-in takes any login.
   - The website: build and serve `web/site` of each tree.
4. Take both sides with one Playwright script, so that the account, the data, the address and the size are the same. Wait
   for what the screen shows, not for a time, and move the mouse away first.

When the change alters the Deployments tab of a project, take the README's picture again too, with
`node tools/readme-picture.mjs`, and commit it with the change: `docs/working/commands.md` has the stack it needs.

## What to take

Each screen the change touches, **1280 and 375 pixels** wide, in each state it can be in:

- **empty**: nothing made yet, so take it on both sides before you make data
- **normal**: a few rows of data as a customer would have them
- **loading**: hold the answer of the API back (`page.route`) and take it before letting go
- **error**: the same call answered with a 500
- **long text**: the longest name, address and message it allows, one of them without a space

A state the screen does not have, or the change cannot reach, is left out, and you say so. At 375 nothing may be cut off,
overlap or scroll sideways: check `document.documentElement.scrollWidth` too, since a picture hides it.

## Show them

1. Look at every picture yourself first. One of a spinner, a sign-in page or the wrong account is taken again.
2. Make the page with `tools/factory/pictures.py`. Its last line says whether it is made, and the line above which files
   to publish. One publish takes 32 MiB a file and 64 MiB in all: of a very tall screen, picture the part that changed
   (`clip`), the same on both sides. The page is for a pull request: without one, show the pictures themselves.
3. Publish it where the person can open it, if you have a tool for that. If not, say where the folder is.
4. Say in a few lines what changed, what looks wrong at which width and state, and which states are missing and why.
