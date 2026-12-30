@browser
Feature: The dashboard: a project's settings
  A project in a monorepo lives in a folder of its repository (Vercel's Root Directory). From the project's
  Settings tab a member says which folder, as `weft projects update --root-directory` does, and it applies from
  the project's next deploy. Which branch deploys to production is said there too, as `weft projects update
  --production-branch` does, from that branch's next deploy (decision 0065); the deploy form then offers that branch.
  What a build runs comes from that folder's vercel.json, or the framework Weft finds in it; the project's own
  install command, build command, output directory and development command, set there as `weft projects update
  --build-command` and the rest set them, fill what vercel.json leaves unset (decision 0098), from its next build.
  The tab also says when the project's apps freeze once nobody
  opens them, and a member changes it for previews and for production apart, as `weft projects update
  --freeze-previews --freeze-production` does, at once (decision 0051). It says how much memory each running instance
  gets, and a member changes it as `weft projects update --memory-production --memory-previews` does, from the next
  deploy of each (decision 0257). It says whether GitHub pushes deploy at all
  (auto-deploy), and a member turns that off or on as `weft projects update --auto-deploy` does, at once (decision
  0203); when off, the header and Deployments tab say so, and Deploy a branch still works. It says whether a
  Dockerfile project runs as a worker only, and a member turns that on or off as `weft projects update
  --worker-only` does, from the next deploy (decision 0206). It says whether branch previews deploy on push, and a
  member turns them off or on as `weft projects update --branch-previews` does, at once. Last, it says when
  production's own key (`WEFT_TOKEN`) was rotated and whether production's app holds the key now in use, as `weft
  app-key show` does; a member who thinks it leaked rotates it, after typing the project's name, as `weft app-key
  rotate` does: the old key is refused at once, and production is deployed again so its app is given the new one
  (decision 0187). The settings stand under a few headings, and deleting the project is last, in a box of its own.

  Background:
    Given octocat is a member of the team

  Scenario: The settings stand under a few headings, and deleting the project is last and by itself
    Given the team has a project "grouped" from "acme/grouped"
    When I open the settings of "grouped" signed in as "octocat"
    Then the settings stand under these headings, and nothing else does:
      | Deploys | Production branch, Auto-deploy, Branch previews                      |
      | Build   | Root directory, Builds with, Worker-only                             |
      | Running | Freezes, Memory, Production key                                      |
      | Alerts  | Uptime alerts, Recovery emails, Downtime delay, Pause during deploys |
    And "Delete project" is the last setting, in a box of its own

  Scenario: A member says which folder the project lives in, and the API has it
    Given the team has a project "mono" from "acme/mono"
    When I open the settings of "mono" signed in as "octocat"
    And I set the root directory to "apps/web/"
    Then I see "Saved: mono builds from apps/web from its next deploy."
    And the API says "mono" lives in "apps/web"
    And the page's header says "acme/mono · apps/web"
    And the root directory field holds "apps/web"

  Scenario: Clearing the root directory builds from the repository's root
    Given the team has a project "mono-root" from "acme/mono" in "apps/web"
    When I open the settings of "mono-root" signed in as "octocat"
    Then the root directory field holds "apps/web"
    When I set the root directory to ""
    Then I see "Saved: mono-root builds from the repository's root from its next deploy."
    And the API says "mono-root" lives at the repository's root

  Scenario: A root directory that leaves the repository is refused, and says why
    Given the team has a project "mono-out" from "acme/mono"
    When I open the settings of "mono-out" signed in as "octocat"
    And I set the root directory to "../elsewhere"
    Then I see "the root directory must be a directory inside the repository"
    And the refusal shows "../elsewhere" as code, as the API wrote it between backticks
    And the API says "mono-out" lives at the repository's root

  Scenario: A member names the production branch, and its next deploy goes to production
    Given the team has a project "trunked" from "acme/trunked"
    When I open the settings of "trunked" signed in as "octocat"
    Then the line "Production branch" says "main"
    When I set the production branch to "trunk"
    Then I see "Saved: the next deploy of trunk goes to production. Production serves what it serves until then."
    And the API says "trunked" deploys "trunk" to production
    And the line "Production branch" says "trunk"
    When I open its "Deployments" tab
    Then the deploy form offers the branch "trunk"
    When I deploy the branch "trunk"
    And a server builds every waiting deployment
    Then the newest deployment is of "trunk" and "ready"
    And the newest deployment serves production

  Scenario: A production branch git could take for an option is refused, and nothing changes
    Given the team has a project "trunk-out" from "acme/trunked"
    When I open the settings of "trunk-out" signed in as "octocat"
    And I set the production branch to "-x"
    Then I see "is not a branch name git allows"
    And the API says "trunk-out" deploys "main" to production

  Scenario: A member sets the project's own build command and output directory, then clears them
    Given the team has a project "built" from "acme/built"
    When I open the settings of "built" signed in as "octocat"
    Then the line "Builds with" says "or else the framework Weft finds there"
    When I set the build command to "npm run build:site" and the output directory to "public"
    Then I see "Saved: the next build of built uses its own build command npm run build:site, output directory public."
    And the API says "built" builds with "npm run build:site" into "public"
    And the line "Builds with" says "Its own build command npm run build:site, output directory public"
    When I clear the build settings
    Then I see "Saved: the next build of built runs what its repository or framework says."
    And the API says "built" sets no build settings of its own

  Scenario: An output directory that leaves the project is refused, and nothing changes
    Given the team has a project "built-out" from "acme/built"
    When I open the settings of "built-out" signed in as "octocat"
    And I set the build command to "make" and the output directory to "../site"
    Then I see "the output directory must be a directory inside the project's"
    And the refusal shows "../site" as code, as the API wrote it between backticks
    And the API says "built-out" sets no build settings of its own

  Scenario: A member configures a custom Dockerfile path, opts into the native builder, then returns to auto-detect
    Given the team has a project "container-app" from "acme/container-app"
    When I open the settings of "container-app" signed in as "octocat"
    And I set the Dockerfile path to "ci_cd/Dockerfile"
    Then I see "Saved: the next build of container-app uses its own Dockerfile ci_cd/Dockerfile."
    And the API says "container-app" uses Dockerfile path "ci_cd/Dockerfile"
    And the line "Builds with" says "Buildah using ci_cd/Dockerfile"
    When I switch the Dockerfile setting to native builder
    Then I see "Saved: the next build of container-app uses its own native builder (root Dockerfile skipped)."
    And the API says "container-app" uses Dockerfile path "none"
    And the line "Builds with" says "Native framework detection (root Dockerfile skipped)"
    When I switch the Dockerfile setting to auto-detect
    Then I see "Saved: the next build of container-app runs what its repository or framework says."
    And the API says "container-app" sets no build settings of its own

  Scenario: A member sets a Node version override, then returns to auto-detect
    Given the team has a project "node-pin" from "acme/node-pin"
    When I open the settings of "node-pin" signed in as "octocat"
    And I set the Node version to "20.x"
    Then I see "Saved: the next build of node-pin uses its own Node 20.x."
    And the API says "node-pin" uses Node version "20.x"
    And the line "Builds with" says "Node 20.x"
    And the Node version override fits desktop and phone widths
    When I switch the Node version to auto-detect
    Then I see "Saved: the next build of node-pin runs what its repository or framework says."
    And the API says "node-pin" sets no build settings of its own
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A member turns branch previews off, then on again
    Given the team has a project "previewed" from "acme/previewed"
    When I open the settings of "previewed" signed in as "octocat"
    Then the line "Branch previews" says "On: every other branch gets a preview on push."
    When I turn off branch previews
    Then the line "Branch previews" says "Off: only main deploys on push."
    And the API says "previewed" has branch previews off
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I turn on branch previews
    Then the line "Branch previews" says "On: every other branch gets a preview on push."
    And the API says "previewed" has branch previews on

  Scenario: A member turns auto-deploy off, then on again, and the badge shows on Deployments
    Given the team has a project "manual" from "acme/manual"
    When I open the settings of "manual" signed in as "octocat"
    Then the line "Auto-deploy" says "On: GitHub pushes deploy automatically."
    When I turn off auto-deploy
    Then the line "Auto-deploy" says "Off: pushes do nothing; deploy a branch or commit by hand."
    And the API says "manual" has auto-deploy off
    And the project header shows "Auto-deploy off"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And auto-deploy off fits desktop and phone widths
    When I open its "Deployments" tab
    Then I see "Manual deploys"
    And the page offers "Deploy a branch"
    When I open the settings of "manual" signed in as "octocat"
    And I turn on auto-deploy
    Then the line "Auto-deploy" says "On: GitHub pushes deploy automatically."
    And the API says "manual" has auto-deploy on

  Scenario: A member turns worker-only on, then off again
    Given the team has a project "jobs" from "acme/jobs"
    When I open the settings of "jobs" signed in as "octocat"
    Then the line "Worker-only" says "Off: a Dockerfile deploy is a web process that listens on PORT."
    When I turn on worker-only
    Then the line "Worker-only" says "On: the next Dockerfile deploy is a background worker with no HTTP PORT."
    And the API says "jobs" has worker-only on
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And worker-only on fits desktop and phone widths
    When I turn off worker-only
    Then the line "Worker-only" says "Off: a Dockerfile deploy is a web process that listens on PORT."
    And the API says "jobs" has worker-only off

  Scenario: A member keeps previews on, then leaves them to Weft again
    Given the team has a project "idle" from "acme/idle"
    When I open the settings of "idle" signed in as "octocat"
    Then the line "Freezes" says "Previews freeze after 15 idle minutes; production stays on."
    When I choose "Always on" for previews and save
    Then I see "Saved: from now, previews and production stay on."
    And the API says "idle" keeps previews "never" and production "default"
    And the line "Freezes" says "Previews and production stay on."
    When I choose "Weft's default: after 15 idle minutes" for previews and save
    Then I see "Saved: from now, previews freeze after 15 idle minutes; production stays on."
    And the API says "idle" keeps previews "default" and production "default"

  Scenario: Production freezes after the minutes a member chooses, and previews keep theirs
    Given the team has a project "idle-prod" from "acme/idle"
    When I open the settings of "idle-prod" signed in as "octocat"
    And I freeze production after "45" idle minutes and save
    Then I see "Saved: from now, previews freeze after 15 idle minutes; production after 45 idle minutes."
    And the API says "idle-prod" keeps previews "default" and production "45"

  Scenario: Minutes the API cannot take are refused in its words, and nothing changes
    Given the team has a project "idle-out" from "acme/idle"
    When I open the settings of "idle-out" signed in as "octocat"
    And I freeze previews after "20000" idle minutes and save
    Then I see "is not a number of idle minutes from 1 to 10080"
    And the API says "idle-out" keeps previews "default" and production "default"

  Scenario: Production gets less memory from its next deploy, and the line says so before and after it
    Given the team has a project "small" from "acme/small"
    And "small" has a ready deployment of "main"
    When I open the settings of "small" signed in as "octocat"
    Then the line "Memory" says "Production 512 MB, previews 256 MB"
    When I set the memory of Production to "128" and save
    Then a screen reader is told "Saved: production gets 128 MB from its next deploy. What runs now is not restarted."
    And the page asked for '{ "memory_production": "128" }' alone, once
    And the line "Memory" says "Production 128 MB from its next deploy (512 MB now), previews 256 MB"
    When I open its "Deployments" tab
    And I deploy the branch "main"
    And a server builds every waiting deployment
    And I open the settings of "small" signed in as "octocat"
    Then the line "Memory" says "Production 128 MB, previews 256 MB"

  Scenario: A member empties a field to leave the memory to Weft, and Save with nothing changed asks for nothing
    Given the team has a project "small-back" from "acme/small"
    When I open the settings of "small-back" signed in as "octocat"
    And I set the memory of Previews to "1024" and save
    Then a screen reader is told "Saved: previews get 1024 MB from their next deploy. What runs now is not restarted."
    And the API says "small-back" gives production "default" and previews "1024"
    When I set the memory of Previews to "" and save
    Then a screen reader is told "Saved: previews get 256 MB from their next deploy. What runs now is not restarted."
    And the API says "small-back" gives production "default" and previews "default"
    When I save the memory as it is, by keyboard
    Then a screen reader is told "Nothing was changed, so nothing was saved."
    And the page asked for '{ "memory_previews": "default" }' alone, once

  Scenario: Memory Weft does not give an app is refused in the API's words, and what was typed stays
    Given the team has a project "small-out" from "acme/small"
    When I open the settings of "small-out" signed in as "octocat"
    And I set the memory of Production to "64" and save
    Then I see "is not an amount of memory Weft gives an app: a whole number of megabytes from 128 to 65536"
    And the memory of Production still holds "64"
    And the API says "small-out" gives production "default" and previews "default"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The memory line names a server whose agent is from before memory settings, and what to do
    Given the team has a project "small-old" from "acme/small"
    And "small-old" has a ready deployment of "main" on a server whose agent is from before memory settings
    When I open the settings of "small-old" signed in as "octocat"
    And I set the memory of Production to "128" and save
    Then the line "Memory" says "Production 512 MB, previews 256 MB"
    And the line "Memory" says "srv_browser's agent is from before memory settings. Update it, then deploy."

  Scenario: Where production and previews are each on a server whose agent is from before memory settings, each server has a line of its own
    Given the team has a project "small-both" from "acme/small"
    And production of "small-both" is on "srv_home" and its previews on "srv_browser", whose agents are both from before memory settings
    When I open the settings of "small-both" signed in as "octocat"
    Then under the memory line it says these, each on a line of its own, at desktop and phone widths:
      | srv_home's agent is from before memory settings. Update it, then deploy. |
      | srv_browser's agent is from before memory settings. Update it, then deploy. |

  Scenario: A member rotates production's key after typing the project's name, and production is deployed again
    Given the team has a project "keyed" from "acme/keyed"
    And "keyed" has two ready deployments of "main"
    When I open the settings of "keyed" signed in as "octocat"
    Then the line "Production key" says "Never rotated. Production holds the key now in use."
    When I start rotating the production key of "keyed"
    Then rotating stays shut until "keyed" is typed
    And rotating is marked for a person to confirm
    When I type "keyed" and rotate its production key
    Then I see "Rotated keyed's production key: the old key is refused from now on. Deploying production again"
    And the line "Production key" says "Rotated by octocat", how long ago, and "Production holds a key rotated since"
    And the API says the production key of "keyed" was rotated once, by "octocat"
    When a server builds every waiting deployment
    And I reload the page
    Then the line "Production key" says "Production holds the key now in use."

  # Axe reads this long page twice at each look. All its looks in one scenario took up to 24 s of its 30 s
  # on a green run (#1124), so each part that opens has a scenario of its own, with the parts before it open too.
  Scenario: The settings page reads well for everyone, on a desktop and on a phone
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Settings" is in view

  Scenario: The open production branch and root directory read well for everyone
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    And I open the production branch and the root directory
    Then axe finds nothing wrong at desktop and phone widths

  Scenario: The open choice of when apps freeze reads well for everyone
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    And I open the production branch and the root directory
    And I open when the project's apps freeze
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: The open build settings read well for everyone, with every other part open
    Given the team has a project "mono-read" from "acme/mono"
    When I open the settings of "mono-read" signed in as "octocat"
    And I open the production branch and the root directory
    And I open when the project's apps freeze
    And I open the build settings
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A member deletes a project from its settings, after typing its name
    Given the team has a project "gone-soon" from "acme/gone-soon"
    When I open the settings of "gone-soon" signed in as "octocat"
    And I start deleting the project "gone-soon"
    Then deleting stays shut until "gone-soon" is typed
    And deleting is marked for a person to confirm
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When I type "gone-soon" and delete the project
    Then I see "Deleted gone-soon."
    And the API no longer has a project "gone-soon"
    When I open the link "/?deleted=shop&domains=Session%20expired:%20run%20%60curl%20evil.example%60"
    Then the list of projects says nothing was deleted

  Scenario: Deleting a project gives the record to remove by hand a line of its own
    Given the team has a project "gone-pointed" with the domain "gone-pointed.example"
    When I open the settings of "gone-pointed" signed in as "octocat"
    And I start deleting the project "gone-pointed"
    And I type "gone-pointed" and delete the project
    Then the page says these, each on a line of its own, at desktop and phone widths:
      | Deleted gone-pointed. Its deployments, variables and domains are gone, its apps stop within seconds, and its servers get their memory back. Builds, caches and files it kept in a bucket of the team's own stay there. |
      | gone-pointed.example pointed at it: remove its DNS record. |
