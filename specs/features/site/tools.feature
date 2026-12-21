@browser
Feature: weft.sh tools: savings calculator, vercel.json checker, and keyless JSON APIs
  The Vercel bill → Weft micro-tool (WEF-62) lives at /tools/vercel-calculator. The vercel.json
  compatibility checker (WEF-63) lives at /tools/vercel-json-check. Both call keyless /api/tools/*
  endpoints with source web-widget. Agents discover the APIs from /llms.txt.

  Scenario: The tools index lists the Vercel calculator and its API
    When a visitor opens "/tools"
    Then the page links to "/tools/vercel-calculator"
    And the page mentions "POST /api/tools/vercel-savings"

  Scenario: The tools index lists the vercel.json checker and its API
    When a visitor opens "/tools"
    Then the page links to "/tools/vercel-json-check"
    And the page mentions "POST /api/tools/vercel-json-check"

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

  Scenario: llms.txt documents the vercel-savings tool for agents
    When an agent reads "/llms.txt"
    Then it documents "POST https://weft.sh/api/tools/vercel-savings"
    And it says Weft is "$5/month" with "$3/month" for each extra server

  Scenario: llms.txt documents the vercel-json-check tool for agents
    When an agent reads "/llms.txt"
    Then it documents "POST https://weft.sh/api/tools/vercel-json-check"
    And it mentions "unsupported_paths" anonymized demand tracking
