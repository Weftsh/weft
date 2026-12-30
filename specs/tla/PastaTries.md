# `PastaTries.tla`

## What it models

pasta asked again for a network (#2289; `crates/os/src/pasta.rs`, `crates/adapters/runc/src/network.rs`,
`crates/adapters/buildah/src/build.rs`). pasta listens on the app's port, starts a child that waits to run the command,
asks the kernel to tell it of each change to the server's neighbours, and then reads the neighbours over the same socket.
A change between those two ends it, and the kernel ends its child, which has the port too, a moment later. Meanwhile
whoever asked for the network sees that it ended and asks again

## What was checked

**Yes**, every CI run that touches a spec: every state of `PastaTriesMC` (32 of them: three changes, a pasta that crashes
after it made the network), with the network made in the end. Three naive versions must break: never asking again, asking
again at once, and asking again whatever pasta ended for

## What `PastaTries` claims

- `NeverRefused`: no pasta finds its port taken by what the one before it left.
- `RunsOnce`: the command, an app's network or a whole build, is never run twice.
- `MadeInTheEnd`: the network is made, however the changes fall.

`PastaTriesMC.must-fail.cfg` is Weft until #2289: one change at the wrong moment, and an app did not start.
`PastaTriesMC.must-fail-eager.cfg` asks again as soon as pasta ended, while its child may still have the port.
`PastaTriesMC.must-fail-whatever.cfg` asks again after a pasta that had made its network too: a build would run twice.

Taken as given, from pasta's source (`0.0~git20260120.386b5f5`): the child runs the command only once the neighbours were
read, and what pasta says of such a change it says of nothing after that. Not modelled: that asking stops after a few
seconds. A server whose neighbours change without a pause for that long gets the error pasta gave.
