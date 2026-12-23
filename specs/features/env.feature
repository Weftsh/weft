Feature: Environment variables
  A project's configuration and secrets are environment variables, set with one command for production,
  previews or both. They are encrypted where the control plane keeps them, never shown in a listing, and
  given to the builds and apps of the environment they are for. Variables copy between projects on the same
  team without returning plaintext; Export encrypted .env emails ciphertext and returns only the one-time key
  (decision 0200). A deploy keeps the values it was built with, so a change deploys again what each environment
  it touches runs, at the same commit, and takes effect once that is built; `--no-redeploy` leaves it for the
  next deploy (decision 0109). Builds and apps also see the variables Vercel gives a deployment, where it is
  reached and what its commit says among them, and the project's own win (decisions 0138, 0139, 0141, and 0142
  for what GitHub says of a push); a framework's build sees them under the prefix its client code reads too
  (decision 0140).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: A variable is set, listed without its value, and pulled
    When I run `weft env set shop DATABASE_URL postgres://db.internal/shop`
    Then `weft env list shop` shows "DATABASE_URL" for "production, preview"
    And `weft env list shop` does not show "postgres://db.internal/shop"
    And `weft env pull shop` prints "DATABASE_URL=postgres://db.internal/shop"

  Scenario: Copy from another project previews overwrite flags without values
    Given I ran `weft projects create blog --repo acme/blog`
    And I ran `weft env set shop SHARED from-shop --environment production --no-redeploy`
    And I ran `weft env set blog SHARED blog-kept --environment production --no-redeploy`
    When I run `weft env copy-from blog --from shop --environment production --dry-run`
    Then it prints "Would copy from shop into blog (production)"
    And it prints "skipped (already set): SHARED"
    And it does not print "from-shop"
    And it does not print "blog-kept"
    When I run `weft env copy-from blog --from shop --environment production --overwrite --no-redeploy`
    Then it prints "overwritten: SHARED"
    And `weft env pull blog --environment production` prints "SHARED=from-shop"

  Scenario: An encrypted export waits until its address was confirmed 12 hours ago
    Given the control plane is running and sends mail
    And I ran `weft projects create shop --repo acme/shop`
    And I ran `weft env set shop API_KEY super-secret --no-redeploy`
    And ops@example.com confirmed Weft's alerts
    When 11 hours pass
    And I run `weft env export shop --environment production`
    Then the command fails with exit code 3 saying "o***@example.com can be used in 1 hour"
    And the command fails with exit code 3 saying "`weft env pull shop --environment production` reads the variables now"
    And ops@example.com was mailed nothing more
    When 1 hour passes
    And I run `weft env export shop --environment production`
    Then it prints "Emailed encrypted .env for shop (1 variable) to o***@example.com"
    And it does not print "super-secret"
    And ops@example.com was mailed once "Weft encrypted env: shop-production.env.enc"

  Scenario: Production and previews get their own values
    When I run `weft env set shop API_URL https://api.example.com --environment production`
    And I run `weft env set shop API_URL https://staging.example.com --environment preview`
    Then `weft env pull shop --environment production` prints "API_URL=https://api.example.com"
    And `weft env pull shop --environment preview` prints "API_URL=https://staging.example.com"

  Scenario: "both" names both environments, as the help of `weft env set` says
    When I run `weft env set shop BOTH_VAR x --environment both --no-redeploy`
    Then `weft env list shop` shows "BOTH_VAR" for "production, preview"
    When I run `weft env set shop ALL_VAR x --environment all --no-redeploy`
    Then `weft env list shop` shows "ALL_VAR" for "production, preview"
    When I run `weft env set shop DEFAULT_VAR x --no-redeploy`
    Then `weft env list shop` shows "DEFAULT_VAR" for "production, preview"
    When I run `weft env set shop STAGING_VAR x --environment staging --no-redeploy`
    Then the command fails with exit code 3 saying "`staging` is not an environment"

  Scenario: Names a shell would not accept, and the platform's own, are refused
    When I run `weft env set shop 9LIVES x`
    Then the command fails with exit code 3 saying "letters, digits and `_`"
    When I run `weft env set shop PORT 8080`
    Then the command fails with exit code 3 saying "Weft sets PORT"

  Scenario: A build sees the variables Vercel gives its builds, as the frameworks made for it expect
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "mkdir -p public && echo \"$VERCEL $CI $VERCEL_ENV $VERCEL_TARGET_ENV $VERCEL_GIT_PROVIDER $VERCEL_GIT_REPO_OWNER/$VERCEL_GIT_REPO_SLUG $VERCEL_GIT_COMMIT_REF\" > public/env.txt", "outputDirectory": "public" }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/env.txt" with "1 1 production production github acme/shop main"

  Scenario: A build sees where its deploy is reached and which deploy it is, as Vercel names them
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "mkdir -p public && echo \"$VERCEL_URL $VERCEL_BRANCH_URL $VERCEL_PROJECT_PRODUCTION_URL ${VERCEL_PROJECT_ID%%_*} ${VERCEL_DEPLOYMENT_ID%%_*}\" > public/env.txt", "outputDirectory": "public" }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/env.txt" with "main--shop.preview.test main--shop.preview.test shop.weft.test prj rev"

  Scenario: A framework's build sees them under the prefix its client code reads, as Vercel copies them
    Given the repository acme/shop has this vercel.json:
      """
      { "framework": "nextjs", "buildCommand": "mkdir -p public && echo \"$NEXT_PUBLIC_VERCEL_URL $NEXT_PUBLIC_VERCEL_ENV $TURBO_CI_VENDOR_ENV_KEY\" > public/env.txt", "outputDirectory": "public" }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/env.txt" with "main--shop.preview.test production NEXT_PUBLIC_VERCEL_"

  Scenario: A build and its running app are told what the commit says and who made it
    Given the repository acme/shop has this vercel.json:
      """
      { "buildCommand": "mkdir -p public && echo \"$VERCEL_GIT_COMMIT_MESSAGE, by $VERCEL_GIT_COMMIT_AUTHOR_NAME\" > public/env.txt", "outputDirectory": "public" }
      """
    And its newest commit is by "Ada Lovelace", saying "Fix the cart"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/env.txt" with "Fix the cart, by Ada Lovelace"

  Scenario: A running app is told who made the commit it runs
    Given the repository acme/shop is an app that answers with its VERCEL_GIT_COMMIT_AUTHOR_NAME variable
    And its newest commit is by "Ada Lovelace", saying "Fix the cart"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "Ada Lovelace at /"

  Scenario: A running app sees the variables Vercel gives it, with production at the project's own domain
    Given the repository acme/shop is an app that answers with its VERCEL_PROJECT_PRODUCTION_URL variable
    And a server is connected
    And I ran `weft domains add shop www.shop.example`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "www.shop.example at /"

  Scenario: A running app sees the env its vercel.json names, and its build sees build.env alone, as on Vercel
    Given the repository acme/shop is a Node server that answers with its GREETING and BUILT_WITH variables, with this vercel.json:
      """
      { "env": { "GREETING": "hello from vercel.json" }, "build": { "env": { "BUILT_WITH": "build.env" } } }
      """
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/hi" with "hello from vercel.json (unset) at /hi"
    And the router on that server answers "shop.weft.test/build.txt" with "(unset) build.env"

  Scenario: The project's own variable wins over the env its vercel.json names
    Given the repository acme/shop is a Node server that answers with its GREETING and VERCEL_ENV variables, with this vercel.json:
      """
      { "env": { "GREETING": "hello from vercel.json", "VERCEL_ENV": "staging" } }
      """
    And a server is connected
    And I ran `weft env set shop GREETING hello-from-the-project`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/hi" with "hello-from-the-project staging at /hi"

  Scenario: The control plane keeps only sealed values
    When I run `weft env set shop STRIPE_KEY sk_live_123`
    Then the stored value of STRIPE_KEY is not "sk_live_123"

  Scenario: An app reads its variables, and a change deploys it again so it takes effect
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft env set shop GREETING hello`
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "hello at /"
    When I run `weft env set shop GREETING bonjour`
    Then it prints "Deploying again so it takes effect:"
    And it prints "production: main at"
    When the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "bonjour at /"

  Scenario: A change made with --no-redeploy waits for the next deploy
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft env set shop GREETING hello`
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft env set shop GREETING bonjour --no-redeploy`
    Then it prints "It applies from the next deploy."
    When the server takes its next job
    Then the server had nothing to do
    And the router on that server answers "shop.weft.test/" with "hello at /"
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "bonjour at /"

  Scenario: Removing a variable deploys again what it was set for
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft env set shop GREETING hello`
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft env unset shop GREETING`
    Then it prints "Removed GREETING from shop."
    And it prints "Deploying again so it takes effect:"
    When the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "(unset) at /"

  Scenario: A change for previews deploys each preview again, and leaves production as it is
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy shop --branch feature/login`
    And the server took its next job
    When I run `weft env set shop GREETING hi --environment preview`
    Then it prints "preview: feature/login at"
    And it does not print "production:"

  Scenario: A deploy from a folder cannot be built again, and the change says so
    Given a server is connected
    And a folder holding an app whose message.txt says "hello from my laptop"
    When I run `weft deploy shop --folder .` in the folder
    And the server takes its next job
    And I run `weft env set shop GREETING hi`
    Then it prints "Production was deployed without a commit (from a folder, say), so it cannot be built again"
    And it does not print "Deploying again"
    When the server takes its next job
    Then the server had nothing to do

  Scenario: A dry run says what a change would deploy again, and deploys nothing
    Given the repository acme/shop is an app that answers with its GREETING variable
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft env set shop GREETING hi --dry-run`
    Then it prints "Would deploy again:"
    And it prints "production: main at"
    And it prints "Nothing was changed."
    When the server takes its next job
    Then the server had nothing to do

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
