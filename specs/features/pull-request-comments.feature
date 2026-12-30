Feature: A pull request says where its preview is
  Every open pull request of a connected repository gets one comment from Weft with its branch's preview URL
  and how its build stands. The comment is edited as builds start and finish, never added again, and a
  repository that builds several projects gets one for each (decision 0032).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A push to a branch with an open pull request comments its preview's link
    Given pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then pull request #7 has one comment from Weft saying "https://feature-login--shop.preview.test"
    And pull request #7 has one comment from Weft saying "| Building |"

  Scenario: The comment follows the build, and stays one comment
    Given the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"
    And a server is connected
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And the server takes its next job
    Then pull request #7 has one comment from Weft saying "| Ready |"

  Scenario: A pull request opened after the push gets the comment too
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    And pull request #8 from "feature/login" is opened on acme/shop
    Then pull request #8 has one comment from Weft saying "https://feature-login--shop.preview.test"

  Scenario: A pull request from a fork gets no comment
    When pull request #9 from a fork's "feature/login" is opened on acme/shop
    Then pull request #9 has no comment from Weft

  Scenario: A private project's pull request names the address its networks reach, and no public one
    Given I ran `weft access private shop on`
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" to acme/shop
    Then pull request #7 has one comment from Weft saying "| Building | Private: `http://shop.internal` |"
    And pull request #7 has one comment from Weft saying "shop is private: it has no public address"
    And pull request #7's comment from Weft does not say "https://feature-login--shop.preview.test"

  Scenario: A preview that was only ever skipped has no address in the comment, until a push builds
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "true", "ignoreCommand": "echo \"$VERCEL_GIT_COMMIT_MESSAGE\" | grep -qF '[skip deploy]'" }
      """
    And a server is connected
    And pull request #7 from "feature/login" is open on acme/shop
    When GitHub delivers a push of "feature/login" at commit "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d" by "Ada Lovelace" saying "Fix a typo [skip deploy]" to acme/shop
    And the server takes its next job
    Then pull request #7 has one comment from Weft saying "exited 0: vercel.json's ignoreCommand skips this deploy"
    And pull request #7 has one comment from Weft saying "There is no preview: the newest push was skipped"
    And pull request #7's comment from Weft does not say "https://feature-login--shop.preview.test"
    When GitHub delivers a push of "feature/login" at commit "2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e" by "Ada Lovelace" saying "Fix the cart" to acme/shop
    And the server takes its next job
    Then pull request #7 has one comment from Weft saying "| Ready | https://feature-login--shop.preview.test |"
    When GitHub delivers a push of "feature/login" at commit "3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f" by "Ada Lovelace" saying "Fix a word [skip deploy]" to acme/shop
    And the server takes its next job
    Then pull request #7 has one comment from Weft saying "The newest push was skipped, so the preview is the one from before"
    And pull request #7 has one comment from Weft saying "https://feature-login--shop.preview.test"
