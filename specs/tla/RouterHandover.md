# `RouterHandover.tla`

## What it models

A server's router moving to a new release (decision 0115; `bins/router/src/handover.rs`): the old router starting the
new one when the release changes, the new one taking the listening sockets from it, serving and saying so, the old one
then stopping, answering what it took, writing its last load report and going, and the new one carrying its counts on
from that report; a new router that dies before it serves, and the old one carrying on; visitors connecting at any
moment, waiting in the sockets' queue while any router holds them and refused when none does

## What was checked

**Yes**, every CI run that touches a spec: every state of `RouterHandoverMC` (1,424 of them: three connections), with
every visitor answered and one router taking connections in the end. Three naive versions must break: systemd's restart
(the old router gone before the new one binds), an old router that stops as soon as it has handed the sockets over, and
a new router that reports as soon as it serves
