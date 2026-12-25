@browser
Feature: The dashboard: a team's members, tokens and activity
  A team is one customer, a person or an organisation, with its own servers and projects. On the Team page a member
  adds people by GitHub login, once GitHub confirms who asks, and removes them, as `weft members` does; gets the command that makes a token for an agent
  that reaches one project, since a browser is refused making one, and lists and revokes tokens, as `weft tokens` does;
  and reads who changed what, newest first, as `weft activity` does.

  Background:
    Given octocat is a member of the team

  Scenario: A member adds someone by GitHub login once GitHub confirms who asks, and the API has them
    When I open the team's members signed in as "octocat"
    And I add "monalisa" to the team
    Then the API does not list "monalisa" as a member
    When I choose "octocat" at GitHub, which asks which account I am
    Then I see "Added monalisa: they can sign in with GitHub, use the API and open previews."
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I go back to my team
    Then the members list has "monalisa"
    And the API lists "monalisa" as a member

  Scenario: Somebody else at GitHub adds nobody, though the browser is signed in as a member
    When I open the team's members signed in as "octocat"
    And I add "not-by-hubot" to the team
    And I choose "hubot" at GitHub, which asks which account I am
    Then I see "octocat asked, and GitHub says that you are hubot."
    When I go back to my team
    Then the members list has "octocat"
    And the API does not list "not-by-hubot" as a member

  Scenario: Removing a member asks for their login to be typed, and then the API has them no more
    Given "hubot-leaves" is a member of the team
    When I open the team's members signed in as "octocat"
    And I start removing "hubot-leaves"
    Then removing stays shut until "hubot-leaves" is typed
    And removing is marked for a person to confirm
    When I type "hubot-leaves" and remove it
    Then I see "Removed hubot-leaves: their tokens and sessions stop working now."
    And the API does not list "hubot-leaves" as a member

  Scenario: The page writes the command that makes a token for an agent, and lists the token once it is run
    Given the team has a project "agentic" from "acme/agentic"
    When I open the team's tokens signed in as "octocat"
    And I ask for a token "claude" for "agentic"
    And I ask for it to last 7 days
    Then the page writes the command "weft tokens create --name claude --project agentic --days 7"
    And I see "Run this where you ran weft login. The token is shown there, once."
    And the page has no button that makes a token
    When I run the command the page wrote with a token of my own
    Then the token it made is taken by the API as "claude"
    And the open page lists "claude" reaching "previews of agentic, for 7 more days"
    When I reload the page
    Then the tokens list has "claude" reaching "previews of agentic, for 7 more days"
    And the page does not show the token it made

  Scenario: A tokens list slow to come is shown when it does, however often the page reads it again
    Given the team has a token "slow-bot" for the project "agentic-slow"
    And the tokens list takes longer to come than the page waits before it reads it again
    When I open the team's tokens signed in as "octocat", and the first list asked for comes
    Then the tokens list has "slow-bot" reaching "previews of agentic-slow"
    And the page asks for the tokens list again

  Scenario: The command says only what is not the default, and reaches production only when asked
    Given the team has a project "agentic-prod" from "acme/agentic-prod"
    When I open the team's tokens signed in as "octocat"
    And I ask for a token "release" for "agentic-prod"
    Then the page writes the command "weft tokens create --name release --project agentic-prod"
    When I ask for production too
    Then the page writes the command "weft tokens create --name release --project agentic-prod --reach production"
    When I run the command the page wrote with a token of my own
    And I reload the page
    Then the tokens list has "release" reaching "agentic-prod, production included, for 30 more days"

  Scenario: A token's project is picked from the team's own projects
    Given the team has a project "agentic-pick" from "acme/agentic-pick"
    When I open the team's tokens signed in as "octocat"
    Then the token's project is picked from a list that has "agentic-pick"
    And the list has no project the team does not have

  Scenario: A token for longer than a year is refused, and says why
    Given the team has a project "agentic" from "acme/agentic"
    When I open the team's tokens signed in as "octocat"
    And I ask for a token "claude" for "agentic"
    And I ask for it to last 400 days
    Then I see "a token works for 1 to 365 days, not 400"
    And the page writes no command
    When I try to close "Advanced"
    Then I see "a token works for 1 to 365 days, not 400"
    When I ask for it to last 7 days
    Then the page writes the command "weft tokens create --name claude --project agentic --days 7"
    When I try to close "Advanced"
    Then I do not see the token's days

  Scenario: A name no token may have is refused, and says what one may hold
    Given the team has a project "agentic" from "acme/agentic"
    When I open the team's tokens signed in as "octocat"
    And I name the token "claude"
    Then the page writes no command
    When I ask for a token "two words" for "agentic"
    Then I see "is not a token name: 1 to 40 letters, digits"
    And the page writes no command

  Scenario: Revoking a token asks for its id to be typed, and then the API refuses it
    Given the team has a token "ci-bot" for the project "agentic-ci"
    When I open the team's tokens signed in as "octocat"
    And I start revoking the token "ci-bot"
    Then revoking stays shut until its id is typed
    When I type its id and revoke it
    Then I see "it stops on its next request"
    And the API refuses the token "ci-bot"

  Scenario: The activity log says who changed what, newest first
    When I open the team's members signed in as "octocat"
    And I add "logged-one" to the team
    And I choose "octocat" at GitHub, which asks which account I am
    And I go back to my team
    And I open the team's activity
    Then the newest change in the activity log reads "octocat added a member"
    And no letter of it is drawn as another sign, so an id in it can be read off and typed

  Scenario: A request the API refused is in the activity log, marked refused, with why
    Given the team has a token "eager-bot" for the project "agentic-eager"
    And the token "eager-bot" tries to roll its project back
    When I open the team's activity signed in as "octocat"
    Then the newest change in the activity log reads "rolled agentic-eager back"
    And it is marked refused, saying "reaches the previews of agentic-eager only"

  Scenario: The team page reads well for everyone, on a desktop and on a phone
    Given the team has a token "axe-bot" for the project "agentic-axe"
    When I open the team's tokens signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
