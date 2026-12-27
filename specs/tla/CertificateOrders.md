# `CertificateOrders.tla`

## What it models

When a router asks for the certificate of a name Weft publishes itself (decision 0210;
`crates/domain/src/certificate_orders.rs`, `crates/application/src/names.rs`, `bins/router/src/tls_status.rs`): the
names passes of two control planes bringing the provider to where the app runs and then the store's record to what they
found or wrote there, cut off anywhere, a control plane gone for good, the provider refusing the name or its name
servers answering later than its API; the app moved or removed meanwhile; the router going by the recorded word, and the
authority refusing each order made before DNS answers

## What was checked

**Yes**, every CI run that touches a spec: every state of `CertificateOrdersMC` (219,713 of them: one name, one router,
two control planes, one move, one fault), with liveness. Four naive versions must break: a router that goes by its own
lookup, 15 minutes after each later refusal, a word recorded before the provider has the name, and a pass that records
only what it changed

## What `CertificateOrders` claims

- `NeverFiveAnHour`: no five orders of the name are refused in any 60 minutes, both ends counted, the hourly one made
  just before the word came included. Let's Encrypt forgives a name five an hour.
- `OnlyWhatWasPublished`: no word says what no control plane ever published at the provider.
- `AsksAtOnce` (a property of every step): a router that has a word leading to it, and has not been refused, asks at its
  next look: time never moves on over it.
- `RecordComesTrue`: once the app stops moving, the store's record is what the provider has, and that is where the app
  runs, also when the control plane that published the name died before it recorded it.
- `CertificateComes`: the router of the server where the app comes to rest holds its certificate.

The word is the store's record of where a name is published, which the router's table carries. After a refusal the router
waits a minute, and 20 minutes after each later one in a row; with no word, or one that leads to another server, an
hour. In the model a step of time is 10 minutes, so an hour is 6 steps and a later wait 2, and the first wait is 1 step,
shorter than a later one as a minute is. `CertificateOrdersMC.must-fail-deaf.cfg` has the router go by its own lookup:
its resolver remembers "no such name" from before the name was made, and the order waits for the hour.
`CertificateOrdersMC.must-fail-quarter.cfg` waits 15 minutes after each later refusal: orders at 0, 1, 16, 31 and 46
minutes are five in an hour. `CertificateOrdersMC.must-fail-early.cfg` records the word before the provider has the
name, so it says what nobody published. In `CertificateOrdersMC.must-fail-unrecorded.cfg` only a pass that changed
something at the provider records: the control plane that made the name dies before it does, every later pass finds
nothing to change, and the name has no word for good.

The control plane is held to it by `crates/application/src/names_recorded_tests.rs` (a pass cut off, a name refused, two
control planes) and `bins/control-plane/src/names_rest_tests.rs` (their loops wake each other, and come to rest). The
router's waits are held to it in `crates/domain/src/certificate_orders_tests.rs`: over any order of words, passes and
refusals, a name is asked for at exactly the looks `Due` says, and never five times in an hour.

Not claimed, because it does not hold: that the word is never out of date. A pass that read before another control plane
wrote records what it knows, and the next pass puts it right. Not modelled: several servers that ask for one name, each
of which counts its own orders; wildcard certificates; renewals, which go by no word; a router started again, which
forgets its refusals; and a name with no word that the router's lookup finds here, which is asked for on the ladder of
decision 0018 as before.
