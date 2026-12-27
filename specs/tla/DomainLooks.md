# `DomainLooks.tla`

## What it models

The last known verdict on a custom domain (decision 0098; `bins/control-plane/src/domain_verdicts.rs`): calls that read
where production is and ask later, looks on the side and looks a person waits for, each reading DNS at one moment and
ending at a later one or dying, while DNS changes, production moves, the domain is removed and added again, and a
verdict nobody asks for goes

## What `DomainLooks` claims

- `OwnAddress`: no call is answered with a verdict made against another address than the one it read.
- `OneLook`: no two looks on the side are under way at one domain and address.
- `GoneStaysGone`: nothing a look found that began before the domain was removed is kept after.
- `NeverBack`: once a look begun since the last change was kept, no older look brings back what was.
- `ComesRight` and `KeepsLooking`: once nothing changes any more, what is answered is and stays what DNS says.

`DomainLooksMC.must-fail-unordered.cfg` keeps whichever look ends last: a slow one that began before DNS changed ends
after a newer one, and the project shows a domain that no longer leads to it. `DomainLooksMC.must-fail-remembers.cfg`
keeps a look begun before the domain was removed. `DomainLooksMC.must-fail-leaks.cfg` still counts a look that died as
under way, and nobody looks again. `DomainLooksMC.must-fail-anyaddress.cfg` answers with a verdict on where production
was. Checked with two looks under way and two changes; it held with three looks too, in a minute. A call that read the
domain before it was removed may leave a verdict after: it shows nowhere, and goes in a day. Not modelled: the half
second a call with no verdict waits, which changes nothing that is kept, and other domains, which share only the lock.
