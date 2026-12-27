# `SecretKey.tla`

## What it models

Changing `WEFT_SECRET_KEY` while every app serves (decision 0176): control planes on one database restarted one by one
through three phases (accepting the new key beside the old, switched to sealing under it, the old key dropped), people
writing sealed values through any of them, a switched control plane's pass reading a value under the old key and writing
it back sealed under the new one a step later, and servers calling any control plane, a switched one handing each a key
under the new key

## What was checked

**Yes**, every CI run that touches a spec: every state of `SecretKeyMC` (3,833 of them: two control planes, two values,
one server, three writes), with liveness. Three shortcuts must break: switching a control plane while another holds the
old key alone, writing back without the compare-and-set, and dropping the old key once every control plane is switched
without asking what is left

## What `SecretKey` claims

- `EveryValueOpens`: in every phase of a rotation, every control plane opens every sealed value: none is ever sealed
  under a key some control plane does not hold.
- `EveryServerLetIn`: every control plane lets every server in, whichever key its key is signed under.
- `NoWriteLost`: sealing a value again never puts back what a person wrote over it meanwhile.
- `AllUnderTheNewKey`: once every control plane is switched, every value and every server's key comes to be under the
  new key.

A control plane is switched only once every control plane accepts the new key, and it alone seals values and hands
servers keys under it; the pass writes a value back by compare-and-set on the bytes it read; and the old key is dropped
only once the status says nothing is left under it. `SecretKeyMC.must-fail-eager.cfg` switches a control plane while
another still holds the old key alone: that one cannot open what the switched one sealed.
`SecretKeyMC.must-fail-blind.cfg` writes back whatever is there: a value a person wrote while the pass held it goes back
to what it was. `SecretKeyMC.must-fail-early.cfg` drops the old key once every control plane is switched, without asking
what is left: a value the pass has not reached opens nowhere. Not modelled: keys and grants signed for apps and routers,
which follow the same phases (a control plane checks under every key it holds and signs under its own), and the check a
control plane makes as it starts, which refuses to serve while any value is under a key it does not hold.
