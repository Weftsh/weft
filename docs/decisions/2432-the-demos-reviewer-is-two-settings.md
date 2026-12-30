# 2432: The demo's reviewer is an email and a password's digest in two settings

Date: 2026-12-30. Status: accepted. Issue #2432, of epic #2430. Beside 0013, 0219 and 2431.

## Question

A marketplace that lists Weft has somebody try it, and asks for an email and a password to sign in with. Weft has neither:
people sign in with GitHub. Where is this one password kept, and how is it checked?

## Decision

1. **Two settings, both or neither**: `WEFT_DEMO_REVIEWER_EMAIL`, and `WEFT_DEMO_REVIEWER_DIGEST`, the password's Argon2id
   digest. There is no table and no operation for them. There is one reviewer, whom the operator alone lets in, and a
   setting is where the operator's other secrets are. A table would have to be migrated, sealed and backed up for one row,
   and an operation would be a way to set a password over the network.
2. **A person is still their GitHub account** (0219). The reviewer is nobody's member and has no account, and what the
   password is for is the demo (2431), whose samples are made up. No team's sign-in takes a password.
3. **The digest, not the password.** Whoever reads the settings cannot sign in with what they read.
   `weft-control-plane digest-password` makes it, from standard input alone, as other programs can read a command's
   arguments. It takes 16 characters or more and 256 bytes or less.
4. **What is no Argon2id digest stops the start**, as does half of the pair. The error names the setting and never repeats
   the value, which may be the password itself, put there by mistake.
5. **A guess learns only "no".** The digest is checked whether or not the email is right, so both take as long. A password
   over 256 bytes is refused before anything is worked out.
6. **Guesses cannot take the control plane's memory.** Two are checked at once, off the async threads. A check keeps its
   turn until it ends, also when whoever asked is gone. Whoever waits two seconds for a turn is told to try again, which is
   not a "no". A digest says itself what checking it costs, so one that asks for over 64 MiB or 16 passes is refused at the
   start: at most 128 MiB is in use, and 38 MiB with a digest Weft made (19 MiB and 2 passes, as OWASP advises).
7. **The digest has a short id**, 16 characters of a SHA-256 over it. What the reviewer is given to stay signed in will name
   it, so a new digest ends all of it.

## What this leaves

- The page that asks for the two, and a limit on guesses by address, are issues of their own. Until then nothing asks.
- Each control plane on one database has two turns of its own.
