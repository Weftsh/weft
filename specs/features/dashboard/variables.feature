@browser
Feature: The dashboard: a project's variables
  A member sets and removes a project's environment variables from its page, as `weft env set` and `weft env unset`
  do, deploying again what each environment runs so the change takes effect (decision 0109). Listings never carry
  values: each row shows the name, environments, when it was set, and a stale badge when production has not taken
  it yet. Edit pre-fills the name and scopes: with the value left empty each environment ticked keeps its own, and
  one unticked loses it. Values stay encrypted and are never revealed in the browser. Copy from another project on
  the same team previews names only. Export encrypted .env emails the ciphertext and shows the one-time key once, to
  an address confirmed 12 hours ago or longer (decision 0200). Both are used once in a project's life, so they stand
  under the variables, seen without opening anything. Removing a variable cannot be undone, nor can saving an edit
  that takes its value away from production or from previews, so each asks for the variable's name to be typed, and a
  browser agent leaves it to a person (decision 0042).

  Background:
    Given octocat is a member of the team

  Scenario: A member sets a variable for production only, and the page never shows its value
    Given the team has a project "vars" from "acme/vars"
    When I open the variables of "vars" signed in as "octocat"
    And I set "API_URL" to "https://api.example.com" for production only
    Then I see the variable "API_URL" set for "production" only
    And the page does not show "https://api.example.com"
    And the API has "API_URL" on "vars" for production only

  Scenario: Setting a variable is the one thing that stands out, and what is needed rarely does not
    Given the team has a project "vars-plain" with a variable "API_URL" for production only
    And the team has a project "vars-other" from "acme/vars-other"
    When I open the variables of "vars-plain" signed in as "octocat"
    Then "Set a variable" is the page's one filled button
    And "Copy from project" is a quiet button
    And "Export encrypted .env" is a quiet button
    And I see "One environment, by mail"

  Scenario: The variables come right under the form to set one, and what is needed rarely under them
    Given the team has a project "vars-order" with a variable "API_URL"
    And the team has a project "vars-order-other" from "acme/vars-other"
    When I open the variables of "vars-order" signed in as "octocat"
    Then on a desktop and a phone I see "Set a variable", the variables, "Copy from project", "Export encrypted .env", from the top
    When I press "Copy from project" of the variables
    Then on a desktop and a phone I see the variables, "Copy from project", the copy form, "Export encrypted .env", from the top
    When I press "Copy from project" of the variables
    And I press "Export encrypted .env" of the variables
    Then on a desktop and a phone I see the variables, "Copy from project", "Export encrypted .env", the export form, from the top
    When I press "Export encrypted .env" of the variables
    Then I see no copy form and no export form

  Scenario: A project with no variables shows copying and exporting under the form to set one
    Given the team has a project "vars-none" from "acme/vars"
    And the team has a project "vars-none-other" from "acme/vars-other"
    When I open the variables of "vars-none" signed in as "octocat"
    Then on a desktop and a phone I see "Set a variable", the set form, "No variables yet", "Copy from project", "Export encrypted .env", from the top

  Scenario: Copying and exporting wait for the variables, and stand under why they could not be read
    Given the team has a project "vars-refused" with a variable "API_URL"
    And the team has a project "vars-refused-other" from "acme/vars-other"
    And the variables of "vars-refused" are held back, then refused, saying "the variables cannot be read now"
    When I open the variables of "vars-refused" signed in as "octocat", and they are still coming
    Then "Copy from project" and "Export encrypted .env" are not there yet
    When the variables held back are refused
    Then on a desktop and a phone I see "Set a variable", "the variables cannot be read now", "Copy from project", "Export encrypted .env", from the top

  Scenario: Edit pre-fills the name and scopes so a member updates without retyping the name
    Given the team has a project "vars-edit" with a variable "API_URL" for production only
    When I open the variables of "vars-edit" signed in as "octocat"
    And I edit the variable "API_URL"
    Then the edit form for "API_URL" is open with production only
    When I save the edit of "API_URL" with value "https://api.example.com/v2" and both environments
    Then I see the variable "API_URL" set for production and previews
    And the page does not show "https://api.example.com/v2"
    When I edit the variable "API_URL"
    And I press Save changes on "API_URL" with "Previews" unticked
    And I type "API_URL" and remove it from previews
    Then I see the variable "API_URL" set for "production" only
    And the API has "API_URL" on "vars-edit" for production only

  Scenario: Unticking an environment in Edit asks before the value there is removed
    Given the team has a project "vars-untick" with a variable "API_URL"
    When I open the variables of "vars-untick" signed in as "octocat"
    And I edit the variable "API_URL"
    And I type the new value "https://api.example.com/v3" for "API_URL"
    And I press Save changes on "API_URL" with "Production" unticked
    Then I am asked whether to remove "API_URL" from production of "vars-untick"
    And removing "API_URL" from production stays shut until the name is typed
    And removing is marked for a person to confirm
    And the page does not show "https://api.example.com/v3"
    When I cancel
    Then the edit of "API_URL" is as I left it, with "https://api.example.com/v3" for previews only
    When I press Save changes on "API_URL" again
    And I press Escape in the dialog
    Then the edit of "API_URL" is as I left it, with "https://api.example.com/v3" for previews only
    And no change of "vars-untick" was sent
    And the API has "API_URL" on "vars-untick" for production and previews
    When I press Save changes on "API_URL" again
    And I type "API_URL" and remove it from production
    Then the variable "API_URL" says "Previews only"
    And the focus is on the button that edits "API_URL"
    And one change of "vars-untick" was sent, for "preview" only, with the value "https://api.example.com/v3"
    And the API has "API_URL" on "vars-untick" for previews only

  Scenario: An edit that takes no value away is saved without a question
    Given the team has a project "vars-keep" with a variable "API_URL" for production only
    When I open the variables of "vars-keep" signed in as "octocat"
    And I edit the variable "API_URL"
    And I press Save changes on "API_URL" with "Production" unticked
    Then I see "Choose where it applies: production, previews or both."
    And no dialog is open
    When I press Save changes on "API_URL" with "Production" ticked
    Then the edit of "API_URL" is saved without a question
    When I edit the variable "API_URL"
    And I press Save changes on "API_URL" with "Previews" ticked
    Then the edit of "API_URL" is saved without a question
    And I see the variable "API_URL" set for production and previews
    And the API has "API_URL" on "vars-keep" for production and previews

  Scenario: Moving a value to previews asks too, says why it is refused, and fits the screen with a long name
    Given the team has a project "vars-move" with a variable "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" for production only
    When I open the variables of "vars-move" signed in as "octocat"
    And the changes of "vars-move" are refused once, saying "production's value cannot be taken away now"
    And I edit the variable "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED"
    And I tick "Previews", untick "Production" and press Save changes on "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED"
    Then the dialog holds its words and its buttons, on a phone and on a desktop
    When I type "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" to remove it from production and am refused
    Then the dialog says "production's value cannot be taken away now"
    And the dialog holds its words and its buttons, on a phone and on a desktop
    When I cancel
    Then the edit of "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" is as I left it, with "" for previews only
    When I press Save changes on "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" again
    Then the dialog no longer says "production's value cannot be taken away now"
    When I type "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" and remove it from production
    Then the API has "THE_ADDRESS_OF_THE_PAYMENTS_SERVICE_WE_CALL_FOR_EVERY_ORDER_PLACED" on "vars-move" for previews only

  Scenario: Copy from another project previews overwrite flags and copies without showing values
    Given the team has a project "vars-src" with a variable "SHARED" valued "from-source"
    And the team has a project "vars-dst" with a variable "SHARED" valued "already-here"
    When I open the variables of "vars-dst" signed in as "octocat"
    And I open copy from project
    And I preview copying variables from "vars-src" for production without overwrite
    Then the copy preview lists "SHARED" as existing
    And the page does not show "from-source"
    And the page does not show "already-here"
    When I preview copying variables from "vars-src" for production with overwrite
    Then the copy preview lists "SHARED" as will overwrite
    When I copy variables from "vars-src" for production with overwrite
    Then I see "Copied 1 variable from vars-src"
    And the API has "SHARED" on "vars-dst"
    And the page does not show "from-source"

  Scenario: Export encrypted .env to an address just confirmed is refused, and says when it can be used
    Given the team has a project "vars-export" with a variable "API_URL" valued "https://api.example.com"
    And "export@example.test" is named for the team's alerts
    When I open the link mailed to "export@example.test" and press Confirm
    And I open the variables of "vars-export" signed in as "octocat"
    And I export encrypted env for production
    Then I see "e***@example.test can be used in 12 hours"
    And the refusal shows "weft env pull vars-export --environment production" as code, as the API wrote it between backticks
    And I see no one-time export key panel
    And the page does not show "https://api.example.com"

  Scenario: Export encrypted .env shows the one-time key panel once
    Given the team has a project "vars-key" with a variable "API_URL" valued "https://api.example.com"
    And an export of "vars-key" is mailed to an address confirmed long enough ago
    When I open the variables of "vars-key" signed in as "octocat"
    And I export encrypted env for production
    Then I see the one-time export key panel
    And I see "Shown once — not stored or emailed"
    And I see "vars-key-production.env.enc"
    And the page does not show "https://api.example.com"

  Scenario: A variable set since production's deploy says production does not have it yet
    Given the team has a project "vars-late" from "acme/vars"
    And "vars-late" has two ready deployments of "main"
    And the team has a project "vars-late" with a variable "LATE_KEY"
    When I open the variables of "vars-late" signed in as "octocat"
    Then the variable "LATE_KEY" says "Production does not have it yet"
    When "vars-late" deploys "main" again, and it is built
    And I reload the page
    Then the variable "LATE_KEY" no longer says "Production does not have it yet"

  Scenario: Removing a variable asks for its name to be typed, and then it is gone
    Given the team has a project "vars-gone" with a variable "OLD_KEY"
    When I open the variables of "vars-gone" signed in as "octocat"
    And I start removing "OLD_KEY"
    Then removing stays shut until "OLD_KEY" is typed
    When I type "OLD_KEY" and remove it
    Then I see "No variables yet"
    And the API has no variable "OLD_KEY" on "vars-gone"

  Scenario: A name that cannot be a variable's is refused, and says why
    Given the team has a project "vars-bad" from "acme/vars"
    When I open the variables of "vars-bad" signed in as "octocat"
    And I set "9LIVES" to "x" for production only
    Then I see "is not a variable name"
    And the refusal shows "9LIVES" as code, as the API wrote it between backticks

  Scenario: A browser agent cannot read a value typed in, nor remove a variable without a person
    Given the team has a project "vars-agent" with a variable "TOKEN"
    When I open the variables of "vars-agent" signed in as "octocat"
    Then the value field is marked secret for browser agents
    And I start removing "TOKEN"
    And removing is marked for a person to confirm

  Scenario: The variables page reads well for everyone, on a desktop and on a phone
    Given the team has a project "vars-read" with a variable "DATABASE_URL"
    When I open the variables of "vars-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And nothing scrolls sideways at the variables widths

  Scenario: Inline edit, copy preview and export key panels are captured at desktop and phone widths
    Given the team has a project "vars-shots-src" with a variable "SHARED" valued "from-source"
    And the team has a project "vars-shots" with a variable "SHARED" valued "already-here"
    And an export of "vars-shots" is mailed to an address confirmed long enough ago
    When I open the variables of "vars-shots" signed in as "octocat"
    And I edit the variable "SHARED"
    And I capture the variables screen as "env-inline-edit"
    And I open copy from project
    And I preview copying variables from "vars-shots-src" for production with overwrite
    And I capture the variables screen as "env-copy-preview"
    And I export encrypted env for production
    Then I see the one-time export key panel
    And I capture the variables screen as "env-export-key"
