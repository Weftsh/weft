@conformance
Feature: Repositories made for Vercel deploy on Weft with no edits
  Weft reads vercel.json as Vercel does, so a project made for Vercel moves with no changes (PRD, "Host config
  compatibility"). That is measured on public repositories that ship a vercel.json: each deployed with no edits, as
  production, on this tree built as a release and run as a server runs it. One that deployed before and does not now
  blocks a release; the target for general availability is 90 in 100.

  This is run by tools/conformance-test.sh, in the heavy suites (decision 0131), not with the other features: it
  builds hundreds of real projects, each with its own dependencies from the network.

  Scenario: The corpus deploys at least as well as it did last time
    Given Weft built as a release and running
    And the corpus: every folder holding a vercel.json in the repositories it names, at the commits they pin
    When each entry of the corpus is deployed with no edits, as production
    Then every entry that deployed last time deploys again
    And the pass rate is reported against the target of 90 in 100
