@browser
Feature: weft.sh tools: savings calculator, vercel.json checker, VPS sizing, domain check, Dockerfile, badge, Wave 2 helpers
  Micro-tools (WEF-62–64) live under /tools. API-backed calculators call keyless /api/tools/*
  with source web-widget. Wave 2 helpers run client-side. Agents discover the APIs from /llms.txt.
  The badge is a static SVG.

  Scenario: The tools index lists every micro-tool and its API
    When a visitor opens "/tools"
    Then the page links to "/tools/vercel-calculator"
    And the page mentions "POST /api/tools/vercel-savings"
    And the page links to "/tools/paas-bill-calculator"
    And the page mentions "client-side (no upload)"
    And the page links to "/tools/vercel-json-check"
    And the page mentions "POST /api/tools/vercel-json-check"
    And the page links to "/tools/compose-to-weft"
    And the page links to "/tools/env-linter"
    And the page links to "/tools/cron-healthcheck"
    And the page links to "/tools/vps-size"
    And the page mentions "POST /api/tools/vps-size"
    And the page links to "/tools/domain-check"
    And the page mentions "POST /api/tools/domain-check"
    And the page links to "/tools/nextjs-dockerfile"
    And the page mentions "POST /api/tools/nextjs-dockerfile"
    And the page links to "/tools/badge"
    And the page mentions "GET /badge.svg"

  Scenario: The calculator API returns a deterministic savings breakdown
    When an agent posts to "/api/tools/vercel-savings" with:
      | team_seats            | 3       |
      | monthly_bandwidth_gb  | 200     |
      | function_gb_hours     | 40      |
      | function_invocations  | 2000000 |
      | image_optimizations   | 8000    |
      | build_minutes         | 120     |
    Then the answer is JSON with Weft cheaper than Vercel and source "agent-api"

  Scenario: A bad calculator body is refused with schema hints
    When an agent posts to "/api/tools/vercel-savings" with:
      | team_seats | 0 |
    Then the answer is HTTP 400 with a schema hint for "team_seats"

  Scenario: The calculator restores URL state and exports a PNG receipt on desktop and phone
    When a visitor opens the Vercel calculator with seats 4 and bandwidth 1500 on a desktop
    Then the form shows seats 4 and bandwidth 1500
    And the comparison shows monthly savings
    And every visible button uses Weft's button styles, not the browser default
    And each breakdown line keeps at least 8px between its label and amount
    And the page fits without scrolling sideways
    And downloading the PNG receipt yields an image
    When they open the same calculator URL on a phone
    Then the form shows seats 4 and bandwidth 1500
    And every visible button uses Weft's button styles, not the browser default
    And each breakdown line keeps at least 8px between its label and amount
    And the page fits without scrolling sideways

  Scenario: The vercel.json check API returns supported, mapped, and unsupported keys
    When an agent posts JSON to "/api/tools/vercel-json-check" with body:
      """
      {
        "vercel_json": {
          "rewrites": [{ "source": "/(.*)", "destination": "/" }],
          "regions": ["iad1"],
          "kv": { "store": "sessions" }
        }
      }
      """
    Then the vercel.json check names supported "rewrites", mapped "regions", unsupported "kv", and source "agent-api"

  Scenario: A bad vercel.json check body is refused with schema hints
    When an agent posts JSON to "/api/tools/vercel-json-check" with body:
      """
      []
      """
    Then the answer is HTTP 400 with a schema hint for "vercel_json"

  Scenario: The vercel.json checker shows grades on desktop and phone
    When a visitor opens the vercel.json checker with preset "unsupported-edge-kv" on a desktop
    Then the compatibility card shows grade "C" or "D"
    And the unsupported list mentions "kv"
    And every visible button uses Weft's button styles, not the browser default
    And copying the shareable summary yields text with the grade
    When they open the same vercel.json checker URL on a phone
    Then the compatibility card shows grade "C" or "D"
    And every visible button uses Weft's button styles, not the browser default
    And each result note stacks its key above its explanation with a clear gap
    And no result note text extends past its list's right edge
    And the page fits without scrolling sideways

  Scenario: The VPS sizing API recommends a droplet and Weft cost
    When an agent posts JSON to "/api/tools/vps-size" with body:
      """
      {
        "framework": "next",
        "productions": 1,
        "previews": 2,
        "monthly_bandwidth_gb": 50,
        "database": "none"
      }
      """
    Then the VPS size answer recommends droplet "s-2vcpu-4gb" with total under 30 and source "agent-api"

  Scenario: A bad VPS size body is refused with schema hints
    When an agent posts JSON to "/api/tools/vps-size" with body:
      """
      { "framework": "next", "productions": 0 }
      """
    Then the answer is HTTP 400 with a schema hint for "productions"

  Scenario: The VPS sizing page shows a stack card on desktop and phone
    When a visitor opens the VPS sizing tool with 2 productions on a desktop
    Then the stack card shows a monthly total
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same VPS sizing URL on a phone
    Then the stack card shows a monthly total
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The domain-check API advises CNAME and CAA without looking up DNS
    When an agent posts JSON to "/api/tools/domain-check" with body:
      """
      { "domain": "www.shop.example.com" }
      """
    Then the domain check advises CNAME with CAA for letsencrypt and source "agent-api"

  Scenario: A bad domain-check body is refused with schema hints
    When an agent posts JSON to "/api/tools/domain-check" with body:
      """
      {}
      """
    Then the answer is HTTP 400 with a schema hint for "domain"

  Scenario: The domain checker shows records on desktop and phone
    When a visitor opens the domain checker with "www.acme.io" on a desktop
    Then the domain card shows a CNAME recommendation
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same domain checker URL on a phone
    Then the domain card shows a CNAME recommendation
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The Next.js Dockerfile API emits a standalone Dockerfile
    When an agent posts JSON to "/api/tools/nextjs-dockerfile" with body:
      """
      { "package_manager": "pnpm", "node_major": 22 }
      """
    Then the Dockerfile answer contains "node:22-alpine" and "standalone" with source "agent-api"

  Scenario: The Dockerfile generator page shows copy buttons on desktop and phone
    When a visitor opens the Next.js Dockerfile tool on a desktop
    Then the Dockerfile output is visible
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same Next.js Dockerfile URL on a phone
    Then the Dockerfile output is visible
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The badge page shows Markdown and HTML snippets
    When a visitor opens "/tools/badge" on a desktop
    Then the badge page shows the SVG and Markdown snippet
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The PaaS bill calculator compares providers on desktop and phone
    When a visitor opens the PaaS bill calculator on a desktop
    Then the PaaS comparison shows Railway Render Heroku and Weft totals
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same PaaS bill calculator URL on a phone
    Then the PaaS comparison shows Railway Render Heroku and Weft totals
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The compose converter emits weft commands on desktop and phone
    When a visitor opens the compose-to-Weft tool with preset "node-api" on a desktop
    Then the compose results show weft projects create and a data service note
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same compose-to-Weft URL on a phone
    Then the compose results show weft projects create and a data service note
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The env linter stays client-side and flags weak secrets
    When a visitor opens the env linter on a desktop
    Then the env linter shows a SESSION_SECRET error and weft env set commands
    And the page says nothing was uploaded
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same env linter URL on a phone
    Then the env linter shows a SESSION_SECRET error and weft env set commands
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The cron and healthcheck builder shows next runs and curl
    When a visitor opens the cron healthcheck tool on a desktop
    Then the cron summary and next runs are visible
    And the healthcheck curl snippet is visible
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same cron healthcheck URL on a phone
    Then the cron summary and next runs are visible
    And the healthcheck curl snippet is visible
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario Outline: What a visitor types into a browser-only tool stays out of what analytics is told
    When a visitor types "<typed>" into "<field>" on "<page>"
    Then the page's address holds "<typed>" in its fragment at most
    And everything on the page that shows "<typed>" is kept out of analytics

    Examples:
      | page                    | field            | typed                       |
      | /tools/compose-to-weft  | #compose-project | not-public-yet              |
      | /tools/compose-to-weft  | #compose-source  | not-public-yet: {}          |
      | /tools/env-linter       | #env-project     | not-public-yet              |
      | /tools/env-linter       | #env-source      | HIDDEN_KEY=not-public-yet   |
      | /tools/cron-healthcheck | #cron-expression | 7 4 * * 2                   |
      | /tools/cron-healthcheck | [name=host]      | https://not-public-yet.test |

  Scenario: A link to a browser-only tool opens what it names
    When a visitor types "not-public-yet" into "#compose-project" on "/tools/compose-to-weft"
    And another visitor opens the link to that page
    Then the page's "#compose-commands" says "weft projects create not-public-yet"
    When a visitor types "7 4 * * 2" into "#cron-expression" on "/tools/cron-healthcheck"
    And another visitor opens the link to that page
    Then the page's "#health-platform" says "7 4 * * 2"

  Scenario: llms.txt documents every keyless tool for agents
    When an agent reads "/llms.txt"
    Then it documents "POST https://weft.sh/api/tools/vercel-savings"
    And it documents "POST https://weft.sh/api/tools/vercel-json-check"
    And it documents "POST https://weft.sh/api/tools/vps-size"
    And it documents "POST https://weft.sh/api/tools/domain-check"
    And it documents "POST https://weft.sh/api/tools/nextjs-dockerfile"
    And it says Weft is "$5/month" with "$3/month" for each extra server
    And it mentions "unsupported_paths" anonymized demand tracking
