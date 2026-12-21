@browser
Feature: weft.sh tools: Vercel savings calculator and keyless JSON API
  The Vercel bill → Weft micro-tool (WEF-62) lives at /tools/vercel-calculator, calls
  POST /api/tools/vercel-savings with source web-widget, restores inputs from the URL, and can
  download a PNG receipt. Agents discover the same API from /llms.txt.

  Scenario: The tools index lists the Vercel calculator and its API
    When a visitor opens "/tools"
    Then the page links to "/tools/vercel-calculator"
    And the page mentions "POST /api/tools/vercel-savings"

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
    And downloading the PNG receipt yields an image
    When they open the same calculator URL on a phone
    Then the form shows seats 4 and bandwidth 1500
    And the page fits without scrolling sideways

  Scenario: llms.txt documents the vercel-savings tool for agents
    When an agent reads "/llms.txt"
    Then it documents "POST https://weft.sh/api/tools/vercel-savings"
    And it says Weft is "$5/month" with "$3/month" for each extra server
