Feature: Environment variables
  A project's configuration and secrets are environment variables, set with one command for production,
  previews or both. They are encrypted where the control plane keeps them, never shown in a listing, and
  given to the builds and apps of the environment they are for. A change takes effect with the next deploy.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A variable is set, listed without its value, and pulled
    When I run `weft env set shop DATABASE_URL postgres://db.internal/shop`
    Then `weft env list shop` shows "DATABASE_URL" for "production, preview"
    And `weft env list shop` does not show "postgres://db.internal/shop"
    And `weft env pull shop` prints "DATABASE_URL=postgres://db.internal/shop"

  Scenario: Production and previews get their own values
    When I run `weft env set shop API_URL https://api.example.com --environment production`
    And I run `weft env set shop API_URL https://staging.example.com --environment preview`
    Then `weft env pull shop --environment production` prints "API_URL=https://api.example.com"
    And `weft env pull shop --environment preview` prints "API_URL=https://staging.example.com"

  Scenario: Names a shell would not accept, and the platform's own, are refused
    When I run `weft env set shop 9LIVES x`
    Then the command fails with exit code 3 saying "letters, digits and `_`"
    When I run `weft env set shop PORT 8080`
    Then the command fails with exit code 3 saying "Weft sets PORT"

  Scenario: The control plane keeps only sealed values
    When I run `weft env set shop STRIPE_KEY sk_live_123`
    Then the stored value of STRIPE_KEY is not "sk_live_123"

  Scenario: An app reads its variables, and a change takes effect with the next deploy
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft env set shop GREETING hello`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "hello at /"
    When I run `weft env set shop GREETING bonjour`
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "bonjour at /"

  Scenario: A dry run says what a change would do, and changes nothing
    Given I ran `weft env set shop API_URL https://api.example.com --environment production`
    When I run `weft env set shop API_URL https://staging.example.com --dry-run`
    Then the command succeeds
    And it prints "Would set API_URL for production (replacing its value) and preview."
    And `weft env pull shop --environment production` prints "API_URL=https://api.example.com"
    When I run `weft env unset shop API_URL --dry-run`
    Then it prints "Would remove API_URL from every environment."
    And `weft env list shop` shows "API_URL" for "production"
    When I run `weft env unset shop MISSING --dry-run`
    Then it prints "MISSING is not set: nothing would change."
