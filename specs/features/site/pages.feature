@browser
Feature: weft.sh: what every page of the marketing site promises
  The marketing site (PRD, "Marketing site") says what Weft is to people, to search engines, to the places a link
  is shared and to coding agents, and pushes one action: Deploy with GitHub. These run in Chrome through Playwright
  against the built pages; the Rust runner leaves them alone.

  Scenario: Every page has its own title and description, short enough to show whole in a search
    Then no two pages share a title or a description
    And every title is at most 65 characters, and every description 70 to 160

  Scenario: Every page says what it is to search engines and to the places it is shared
    When a visitor opens each page
    Then each page carries its own title and description
    And each page is shared as a large card with the share picture

  Scenario: The share picture is there, at the size its tags say
    Then the share picture is a PNG of the width and height its tags say

  # A face that comes after the first paint is never swapped in, so one the browser finds late is one a first visit
  # is set without: the italic and the medium were, on every network.
  Scenario: A first visit is set in every face the site has
    Then each page asks for every font it names before its words need them

  Scenario: Every call to action sends its event
    When a visitor clicks each call to action on each page
    Then each click sent the call to action's event, saying which page and where on it

  Scenario: Every page's footer says where to report an app, and leads to the changelog and the roadmap
    When a visitor opens each page
    Then each page's footer links "Report abuse" to "/report"
    And each page's footer links the changelog and the roadmap, files the repository has
    And each page's footer links "Marketplace" to "/marketplace"
    And each page's footer links "Starter" to "/starter"

  # Nine links in one row had to be read one after another to find one.
  Scenario: Every page's footer has its links in short columns, each under a heading that says what is there
    When a visitor opens each page
    Then each page's footer has a navigation called "Footer" with these columns
      | Product   | Pricing, Marketplace, Starter, Move from Vercel |
      | Learn     | Docs, Tools, Server hygiene                     |
      | Open code | Source on GitHub, Changelog, Roadmap            |
    And each page's footer links "FSL licensed" to "https://github.com/weftsh/weft/blob/main/LICENSE.md"
    And each page's footer links "Privacy" to "/privacy"
    And each page's footer links "Terms" to "/terms"
    And each page's footer links "Support" to "/support"
    And each page's footer ends its links with "FSL licensed, Privacy, Terms, Support, Report abuse"

  Scenario: The name at the end of a page weaves itself once, when a visitor comes to it
    When a visitor opens "/"
    Then the name at its end is bare warp, and no screen reader reads it out
    When they come to the end of the page
    Then the name weaves itself, and then stands still
    And it does not weave again when they leave it and come back
    And its threads part under the pointer, and close when it leaves

  # A woven name must never come undone before somebody's eyes.
  Scenario Outline: The name at the end of a page is whole from the start for <who>
    When <who> opens "<path>"
    Then the name at its end is whole, and stays so when they come to it

    Examples:
      | who                                    | path     |
      | a visitor who asks for less motion     | /        |
      | a visitor whose browser runs no script | /        |
      | a visitor who sees it at once          | /no-page |

  Scenario: Every link to sign-in is a tracked call to action
    When a visitor opens each page
    Then every link on it to sign-in is a call to action that counts a sign-up

  # The privacy, terms and support pages sell nothing, so they have only the header's (#559, #2126).
  Scenario: The call to action says the same words everywhere, with no card needed beside it
    When a visitor opens each page
    Then every call to action to deploy says the same words, with the no-card line beside it but in the header

  # Axe reads every page twice: four more tools took it past a scenario's usual time on the runner (run 50938748833).
  @timeout:120000
  Scenario: Axe finds nothing wrong, on a desktop and on a phone
    When a visitor opens each page on a desktop and on a phone
    Then axe finds nothing wrong on any of them

  Scenario: Every page fits a phone without scrolling sideways
    When a visitor opens each page on a phone
    Then no page scrolls sideways

  Scenario: Without an analytics key, no page fetches anything from anywhere else
    When a visitor opens each page and waits for it to settle
    Then nothing was fetched from anywhere but the site

  # The words are the ones agreed in #559. That the numbers are the code's is `cargo xtask check`'s to hold.
  Scenario: The privacy page says what is kept, for how long and who else handles it
    When a visitor opens "/privacy"
    Then each of its parts can be linked to
      | in-short | In short                |
      | visit    | When you visit weft.sh  |
      | use      | When you use Weft       |
      | how-long | How long we keep it     |
      | who-else | Who else handles it     |
      | choices  | Your choices            |
    And each of these stands beside how long it is kept
      | Sign-in sessions                  |
      | App logs                          |
      | Build output                      |
      | Performance numbers               |
      | Outage history                    |
      | PostHog data                      |
      | Our own service's log lines there |
      | Everything else                   |
    And the page says "If you switch it on for one of your servers, we also send PostHog the log lines of Weft's own agent and router on that server, cleaned the same way."
    And the page says "Your apps' logs, build output, variables, request paths and visitors' addresses are not among them."
    And it says the day it was last updated
    And each address on it to write to opens a mail to it
    And it fits a phone of 320 pixels and one of 375, even with a longer line than any it has
    When an agent reads "/llms.txt"
    Then it links the privacy page

  # The words are the ones Lundin agreed to in #2126, and they bind who runs the hosted Weft: nobody else changes them.
  Scenario: The terms page says what somebody agrees to, and what the plan costs
    When a visitor opens "/terms"
    Then each of its parts can be linked to
      | in-short | In short                      |
      | account  | Your account                  |
      | servers  | Your servers and your apps    |
      | not-do   | What you may not do           |
      | paying   | Paying                        |
      | not-work | When something does not work  |
      | ending   | Ending                        |
      | changes  | Changes to these terms        |
      | law      | The law that applies          |
    And the page says "By using the hosted Weft you agree to them."
    And the page says "If you run Weft yourself, these terms do not cover that."
    And it says the day it was last updated
    And each address on it to write to opens a mail to it
    And each web address on it is a link to exactly that address
    And it fits a phone of 320 pixels and one of 375
    And what it says the plan costs is what "/pricing" says
    When an agent reads "/llms.txt"
    Then it links the site's page "/terms"

  Scenario: The support page says where to write, and what to send
    When a visitor opens "/support"
    Then each of its parts can be linked to
      | helps | What helps us help you |
      | first | Look here first        |
      | else  | Where else to write    |
    And the page says "Write to support@weft.sh. A person reads it."
    And the page says "Never send us a password, a key, a token or the value of a variable."
    And it says no day it was last updated
    And each address on it to write to opens a mail to it
    And each web address on it is a link to exactly that address
    And it fits a phone of 320 pixels and one of 375
    When an agent reads "/llms.txt"
    Then it links the site's page "/support"

  Scenario: An agent reads what Weft is from llms.txt, and every doc it links is served
    When an agent reads "/llms.txt"
    Then it starts by saying what Weft Deploy is
    And every doc it links is served, the reference with each command's MCP tool
    And platform.json's schema is served at its $id

  Scenario: The home page shows the price and answers the five objections
    When a visitor opens "/"
    Then the page says "$5/month hosted"
    And its questions answer SSH, Weft going away, DigitalOcean, Next.js and what you pay in total

  Scenario: The starter page names the apps, the packages and the commands
    When a visitor opens "/starter"
    Then the page names the three starter apps and seven packages
    And it links to the starter's repository only once anyone can open it
    And it promises no variable that Weft or its Marketplace sets
    And each variable it sets is for production, and it says what a preview gets
    And it fits a phone and a desktop without scrolling sideways

  Scenario: A command on a page is copied as a shell runs it
    # "$ git clone ..." pasted into a shell is "$: command not found". A command drawn as two paragraphs is copied with
    # an empty line in it: the shell sent the first half, then answered "-H: command not found" to the second.
    When a visitor opens "/starter"
    Then each block of its commands is copied as the commands themselves, a line each
    When a visitor opens "/tools"
    Then its sample call, copied into a shell, is one "curl" that posts the sample
    When a visitor opens "/server-hygiene"
    Then its terminal's command is copied as "weft servers list"
    And its report's command is copied on one line, as "weft --json servers list" and what reads it
    And no page draws a command's prompt anywhere but on such a block

  Scenario: No page ships placeholder copy still in brackets
    # The Pricing page shipped the mockups' "[Team price]", then "Email for pricing" with no address to write to.
    When a visitor opens each page and an agent reads the Markdown the site serves
    Then no page shows bracketed placeholder copy such as "[Team price]"
    And the Teams plan on "/pricing" says "No price yet"

  Scenario: Social proof stays out until there is real proof
    When a visitor opens "/"
    Then there is no section on who deploys with Weft

  Scenario: Where a visitor came from goes with them to sign-in
    Given a visitor's browser is in the time zone "America/New_York"
    And a visitor arrived from "https://x.com/weft/status/1" with "?utm_source=x&utm_campaign=launch"
    When they go on to "/pricing"
    Then every sign-up link carries their source "x", campaign "launch" and where they came from

  # PostHog never starts here, for want of a key: that it keeps nothing either is web/site/src/scripts/analytics.test.ts's.
  Scenario: Somebody who comes back later still signs in with where they first came from
    Given a visitor's browser is in the time zone "America/New_York"
    And a visitor arrived from "https://x.com/weft/status/1" with "?utm_source=x&utm_campaign=launch"
    When they come back in a new tab, to "/pricing"
    Then its sign-up links carry the source "x", the campaign "launch" and where they came from

  Scenario: A visitor from the EU is not remembered, and what an earlier visit left is gone
    Given a visitor's browser is in the time zone "America/New_York"
    And a visitor arrived from "https://x.com/weft/status/1" with "?utm_source=x&utm_campaign=launch"
    And PostHog left an ID in their browser
    When their browser is in the time zone "Europe/Berlin" and they go on to "/?utm_source=hn"
    Then its sign-up links carry the source "hn" alone
    And neither its storage nor its cookies hold a source or an ID of PostHog's
    When they come back in a new tab, to "/pricing"
    Then its sign-up links carry nothing of where they came from
    And neither its storage nor its cookies hold a source or an ID of PostHog's

  Scenario: A personal referral short link redirects to the landing page with the code
    # Production owns this in `.github/deploy/Caddyfile` (`redir * /?ref=… 302`); the local serve parses that file.
    # A bare `redir /?ref=…` returns empty 200 and must never pass as a redirect.
    When a visitor asks for "/r/smoke-check" without following redirects
    Then they are sent to "/?ref=smoke-check" with status 302

  Scenario: A flag's payload re-words the hero and every call to action
    Given the flags re-word the hero as "Your servers. Vercel's ease." and the call to action as "Start with GitHub"
    When a visitor opens "/"
    Then the hero says "Your servers. Vercel's ease."
    And every call to action to deploy says "Start with GitHub"

  Scenario: Weft is open code, and nothing calls it open source
    # Weft is source-available under FSL-1.1-ALv2: the code is open to read and anyone can self-host it. The site's
    # description, hero badge, a feature, two answers, llms.txt and the working guide called it "open source".
    When a visitor opens each page and an agent reads the Markdown the site serves
    Then nothing weft.sh says, in its pages, its meta tags or the Markdown it serves, calls Weft open source
    And no copy in the repository that weft.sh or its readers see calls Weft open source
    And the home page's description and badge, and llms.txt, call Weft open code

  Scenario: Server hygiene names the eight checks and the security boundary
    When a visitor opens "/server-hygiene"
    Then the page says "Eight checks, and the file behind each"
    And it lists each check with what it reads and what Weft says of it
    And the page says "disk 84% full"
    And the page says "You keep root"
    And the page says "What Weft does not claim"
    And the page says "0-day protection"
    And the page says "the report goes to the control plane on a call of its own"
    And its report of a server's hygiene is one the API could answer
    And its terminal prints the line "weft servers list" prints of that report
