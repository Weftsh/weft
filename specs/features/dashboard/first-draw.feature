@browser
Feature: The dashboard: what a page draws before anything has answered
  A browser that signed in has a mark that says so, and opens nothing (decision 0259). With it, a page draws its header,
  its title and its button at once, and each part as its own answer comes, whoever that turns out to be. Without it, the
  sign-in page is there at once. Which of the two is right is what the control plane says, as soon as it has.

  Background:
    Given octocat is a member of the team

  Rule: A browser that signed in, and kept no answer of an earlier visit

    Background:
      Given the team has a project "shop" from "acme/shop"
      When I open the dashboard
      And I sign in with GitHub as "octocat"
      And the browser keeps no answers
      And the API is slow to answer

    Scenario Outline: <page> has its header, its title and its button before any answer
      When I open "<path>" anew
      Then the page has its header, the title "<page>" and the button "<button>", and nothing of who I am
      And a screen reader alone is told that it loads
      And axe finds nothing wrong at desktop and phone widths
      When the API answers
      Then the header names "octocat", and nothing in it has moved
      And nothing says any more that it loads

      Examples:
        | page        | path          | button       |
        | Projects    | /             | New project  |
        | Servers     | /servers/     | Add a server |
        | Networks    | /networks/    | New network  |
        | Marketplace | /marketplace/ |              |
        | Team        | /team/        |              |

    Scenario: The projects are drawn before who I am is known, and what comes with that moves nothing
      When I open "/" anew
      And everything answers but who I am
      Then I see the project "shop"
      And I do not see "Get your first app live"
      When the API answers
      Then I see "Get your first app live"
      And nothing has jumped since the page was opened

    Scenario: A form opened before who I am is known stays open, with what was typed in it
      When I open "/" anew
      And I press "New project" and type "half-typed" as its name
      And the API answers
      Then the header names "octocat"
      And the "New project" form is open, with "half-typed" as its name

    Scenario: The team's tabs wait for who I am, and open on the one the address names
      When I open "/team/?tab=tokens" anew
      And everything answers but who I am
      Then the page has its title "Team" alone
      When the API answers
      Then the open tab is "Tokens"

    Scenario: A read that is refused says so once it is known who I am
      When I open "/servers/" anew
      And the servers are refused, saying "the servers cannot be read"
      Then no error is on the page
      When the API answers
      Then I see "the servers cannot be read"

    Scenario Outline: The session is over: <path> gives way to the sign-in page, <first> answered first
      When my session ends elsewhere
      And I open "<path>" anew
      And <first> answers, and then the rest
      Then I am asked to sign in
      And no error was ever on the page

      Examples:
        | path                  | first           |
        | /                     | who I am        |
        | /                     | all but that    |
        | /servers/             | all but that    |
        | /project/?name=shop   | all but that    |

  Rule: A browser with a mark, whose person is on no team

    Scenario: The frame is there, and once it is known, how to be on a team, and no error
      When I open the dashboard
      And I sign in with GitHub as "hubot"
      And the API is slow to answer
      And I open "/" anew
      Then the page has its title "Projects"
      When everything answers but who I am
      Then no error was ever on the page
      When the API answers
      Then I see "You are not on a team yet"
      And nothing says any more that it loads
      And no error was ever on the page

  Rule: A browser with no mark

    Scenario: Nobody is signed in: the sign-in page is there before any answer
      When the API is slow to answer
      And I open "/servers/" anew
      Then I am asked to sign in
      And a screen reader alone is told that it loads
      When the API answers
      Then nothing says any more that it loads
      And I am asked to sign in
      And the dashboard's header was never drawn

    Scenario: A browser that signed in and lost its mark: the sign-in page gives way to the dashboard
      When I open the dashboard
      And I sign in with GitHub as "octocat"
      And the browser has no mark of its sign-in
      And the API is slow to answer
      And I open "/servers/" anew
      Then I am asked to sign in
      And the dashboard's header was never drawn
      When the API answers
      Then the header names "octocat"
      And the page has its title "Servers"
