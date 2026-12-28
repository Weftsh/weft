@browser
Feature: weft.sh tools: what each works out, for a person on its page and for an agent over its API
  Micro-tools (WEF-62–64) live under /tools. API-backed calculators call keyless /api/tools/*
  with source web-widget. The bill, compose, .env and cron tools have no API: what a visitor types into them never
  leaves the browser. Agents discover the APIs from /llms.txt.
  The badge is a static SVG.

  Scenario: The tools index lists every micro-tool and its API
    When a visitor opens "/tools"
    Then the page links to "/tools/vercel-calculator"
    And the page mentions "POST /api/tools/vercel-savings"
    And the page links to "/tools/paas-bill-calculator"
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
    And 4 tools have no API and say "In your browser alone"
    And the page says "the rest work in your browser alone"
    And its heading names two of the tools: "Size your server. Check your vercel.json."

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

  Scenario: The vercel.json check API refuses a file that a deploy refuses, in the deploy's words
    When an agent posts JSON to "/api/tools/vercel-json-check" with body:
      """
      { "vercel_json": { "crons": [{ "path": "/a", "schedule": "daily" }], "cleanUrls": true } }
      """
    Then the vercel.json check gives grade "F" for "crons", saying "`daily` is not a cron schedule"
    And it still lists "cleanUrls" as supported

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

  Scenario Outline: A tool's page keeps the answer to its newest question, however late an earlier one comes
    When a visitor opens "<page>" and asks for "<first>" and then for "<second>", and the first is answered last
    Then the page still shows the answer for "<second>", under "Updated."
    And all of that answer is as before the late one came, and what they copy or download is of "<second>"

    Examples:
      | page                     | first             | second                   |
      | /tools/vps-size          | 5 productions     | 20 productions           |
      | /tools/vercel-calculator | 5 seats           | 20 seats                 |
      | /tools/domain-check      | www.acme.io       | www.shop.example         |
      | /tools/domain-check      | www.acme.io       | #domain=www.shop.example |
      | /tools/nextjs-dockerfile | pnpm on Node 22   | yarn on Node 20          |
      | /tools/vercel-json-check | Redirects / crons | Unsupported Edge / KV    |

  Scenario Outline: A tool that answers as its form changes shows no answer to what the form no longer says
    When a visitor opens "<page>" and asks for "<first>" and then for "<second>", and the first is answered before the second is asked
    Then the page still shows the answer for "<opened>", under "Calculating…"
    And the page shows the answer for "<second>" once it has asked

    Examples:
      | page                                  | opened        | first         | second         |
      | /tools/vps-size?productions=2         | 2 productions | 5 productions | 20 productions |
      | /tools/vercel-calculator?team_seats=2 | 2 seats       | 5 seats       | 20 seats       |

  Scenario: The vercel.json checker keeps saying that its editor holds no valid JSON
    When a visitor presses "Redirects / crons", and then checks "{" before that is answered
    Then the checker says "Editor must hold valid JSON.", and still does once the answer to the preset has come

  Scenario: The domain-check API advises CNAME and CAA without looking up DNS
    When an agent posts JSON to "/api/tools/domain-check" with body:
      """
      { "domain": "www.shop.example.com" }
      """
    Then the domain check advises CNAME with CAA for letsencrypt and source "agent-api"

  Scenario: The domain check names the domain this control plane's own apps answer under
    When an agent posts JSON to "/api/tools/domain-check" with body:
      """
      { "domain": "www.shop.example.com" }
      """
    Then the domain check points "www.shop" at "<project>-<scope>.weft.localhost"
    When an agent posts JSON to "/api/tools/domain-check" with body:
      """
      { "domain": "shop.weft.localhost" }
      """
    Then the domain check refuses "shop.weft.localhost" as one of Weft's own domains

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

  Scenario: The domain checker says when a name can't be served over HTTPS
    When a visitor opens the domain checker with "www.shop.example" on a desktop
    Then the domain card says "www.shop.example can't be served over HTTPS." above its DNS record, and why at its end
    And the domain card says nothing of CAA records
    And the domain summary they copy says so too, with no CAA line
    And the page fits without scrolling sideways
    When they open the same domain checker URL on a phone
    Then the domain card says "www.shop.example can't be served over HTTPS." above its DNS record, and why at its end
    And the domain card says nothing of CAA records
    And the page fits without scrolling sideways

  Scenario: The domain checker's warning goes with the name it is for
    When a visitor opens the domain checker with "www.shop.example" on a desktop
    And they check "www.acme.io" on the same page
    Then the domain card warns of nothing and lists the CAA records for Let's Encrypt
    When they check "www.shop.example" on the same page
    Then the domain card says "www.shop.example can't be served over HTTPS." above its DNS record, and why at its end
    And the domain card says nothing of CAA records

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

  Scenario: A month of the same apps is priced on four sides, a database on each of them
    When a visitor prices 7 apps with "Postgres" and "Redis" on a desktop
    Then every side of the bill pays for "Postgres" and "Redis"
    And each side adds up to its total
    And the page says when the prices were read and links to "Railway, Render, Heroku, DigitalOcean"
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they open the same bill on a phone
    Then every side of the bill pays for "Postgres" and "Redis"
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: The bill says so where Weft is not the cheaper one
    When a visitor prices one small app with no database
    Then the bill says Weft costs more than "Heroku"

  Scenario: A compose file becomes projects, and what stays behind is said
    When a visitor pastes into the compose converter on a desktop:
      """
      services:
        shop:
          build: .
          command: gunicorn shop:app
          ports: ["8000:8000"]
          environment:
            PORT: 8000
            LOG_LEVEL: info
            DATABASE_URL: postgres://shop:hunter2@db:5432/shop
        db:
          image: postgres:16
      """
    Then the commands in one paste are:
      """
      weft projects create shop --repo owner/repo --dockerfile Dockerfile.shop &&
      weft env set shop LOG_LEVEL info &&
      weft env set shop DATABASE_URL &&
      weft deploy shop
      """
    And the file to commit starts the app with "gunicorn"
    And "db" stays where it is
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they paste the same file on a phone
    Then "db" stays where it is
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: What a visitor types into a tool that works in the browser alone goes nowhere
    When a visitor names the repository "acme/not-public" in the compose converter
    Then the page's address keeps "acme/not-public" in its fragment alone
    And no request carried "not-public"

  Scenario: Nothing typed into the compose converter is told to analytics
    When a visitor types into every field of "/tools/compose-to-weft":
      | field                                            | typed                                    | looked for |
      | Your GitHub repository                           | acme/unsaid                              | unsaid     |
      | A name to put before each project's              | unsaid                                   | unsaid     |
      | docker-compose.yml, at the top of the repository | services: {unsaid: {image: acme/unsaid}} | unsaid     |
    Then the page's address holds none of it outside its fragment
    And the page shows it only where analytics does not look

  Scenario: Nothing typed into the .env checker is told to analytics
    When a visitor types into every field of "/tools/env-linter":
      | field                | typed                                     | looked for |
      | .env                 | UNSAID=postgres://unsaid@localhost/unsaid | unsaid     |
      | Your project on Weft | unsaid                                    | unsaid     |
    Then the page's address holds none of it outside its fragment
    And the page shows it only where analytics does not look

  Scenario: Nothing typed into the cron reader is told to analytics
    When a visitor types into every field of "/tools/cron-healthcheck":
      | field                   | typed                  | looked for |
      | Schedule, in UTC        | 41 3 * * 2             | 41 3 * * 2 |
      | minute                  | 51-53                  | 51-53      |
      | hour                    | 13-17                  | 13-17      |
      | day of month            | 11-19                  | 11-19      |
      | month                   | 5-11                   | 5-11       |
      | day of week             | 2-4                    | 2-4        |
      | Path or command         | /unsaid                | unsaid     |
      | Address                 | https://unsaid.test/up | unsaid     |
      | Status it should answer | 417                    | 417        |
      | Seconds it may take     | 113                    | 113        |
    Then the page's address holds none of it outside its fragment
    And the page shows it only where analytics does not look

  Scenario: A paste far larger than any compose file is turned away before it is read
    When a visitor pastes 5 MB into the compose converter
    Then the compose converter says "compose files of up to 256 KB"

  Scenario: A .env file is checked line by line, and no value it holds is written on a command line
    When a visitor pastes into the .env checker on a desktop:
      """
      PORT=3000
      DATABASE_URL=postgres://shop:hunter2@localhost:5432/shop
      SESSION_SECRET=keyboard-cat
      LOG_LEVEL=info
      """
    Then the .env checker says "Left out" of "PORT"
    And the .env checker says "whatever machine the app runs on" of "DATABASE_URL"
    And the .env checker says "12 characters long" of "SESSION_SECRET"
    And its commands set "DATABASE_URL, SESSION_SECRET, LOG_LEVEL" and hold none of "PORT, hunter2, keyboard-cat"
    And neither the page's address nor any request holds "hunter2"
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they paste the same .env on a phone
    Then the .env checker says "Left out" of "PORT"
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: A cron schedule is read back in words, with its next runs and the file that keeps it
    When a visitor writes the schedule "30 6 * * 1-5" on a desktop
    Then the schedule reads "At 06:30, Monday to Friday."
    And its next 5 runs are at "06:30", from Monday to Friday
    And its platform.json calls "/api/nightly" on "30 6 * * 1-5"
    And the check asks "https://shop.example.com/health" for 200 within 5 seconds
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways
    When they write the schedule "*/4294967296 * * * *" there
    Then the schedule is refused, naming "4294967296"
    When they write the schedule "0 0 * * MON" there
    Then the schedule is refused, naming "MON"
    When they open the same schedule on a phone
    Then the schedule is refused, naming "MON"
    And every visible button uses Weft's button styles, not the browser default
    And the page fits without scrolling sideways

  Scenario: llms.txt documents every keyless tool for agents
    When an agent reads "/llms.txt"
    Then it documents "POST https://weft.sh/api/tools/vercel-savings"
    And it documents "POST https://weft.sh/api/tools/vercel-json-check"
    And it documents "POST https://weft.sh/api/tools/vps-size"
    And it documents "POST https://weft.sh/api/tools/domain-check"
    And it documents '"name": "www.shop", "value": "<project>-<scope>.weft.cx"'
    And it says the domain check's value ends in the control plane's "WEFT_PLATFORM_DOMAIN", "weft.cx" on the hosted Weft
    And it documents "POST https://weft.sh/api/tools/nextjs-dockerfile"
    And it says Weft is "$5/month" with "$3/month" for each extra server
    And it mentions "unsupported_paths" anonymized demand tracking
