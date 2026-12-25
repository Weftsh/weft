#!/usr/bin/env python3
"""Makes one page of the before and after pictures of a pull request, to look at and to publish.

  pictures.py FOLDER NUMBER COMMIT TITLE

Use it when a change has something to look at. Put the pictures in a folder of their own outside the repository, give it
that folder, the pull request's number, the commit they show and the pull request's title, and publish what it prints.

A picture is named screen__state__width__side.png, in small letters, digits and dashes:
  screen, state  what it shows, as in project-settings__empty
  width          1280 or 375
  side           before, after, or compare for something else to hold it against
Where before and after are the same file, the pair is left out and the page says so.
One publish takes 32 MiB a file and 64 MiB in all: of a very tall screen, picture only the part that changed.

It writes index.html and pictures.json into FOLDER. Its last line is the answer:
  made   the page is there. The line above lists the files to publish, as JSON: `as` is the name on the page, `path` the
         file
  error  there is no page to publish. What is wrong and how to put it right follow, and the exit code is 1

It needs no other file of the repository and no network.
"""

import argparse
import hashlib
import html
import json
import re
import sys
from pathlib import Path

NAME = re.compile(r"([a-z0-9-]+?)__([a-z0-9-]+?)__(1280|375)__(before|after|compare)\.png")
FORM = "screen__state__width__side.png"
WIDTHS = ("1280", "375")
SIDES = {"before": "Before", "after": "After", "compare": "To compare with"}
OURS = ("index.html", "pictures.json")
# What one publish takes, as the tool `publish_files` says.
MIB = 1024 * 1024
MOST_A_FILE, MOST_IN_ALL = 32 * MIB, 64 * MIB

PAGE = """<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Pictures #PR</title>
<meta name="claude:search" content="Before and after screenshots of one pull request, by screen, state and width. Click a picture to enlarge it and switch between before and after in place. A visual review page.">
<meta name="viewport" content="width=device-width"><style>
:root{color-scheme:light dark;--bg:light-dark(#fff,#111214);--ink:light-dark(#16181d,#eceef2);--dim:light-dark(#5b6170,#a2a9b8);--line:light-dark(#d9dce3,#33363e);--on:light-dark(#16181d,#eceef2);--off:light-dark(#fff,#111214)}
:root[data-theme=light]{color-scheme:light}:root[data-theme=dark]{color-scheme:dark}
*{box-sizing:border-box;min-width:0}html{scroll-padding-top:76px}body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.5 system-ui,sans-serif;overflow-x:clip}
header,main{padding:24px max(4vw,16px)}header{padding-bottom:8px}h1{font-size:32px;line-height:1.1;margin:0 0 8px;text-wrap:balance}h2{font-size:24px;margin:40px 0 0}h3{font-size:17px;margin:24px 0 4px}p{margin:0;color:var(--dim)}a{color:inherit}
nav{position:sticky;top:0;z-index:1;display:flex;gap:16px;align-items:center;overflow-x:auto;background:var(--bg);border-bottom:1px solid var(--line);padding:8px max(4vw,16px)}nav a{flex:none;padding:10px 0}
.seg{flex:none;display:flex;border:1px solid var(--line);border-radius:8px;overflow:hidden}.seg button{border:0;background:none;color:inherit;font:inherit;padding:0 14px;height:44px;cursor:pointer}.seg [aria-pressed=true]{background:var(--on);color:var(--off)}
.row{margin:8px 0 20px}.pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:16px}.w375 .pair{grid-template-columns:repeat(2,minmax(0,375px))}figure{margin:0}figcaption{font-weight:600;padding:4px 0}
figure button{display:block;width:100%;max-height:760px;overflow:hidden;padding:0;border:1px solid var(--line);border-radius:6px;background:none;cursor:zoom-in}img{display:block;max-width:100%;width:100%}
[data-w="1280"] .w375,[data-w="375"] .w1280{display:none}:focus-visible{outline:3px solid #2f6fed;outline-offset:2px}
dialog{width:100vw;height:100vh;max-width:none;max-height:none;border:0;padding:0;background:var(--bg);color:var(--ink)}dialog div:first-child{position:sticky;top:0;display:flex;gap:12px;align-items:center;flex-wrap:wrap;background:var(--bg);border-bottom:1px solid var(--line);padding:8px 16px}#big{width:auto;margin:16px auto}
@media(max-width:700px){.w1280 .pair{grid-template-columns:minmax(0,1fr)}}
</style></head><body><header><h1>TITLE</h1><p><a href="https://github.com/Weftsh/weft/pull/PR">Pull request #PR</a>, commit SHA. COUNT</p></header>
<nav><div class="seg" id="w"><button data-v="" aria-pressed="true">Both</button><button data-v="1280" aria-pressed="false">1280</button><button data-v="375" aria-pressed="false">375</button></div>NAV</nav><main>BODY</main>
<dialog id="dlg"><div><div class="seg" id="sides"></div><span id="what"></span><div class="seg" style="margin-left:auto"><button id="close">Close</button></div></div><img id="big" alt=""></dialog>
<script>{const $=i=>document.getElementById(i);
$('w').onclick=x=>{const b=x.target.closest('button');if(!b)return;document.body.dataset.w=b.dataset.v;for(const o of $('w').children)o.setAttribute('aria-pressed',o===b)};
let figs=[],at=0;const show=i=>{at=(i+figs.length)%figs.length;const m=figs[at].querySelector('img');$('big').src=m.src;$('big').alt=m.alt;$('what').textContent=m.alt;[...$('sides').children].forEach((b,n)=>b.setAttribute('aria-pressed',n===at))};
document.querySelector('main').onclick=x=>{const f=x.target.closest('figure');if(!f)return;figs=[...f.parentNode.children];$('sides').replaceChildren(...figs.map((g,n)=>{const b=document.createElement('button');b.textContent=g.querySelector('figcaption').textContent;b.onclick=()=>show(n);return b}));show(figs.indexOf(f));$('dlg').showModal()};
$('close').onclick=()=>$('dlg').close();$('dlg').onkeydown=x=>{if(x.key==='ArrowRight')show(at+1);if(x.key==='ArrowLeft')show(at-1)}}</script></body></html>"""


