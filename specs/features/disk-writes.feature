Feature: Writes to local disk
  Apps must be stateless: a file an app keeps on its server is lost when the app moves to another server or a new
  deploy replaces it, and its replicas on other servers never see it. The agent on each server measures what each app
  wrote to its own folder since its build was kept there, and every surface warns of it, saying where the files are
  and where they belong instead (decision 0082). Caches a runtime fills again by itself do not count.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: An app that keeps a file on its server is warned of, with where it keeps it
    Given the repository acme/shop is an app that writes "data/notes.txt" as it starts
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server takes its next turn
    And I run `weft deployments list shop`
    Then it prints "writes to its server's disk: 1 file, 5 bytes, in data/"
    And it prints "keep such files in a database or the team's bucket"

  Scenario: Coding agents read the same warning
    Given the repository acme/shop is an app that writes "uploads/a.png" and "db.sqlite3" as it starts
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server takes its next turn
    And I run `weft deployments list shop --json`
    Then its first deployment wrote 2 files to its server's disk, in "db.sqlite3" and "uploads/"

  Scenario: An app that writes nothing to its folder is not warned of
    Given the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server takes its next turn
    And I run `weft deployments list shop --json`
    Then its first deployment says nothing of its server's disk

  Scenario: Caches a runtime fills again by itself are not counted
    Given the repository acme/shop is an app that writes "node_modules/.cache/a.json" and "lib/__pycache__/b.pyc" as it starts
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When the server takes its next turn
    And I run `weft deployments list shop --json`
    Then its first deployment says nothing of its server's disk
