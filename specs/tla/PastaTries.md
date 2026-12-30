# `PastaTries.tla`

## What it models

pasta asked again for a network (#2289; `crates/os/src/pasta.rs`, `crates/adapters/runc/src/network.rs`,
`crates/adapters/buildah/src/build.rs`). pasta asks the kernel to tell it of each change to the server's neighbours, and
then reads the neighbours over the same socket. A change between those two ends it before it had its child run the
command. Whoever asked for the network sees that it ended and asks again

## What was checked

**Yes**, every CI run that touches a spec: every state of `PastaTriesMC` (29 of them: three changes, a pasta that crashes
after it made the network), with the network made in the end. Two naive versions must break: never asking again, and
asking again whatever pasta ended for

## What `PastaTries` claims

- `RunsOnce`: the command, an app's network or a whole build, is never run twice.
- `MadeInTheEnd`: the network is made, however the changes fall.

`PastaTriesMC.must-fail.cfg` is Weft until #2289: one change at the wrong moment, and an app did not start.
`PastaTriesMC.must-fail-whatever.cfg` asks again after a pasta that had made its network too: a build would run twice.

Taken as given, from pasta's source (`0.0~git20260120.386b5f5`) and seen with `strace` on that release: the child runs
the command only once the neighbours were read, and what pasta says of such a change it says of nothing after that. The
child never has the app's port, so the next pasta need not wait for it to end: pasta starts it before it listens on the
port, and shares no files with it (killed there, it left its child running and the port free). Not modelled: that asking
stops after a few seconds. A server whose neighbours change without a pause for that long gets the error pasta gave.