class Failed(Exception):
    """Why there is no answer but `error`."""


def folder_of(given):
    """The folder, if it is one the page may be written into."""
    folder = Path(given).resolve()
    if not folder.is_dir():
        raise Failed(f"{given} is not a folder: give the one the pictures are in")
    # A clone has a folder of this name, a worktree a file.
    checkout = next((at for at in (folder, *folder.parents) if (at / ".git").exists()), None)
    if checkout:
        raise Failed(
            f"{given} is in the git checkout {checkout}, where no picture may end up: move the pictures to a folder"
            " outside it, such as one `mktemp -d` makes, and give that one"
        )
    return folder


def pictures_in(folder):
    """The file of each picture, by screen, state, width and side."""
    found, bad = {}, []
    for name in sorted(file.name for file in folder.iterdir()):
        if named := NAME.fullmatch(name):
            screen, state, width, side = named.groups()
            found.setdefault(screen, {}).setdefault(state, {}).setdefault(width, {})[side] = name
        elif name not in OURS and not name.startswith("."):
            bad.append(name)
    if bad:
        raise Failed(
            f"not named {FORM}, with 1280 or 375 as the width and before, after or compare as the side: {', '.join(bad)}."
            " Rename or remove them, and run this again"
        )
    if not found:
        raise Failed(f"there are no pictures in {folder}: put them there, named {FORM}, and run this again")
    return found


def alike(folder, sides):
    """Whether there is a before and an after, and they are the same file."""
    if "before" not in sides or "after" not in sides:
        return False
    before, after = (hashlib.sha256((folder / sides[side]).read_bytes()).digest() for side in ("before", "after"))
    return before == after


def words(name):
    return html.escape(name.replace("-", " ").capitalize())


def figure(file, screen, state, width, side):
    what, side = f"{words(screen)}, {words(state)}, {width}", SIDES[side]
    return (
        f'<figure><figcaption>{side}</figcaption><button aria-label="Enlarge: {what}, {side}">'
        f'<img src="{file}" alt="{what} pixels, {side}" loading="lazy"></button></figure>'
    )


