Feature: Errors are tracked in PostHog, labeled by where they came from
  Where the operator set a PostHog key (decision 0028), the control plane's panics and its answers of 500 or more
  go to PostHog's error tracking as `$exception` events with `source: weft-backend`, and every other event it sends
  carries `source: weft-backend`, `product: weft` and `app: weft` too, as does every `$exception`, so Weft's events
  are told apart from other products' in the shared PostHog project. The dashboard's unhandled browser errors are posted, same
  origin, to `/v1/client-errors`, which forwards them as `$exception` with `source: weft-frontend` and
  `surface: dashboard`; the marketing site captures its own with `product: weft`, `source: weft-frontend` and `surface: site`.
  What is sent names the error and the route's pattern, never a request's body, headers or query string, and never
  a person's name or login. A self-hosted control plane with no key sends nothing.
  Each request has an id of its own. An answer of 500 or more writes one line in the control plane's own log, with that
  id and why it failed, whether there is a key or not; the `$exception` has the id, and never why.
  An operator who sets `WEFT_POSTHOG_LOGS=1` beside the key gets the control plane's own log lines in the same PostHog
  project (decisions 0252 and 0262), cleaned of what could be a value, an address or a key, so that why is found there too.
  Why a build failed on a server is often only in the lines of Weft's own agent there. A team that switches its server on
  has them sent on the same way (decision 0939): that the job failed and which, never what the build said.

  Scenario: From an error in PostHog to the line that says why
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the control plane sends its errors to PostHog
    And the database no longer answers for domains
    When a program asks for the domains of shop, calling its request "mine"
    Then the program is answered 503
    And the log has one line for it, which says why
    And PostHog has the error with the same request id, and not why
    And the request id is not "mine"

  Scenario: Without a PostHog key, the log says why all the same
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the database no longer answers for domains
    When a program asks for the domains of shop, calling its request "mine"
    Then the program is answered 503
    And the log has one line for it, which says why

  Scenario: An operator who has the log lines sent finds in PostHog why a request failed
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the control plane sends its errors to PostHog
    And the operator set WEFT_POSTHOG_LOGS to "1"
    And the database no longer answers for domains
    When a program asks for the domains of shop, calling its request "mine"
    Then the program is answered 503
    And PostHog has the error, and a log line with the same request id that says why

  Scenario: No log line goes to PostHog unless the operator says so
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the control plane sends its errors to PostHog
    And the operator set WEFT_POSTHOG_LOGS to "0"
    And the database no longer answers for domains
    When a program asks for the domains of shop, calling its request "mine"
    Then the program is answered 503
    And PostHog has the error, and no log line

  Scenario: A build that fails on a server that is switched on is found in PostHog by its job, without the build's words
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the control plane sends its own log lines to PostHog
    And the repository acme/shop builds with "echo 'Error: DATABASE_URL is not set' >&2; exit 1"
    And a server is connected
    When I run `weft deploy shop`
    And the server takes its next job, its agent sending its own lines where it is asked to
    And I run `weft servers weft-logs srv_1 on`
    And I run `weft deploy shop`
    And the server takes its next job, its agent sending its own lines where it is asked to
    Then the server reported "Error: DATABASE_URL is not set"
    And PostHog has one line of weft-agent, "failed", with the id of that last job, and nowhere "DATABASE_URL"

  Scenario: An app that stopped answering on a server that is switched on is found in PostHog by its project, without its host
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the control plane sends its own log lines to PostHog
    And the repository acme/shop is an app that answers "hello"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft servers weft-logs srv_1 on`
    And the server takes its next turn, its agent sending its own lines where it is asked to
    And the app's process on that server dies
    And a visitor opens "shop.weft.test/cart", the router handing its own lines to the agent
    Then PostHog has one line of weft-router, "an app did not answer", with shop's project and revision, and nowhere "weft.test"
