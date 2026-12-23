@browser
Feature: The dashboard: a project's custom domains
  A member adds and removes a project's custom domains from its page, as `weft domains add` and `weft domains
  remove` do, and each domain says, as the CLI does, the one DNS record to make for it (decision 0064) and where
  it stands as a visitor finds it, with what it waits for until it is live (decision 0098). Removing one takes
  production off it at once, so it asks for the domain to be typed, and a browser agent leaves it to a person
  (decision 0042).

  Background:
    Given octocat is a member of the team

  Scenario: A member adds a domain, is told the one DNS record to make for it, and the API has it too
    Given the team has a project "doms" from "acme/doms"
    And "doms" has two ready deployments of "main"
    When I open the domains of "doms" signed in as "octocat"
    And I add the domain "www.doms.example"
    Then I see the domain "www.doms.example"
    And I see "Make the record below at the DNS provider for doms.example"
    And "www.doms.example" says to make the record "A" "www" "203.0.113.20", as the API does for "doms"
    And "www.doms.example" has Copy buttons for the "A" "www" "203.0.113.20" record, and copying each says so
    And I see "Make the record below at the DNS provider for doms.example"
    And the API has the domain "www.doms.example" on "doms"

  Scenario: Before any domain is added, the Domains tab says where custom domains point, with Copy buttons
    Given the team has a project "doms-none" from "acme/doms"
    And "doms-none" has two ready deployments of "main"
    When I open the domains of "doms-none" signed in as "octocat"
    Then I see "No custom domains yet"
    And the domains to add say where custom domains point, with Copy buttons
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A domain with nothing to point at yet says when it will have a record
    Given the team has a project "doms-new" with the domain "doms-new.example"
    When I open the domains of "doms-new" signed in as "octocat"
    Then "doms-new.example" says "Once doms-new runs on a server, this says which DNS record to make."

  Scenario: Each domain says where it stands as a visitor finds it, and what it waits for
    Given DNS points "www.doms-moving.example.com" at "cname.vercel-dns.com"
    And the team has a project "doms-dns" with the domain "www.doms-moving.example.com"
    And the team has a project "doms-dns" with the domain "doms-dns.example"
    When I open the domains of "doms-dns" signed in as "octocat"
    Then "www.doms-moving.example.com" stands "Points elsewhere" and says "It points at Vercel (cname.vercel-dns.com): change it to the record shown."
    And "doms-dns.example" stands "Waiting for DNS" and says "No record for it yet: make the record shown."
    And "www.doms-moving.example.com" checks say DNS "It points at Vercel (cname.vercel-dns.com)" and HTTPS "once DNS points at production"
    And "doms-dns.example" checks say DNS "No record for it yet" and HTTPS "once DNS points at production"

  Scenario: A domain behind Cloudflare says so, and offers to put Cloudflare in front until it is
    Given DNS answers "www.doms-cf.example.com" with the address "104.21.48.1"
    And the team has a project "doms-cf" with the domain "www.doms-cf.example.com"
    When I open the domains of "doms-cf" signed in as "octocat"
    Then "www.doms-cf.example.com" stands "Through Cloudflare" and says "It resolves to Cloudflare, which Weft cannot see past"
    And I see "Cloudflare is not in front of doms-cf yet: its custom domains still answer every address, so Cloudflare's firewall and cache can be gone around."
    And the button "Put Cloudflare in front" is marked for a person to confirm
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I press "Put Cloudflare in front"
    Then the page no longer says "Cloudflare is not in front of doms-cf yet"
    And the API says Cloudflare is in front of "doms-cf"

  Scenario: What Cloudflare is not in front of stays readable beside a refusal to put it there
    Given DNS answers "www.doms-refused.example.com" with the address "104.21.48.1"
    And the team has a project "doms-refused" with the domain "www.doms-refused.example.com"
    And putting Cloudflare in front of "doms-refused" is refused: "too many requests from octocat: the API takes 1200 a minute from each person and agent token (decision 0184): try again in 1 second"
    When I open the domains of "doms-refused" signed in as "octocat"
    And I press "Put Cloudflare in front"
    Then I see "too many requests from octocat: the API takes 1200 a minute from each person and agent token"
    And from desktop to phone widths, no word of "Cloudflare is not in front of doms-refused yet" is split and nothing scrolls sideways

  Scenario: Removing a domain asks for it to be typed, and then it is gone
    Given the team has a project "doms-gone" with the domain "old.doms.example"
    When I open the domains of "doms-gone" signed in as "octocat"
    And I start removing "old.doms.example"
    Then removing stays shut until "old.doms.example" is typed
    When I type "old.doms.example" and remove it
    Then I see "No custom domains yet"
    And the API has no domain "old.doms.example" on "doms-gone"

  Scenario: A domain another project has is refused, and says where it is
    Given the team has a project "doms-first" with the domain "taken.doms.example"
    And the team has a project "doms-second" from "acme/doms"
    When I open the domains of "doms-second" signed in as "octocat"
    And I add the domain "taken.doms.example"
    Then I see "taken.doms.example already belongs to doms-first: remove it there first"

  Scenario: Something that is not a domain is refused, and says why
    Given the team has a project "doms-bad" from "acme/doms"
    When I open the domains of "doms-bad" signed in as "octocat"
    And I add the domain "not a domain"
    Then I see "is not a domain name such as www.example.com"
    And the refusal shows "not a domain" as code, as the API wrote it between backticks

  Scenario: Removing a domain waits for a person when a browser agent asks
    Given the team has a project "doms-agent" with the domain "agent.doms.example"
    When I open the domains of "doms-agent" signed in as "octocat"
    And I start removing "agent.doms.example"
    Then removing is marked for a person to confirm

  Scenario: The domains page reads well for everyone, on a desktop and on a phone
    Given the team has a project "doms-read" with the domain "a-rather-long-subdomain.of-a-long-domain.doms.example"
    And "doms-read" has two ready deployments of "main"
    And the team has a project "doms-read" with the domain "doms-read.example"
    When I open the domains of "doms-read" signed in as "octocat"
    Then "doms-read.example" says to make the record "A" "@" "203.0.113.20", as the API does for "doms-read"
    And "doms-read.example" checks say DNS "No record for it yet" and HTTPS "once DNS points at production"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I start removing "a-rather-long-subdomain.of-a-long-domain.doms.example"
    Then the dialog holds its words and its buttons, on a phone and on a desktop