def sections(folder, found):
    """The links and the body of the page, the pictures on it, and the pairs that are left out."""
    nav, body, kept, same = "", "", [], []
    compares = {
        name: any("compare" in w for s in states.values() for w in s.values()) for name, states in found.items()
    }
    for screen in sorted(found, key=lambda name: (compares[name], name)):
        part = ""
        for state, widths in found[screen].items():
            rows = ""
            for width in WIDTHS:
                sides = widths.get(width, {})
                if alike(folder, sides):
                    same.append(f"{screen}, {state}, {width}")
                    continue
                shown = [side for side in SIDES if side in sides]
                if not shown:
                    continue
                kept += [
                    {"file": sides[side], "screen": screen, "state": state, "width": int(width), "side": side}
                    for side in shown
                ]
                figures = "".join(figure(sides[side], screen, state, width, side) for side in shown)
                rows += f'<div class="row w{width}"><p>{width} pixels</p><div class="pair">{figures}</div></div>'
            if rows:
                part += f"<h3>{words(state)}</h3>{rows}"
        if part:
            nav += f'<a href="#{screen}">{words(screen)}</a>'
            body += f'<section id="{screen}"><h2>{words(screen)}</h2>{part}</section>'
    if same:
        left_out = "".join(f"<li>{html.escape(pair)}</li>" for pair in same)
        body += f'<section id="same"><h2>Looks the same before and after</h2><ul>{left_out}</ul></section>'
    return nav, body, kept, same


def fill(parts):
    """The page with its parts filled in, all in one go: a title may hold the name of another part."""
    return re.sub(rf"\b({'|'.join(parts)})\b", lambda name: parts[name[0]], PAGE)


def many(count, what):
    return f"{count} {what}{'' if count == 1 else 's'}"


def mib(size):
    """The size in MiB, rounded up: a byte over a limit does not read as the limit."""
    return f"{-(-size * 10 // MIB) / 10} MiB"


def fits(sizes, page):
    """Refuses pictures that one publish does not take, by the size of each and of the page's own files."""
    total = page + sum(sizes.values())
    if total <= MOST_IN_ALL and max(sizes.values(), default=0) <= MOST_A_FILE:
        return
    largest = sorted(sizes, key=sizes.get, reverse=True)[:3]
    raise Failed(
        f"the pictures are too large to publish: {mib(total)} with the page, and one publish takes at most"
        f" {MOST_A_FILE // MIB} MiB a file and {MOST_IN_ALL // MIB} MiB in all. The largest:"
        f" {', '.join(f'{name} ({mib(sizes[name])})' for name in largest)}. Picture only the part that changed, with"
        " `clip` in Playwright's `screenshot`, the same part in both the before and the after, and run this again"
    )


def make(folder, number, commit, title):
    """Writes the page, and gives the lines to print."""
    if not re.fullmatch(r"[1-9][0-9]*", number):
        raise Failed(f"{number} is not the number of a pull request: give its digits alone, as in 344")
    if not re.fullmatch(r"[0-9a-f]{7,40}", commit):
        raise Failed(f"{commit} is not a commit: give what `git rev-parse HEAD` says where the pictures were taken")
    folder = folder_of(folder)
    nav, body, kept, same = sections(folder, pictures_in(folder))
    count = f"{len(kept)} pictures." + (" Click one to switch between before and after." if kept else "")
    parts = {"PR": number, "SHA": commit[:7], "COUNT": count, "NAV": nav, "TITLE": html.escape(title), "BODY": body}
    listed = {"pr": int(number), "commit": commit, "pictures": kept, "same": same}
    ours = {"index.html": fill(parts).encode(), "pictures.json": json.dumps(listed, indent=1).encode()}
    sizes = {one["file"]: (folder / one["file"]).stat().st_size for one in kept}
    page = sum(map(len, ours.values()))
    fits(sizes, page)
    for name, inside in ours.items():
        (folder / name).write_bytes(inside)
    files = [folder / name for name in (*ours, *sizes)]
    size = (page + sum(sizes.values())) // 1024
    done = (
        f"made {folder / 'index.html'} with {many(len(kept), 'picture')}; {many(len(same), 'pair')} left out, the same"
        f" before and after. Next: publish the {len(files)} files listed above ({size} KB), each under its `as`"
    )
    return [json.dumps([{"as": file.name, "path": str(file)} for file in files]), done]


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", metavar="FOLDER", help="where the pictures are, outside any git checkout")
    parser.add_argument("number", metavar="NUMBER", help="the pull request's number")
    parser.add_argument("commit", metavar="COMMIT", help="the commit the pictures show")
    parser.add_argument("title", metavar="TITLE", help="the pull request's title, in quotes")
    asked = parser.parse_args(args)
    try:
        print("\n".join(make(asked.folder, asked.number, asked.commit, asked.title)))
        return 0
    except Failed as why:
        print("error", why)
    except OSError as why:
        print(f"error {why}. See that this file can be read and written, and run this again")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
