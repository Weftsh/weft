# 1481: The mutants take the parts they need, three at a time

Date: 2026-12-27. Status: accepted. Changes 0114 (ten parts, set by hand) and 0243 (Sunday's run).

## Question

The mutation run was cut into ten parts when the domain had 3,583 mutants (decision 0114). On 27 December it had 6,725,
and nothing had compared the two again: nine parts were stopped by their limit of 75 minutes, one lost its runner to a
mutant that filled a list for ever, ten of the twenty runners were held for over an hour of the day's work, and the judge
read the unfinished parts as whole ones. How is the run cut, so that it still fits when the domain has grown again?

## Decision

- **The count decides the parts.** `cargo xtask mutants --plan` counts the mutants, in seconds, and `heavy.yml` makes as
  many parts as that takes at 400 each. A part takes every nth mutant, not a run of files, so no part gets all the slow
  ones.
- **A part has 120 minutes.** GitHub's runners differ: the 17 parts of run 52135942674 took 46 to 80 minutes for as
  many mutants each. The slowest must still end with a quarter of its limit to spare. More time costs nothing when a part
  ends by itself, and smaller parts would each build everything once more.
- **Three runners at most** (`max-parallel`), however late GitHub starts the run.
- **On Sunday the mutants are a run of their own.** `nightly.yml` starts two runs of `heavy.yml`. Each has its own
  `report`, so a red suite is told as on any other night, hours before the mutants are through.
- **Builds start from the one before** (`CARGO_INCREMENTAL=1`, set by xtask over the workflow's 0). A mutant changes one
  line. On a machine like the runner its build took 4.6 seconds instead of 21, and that is most of what a mutant costs.
- **A test may fill 512 MB** (`prlimit --data`, through Cargo's own setting for what starts a test, so the compilers have
  no ceiling). Four mutants at once with four tests each are 8 of the runner's 16 GB. The unmutated tests pass at 128. A
  mutant that asks for more has its test ended, and is caught.
- **The judge refuses a part that did not end.** cargo-mutants writes `end_time` only once it is through its list. A part
  that left nothing is refused as before, for every part the plan made.

Every mutant is still tried every Sunday, none is left out, and the floor stays at 70%.

## What it took

| | Before: run 52116809984 | After: run 52135942674 |
| --- | --- | --- |
| Mutants | 6,725, about half of them tried | 6,769, all tried |
| Parts | 10 at once, 9 stopped at 75 minutes, 1 lost its runner | 17, three at a time, all ended |
| The longest part | its limit | 80 minutes, of 120 now |
| Runner time | 11.8 hours, unfinished; about 25 for a whole run | 18.2 hours |
| Wall time | 1 hour 49 minutes, unfinished | 6 hours 28 minutes |
| Score | none | 90.3% |

The limit was still 100 minutes in the run after, and 7 of its parts had less than a quarter of that to spare.

## What is accepted

- The run takes hours of wall time, on Sunday, on three runners. More at once would be faster and make others wait.
- `all` by hand still runs the mutants beside the rest, and that run's report waits for them.
- Three is the most one run holds. A run by hand beside Sunday's holds three more.
- The time one mutant takes grows with the domain too, and 400 is set by hand. A part has room for that (a third of its
  limit on the slowest runner seen), and one that runs out of it is stopped, which is now red and named, never a score
  on half the mutants.

## Tested

`xtask/src/mutants_tests.rs`: a made-up count gives the parts it needs and never a fuller one, a full part ends with a
quarter of its limit to spare at the slowest pace seen, a stopped and a missing part are refused by name, all tests at
their ceiling fit on the runner, and a program that allocates for ever is ended.
`xtask/src/workflows_nightly_tests.rs`: Sunday's two runs, the three runners, and that every part the plan made is judged.
