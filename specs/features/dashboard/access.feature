@browser
Feature: The dashboard: who may open a project's previews
  A project's previews are open to its team's members until a member says otherwise. From the project's Access
  tab a member makes it private, with no public address, or public again, as `weft access private` does (decision
  0167); lets in a GitHub organisation, team or user, or stops letting them in, as `weft access allow` and
  `weft access deny` do; asks for sign-in on production too; makes a link that opens a branch's preview for
  someone without GitHub, as `weft share` does, and sees each link and revokes one alone, as `weft share-links`
  does (decisions 0019, 0020 and 0186); and refuses addresses, lets in only some,
  and holds each to a rate limit, as `weft firewall` does (decision 0056); and puts Cloudflare in front of its custom
  domains, as `weft firewall cloudflare` does (decision 0102). Each is one line that says how it stands,
  with the one thing to do about it beside it.

  Background:
    Given octocat is a member of the team

  Scenario: A new project's previews are open to its team's members, and production is public
    Given the team has a project "gate" from "acme/gate"
    When I open the access of "gate" signed in as "octocat"
    Then I see "Your team's members"
    And I see "Production is public."

  Scenario: A member lets a GitHub organisation in, and the API has it too
    Given the team has a project "gate-org" from "acme/gate"
    When I open the access of "gate-org" signed in as "octocat"
    And I let in "org:acme"
    Then I see "Everyone in the GitHub organisation acme"
    And the API lets "org:acme" into "gate-org"

  Scenario: Stopping someone asks for their name first, then takes them out of the policy at once
    Given the team has a project "gate-stop" that lets in "user:hubot"
    When I open the access of "gate-stop" signed in as "octocat"
    And I stop letting in "user:hubot"
    Then the page no longer lists "user:hubot"
    And the API does not let "user:hubot" into "gate-stop"

  Scenario: Someone a policy cannot name is refused, in the API's words
    Given the team has a project "gate-bad" from "acme/gate"
    When I open the access of "gate-bad" signed in as "octocat"
    And I let in "everyone"
    Then I see "is not someone a policy can name"
    And the refusal shows "everyone" as code, as the API wrote it between backticks

  Scenario: Asking for sign-in on production is left to a person, and can be undone
    Given the team has a project "gate-prod" from "acme/gate"
    When I open the access of "gate-prod" signed in as "octocat"
    Then the button "Ask for sign-in on production" is marked for a person to confirm
    When I press "Ask for sign-in on production"
    Then I see "Production asks for sign-in too, and lets in the same people."
    And the API says production of "gate-prod" asks for sign-in
    When I press "Make production public"
    Then I see "Production is public."

  Scenario: Making a project private is left to a person, names the address its networks reach, and can be undone
    Given the team has a project "gate-private" from "acme/gate"
    And "gate-private" has two ready deployments of "main"
    When I open the access of "gate-private" signed in as "octocat"
    Then I see "Public: visitors reach gate-private at its own address"
    And the button "Make private" is marked for a person to confirm
    When I press "Make private"
    Then I see "Private: visitors are answered 404, and only the projects in its networks reach it, at http://gate-private.internal. The rows below hold once it is public again."
    And the page shows "http://gate-private.internal" marked "Private", and links to no address
    And the API says "gate-private" is private
    When I press "Make public"
    Then I see "Public: visitors reach gate-private at its own address"
    And the API says "gate-private" is public

  Scenario: A project with a custom domain is not made private, and says why
    Given the team has a project "gate-domain" with the domain "gate-domain.example"
    When I open the access of "gate-domain" signed in as "octocat"
    And I press "Make private"
    Then I see "gate-domain answers on gate-domain.example: remove its custom domains first"
    And on a desktop, no word of "Public: visitors reach gate-domain at its own address" is split
    And the API says "gate-domain" is public

  Scenario: Share links are off until a member turns them on, a link lasts the days asked, and off stops them all
    Given the team has a project "gate-share" from "acme/gate"
    When I open the access of "gate-share" signed in as "octocat"
    Then I see "Off: nobody without GitHub can open its previews."
    When I press "Turn share links on"
    And I make a share link for "feature/login" lasting "3" days
    Then I see "Anyone with this link can open the preview for 3 days."
    And the link opens the preview of "feature/login" of "gate-share"
    When I press "Turn share links off"
    Then I see "Off: nobody without GitHub can open its previews."
    And the API does not let "share-links" into "gate-share"

  Scenario: A member sees each share link and revokes one alone, and the project's other links go on working
    Given the team has a project "gate-links" that lets in "share-links"
    And "gate-links" has a share link for "feature/cart"
    When I open the access of "gate-links" signed in as "octocat"
    Then I see "On: one link opens a preview for anyone who has it, until it runs out."
    When I make a share link for "feature/login" lasting "3" days
    Then the share link for "feature/login" says "made by octocat"
    And the share link for "feature/cart" says "made by the operator's token"
    And I see "On: 2 links open previews for anyone who has them, each until it runs out."
    When I revoke the share link for "feature/login", typing its id
    Then the share link for "feature/login" says "revoked by octocat"
    And the page no longer shows the link it made
    And I see "On: one link opens a preview for anyone who has it, until it runs out."
    And the API says the share link for "feature/login" of "gate-links" was revoked by "octocat", and not the one for "feature/cart"

  Scenario: A project with all the links it may have is told when it can make the next, with the time on one line
    Given the team has a project "gate-full" that lets in "share-links"
    And "gate-full" has all the share links it may have
    When I open the access of "gate-full" signed in as "octocat"
    And I make a share link for "feature/login" lasting "3" days
    Then the refusal says "the next can be made from" a time to the minute, on one line at every width of a phone
    And nothing scrolls sideways on a phone

  Scenario: A member blocks a range, lets one in, and takes a rule away again, and the API has each
    Given the team has a project "wall" from "acme/gate"
    When I open the access of "wall" signed in as "octocat"
    Then I see "Every address is let in."
    And the buttons that change the firewall are marked for a person to confirm
    When I block "203.0.113.0/24"
    Then I see "Every address but 203.0.113.0/24."
    When I let in "198.51.100.0/24" alone
    Then I see "Only 198.51.100.0/24, less 203.0.113.0/24."
    And the API's firewall of "wall" lets in "198.51.100.0/24"
    When I take away the rule for "198.51.100.0/24"
    Then I see "Every address but 203.0.113.0/24."

  Scenario: An address the firewall cannot read is refused, in the API's words
    Given the team has a project "wall-bad" from "acme/gate"
    When I open the access of "wall-bad" signed in as "octocat"
    And I block "203.0.113.7/33"
    Then I see "has a prefix longer than its address"
    And I see "Every address is let in."

  Scenario: A member holds each address to a rate limit, and turns it off
    Given the team has a project "wall-limit" from "acme/gate"
    When I open the access of "wall-limit" signed in as "octocat"
    Then I see "Off: an address may send as many requests as it likes."
    When I hold each address to "100" requests in "60" seconds
    Then I see "Each address may send 100 requests a minute."
    And the API's firewall of "wall-limit" holds each address to 100 requests in 60 seconds
    When I turn the rate limit off
    Then I see "Off: an address may send as many requests as it likes."

  Scenario: A member puts Cloudflare in front of the custom domains, and takes it away
    Given the team has a project "wall-cf" from "acme/gate"
    When I open the access of "wall-cf" signed in as "octocat"
    Then I see "Off: its custom domains answer every address."
    And the button "Put Cloudflare in front" is marked for a person to confirm
    When I press "Put Cloudflare in front"
    Then I see "In front of its custom domains: they answer Cloudflare alone, and Cloudflare is believed about who each visitor is."
    And the API says Cloudflare is in front of "wall-cf"
    When I press "Take Cloudflare away"
    Then I see "Off: its custom domains answer every address."

  Scenario: The Access tab has nothing axe finds wrong, and nothing scrolls sideways on a phone
    Given the team has a project "gate-look" that lets in "team:acme/design"
    And "gate-look" blocks "203.0.113.0/24" and lets in "198.51.100.0/24"
    When I open the access of "gate-look" signed in as "octocat"
    And I open the firewall's addresses and its rate limit
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Access" is in view
