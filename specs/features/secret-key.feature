Feature: The control plane's secret key changes without losing a value or a server
  The secret key seals every value the control plane keeps and signs the key each server calls in with. Its operator
  changes it in three restarts of every control plane (decision 0176): the next key accepted beside it
  (`WEFT_SECRET_KEY_NEXT`), then the new key in its place with the old one before it (`WEFT_SECRET_KEY_BEFORE`), then
  the old one removed. `weft secret-key status` says where the change stands, and when the old key may go.

  Scenario: A control plane that keeps nothing past its own life has no key to change
    Given the control plane is running
    When I run `weft secret-key status`
    Then the command succeeds
    And it prints "keeps nothing past its own life"

  Scenario: A control plane accepting the next key still seals under its own, and says to switch next
    Given the control plane keeps its values under the secret key "old"
    When it starts again with the secret key "old" and the next key "new" beside it
    And I run `weft secret-key status`
    Then it prints "Accepting the next key"
    And it prints "switch every control plane to it"

  Scenario: A switched control plane says what is still under the key before, until it has sealed everything again
    Given the control plane keeps its values under the secret key "old"
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft env set shop GREETING hello`
    And server srv_kept has called in with the key it was given
    When it starts again with the secret key "new" and the key "old" before it
    And I run `weft secret-key status`
    Then it prints "2 variables"
    And it prints "srv_kept"
    And it prints "leave WEFT_SECRET_KEY_BEFORE set"
    When the control plane seals again what is under the key before
    And server srv_kept calls in again
    And I run `weft secret-key status`
    Then it prints "Nothing is left under the key before"
    And it prints "remove WEFT_SECRET_KEY_BEFORE"

  Scenario: Only the control plane's operator may see where a change of its secret key stands
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And I made an agent token "claude" with `weft tokens create --name claude --project shop`
    When the agent runs `weft secret-key status`
    Then the command fails with exit code 4
    And it says "only the control plane's operator"
