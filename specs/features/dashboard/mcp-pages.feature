@browser
Feature: What a chat shows of Weft
  A chat that knows MCP Apps can show an answer with one of Weft's own pages (decision 0238): a team's deployments and
  servers, or a calculator. What a deployment or a server says may have been written by anyone who can commit to the
  repository, so a page shows it as words. It runs its own scripts alone and sends nothing but to the chat that shows it.

  Background:
    Given octocat is a member of the team
    And a server is connected
    And the team has a project "kiosk" from "acme/kiosk"
    And the project "kiosk" is deployed

  Scenario Outline: A page asks its tool, and shows every answer as words
    Given a chat shows Weft's page "<page>"
    When its reader fills in "<field>" with "<value>" and presses "<button>"
    Then the page shows "<shows>"
    When the tool answers the same with markup in its every word
    Then the page shows the markup as words
    And the page ran none of it and reached for nothing
    And the page fits a phone

    Examples:
      | page                | field              | value           | button                    | shows         |
      | deploy-status.html  | Project            | kiosk           | Show its deployments      | production    |
      | server-status.html  |                    |                 | Show them as they are now | srv_browser   |
      | vercel-savings.html | People on the team | 5               | Compare                   | What you save |
      | vps-size.html       | Apps in production | 4               | Size it                   | The server    |
      | domain-check.html   | Domain             | www.example.com | Show its records          | in the zone   |

  Scenario: A page says why a tool did not answer
    Given a chat shows Weft's page "deploy-status.html"
    When its reader fills in "Project" with "nowhere" and presses "Show its deployments"
    Then the page shows "not_found"
