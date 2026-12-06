Feature: platform.json, Weft's own deploy file
  One optional file says everything Weft applies: vercel.json's keys, said the same way, and a Procfile's
  processes as `processes`. It is Weft's own, so every key is checked against its published schema, and a key
  it does not know stops the deploy instead of being ignored. Secrets never belong in it.

  Scenario: platform.json names the build, the processes and the routes in one file
    Given a repository whose platform.json is
      """
      {
        "$schema": "https://weft.sh/schema/platform.json",
        "buildCommand": "npm run build",
        "processes": { "web": "node server.js", "worker": "node worker.js", "release": "node migrate.js" },
        "rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html" }],
        "crons": [{ "path": "/api/nightly", "schedule": "0 3 * * *" }]
      }
      """
    When Weft reads its deploy configuration
    Then the configuration comes from platform.json
    And the build command is "npm run build"
    And the web process runs "node server.js"
    And a worker named "worker" runs "node worker.js"
    And the release command is "node migrate.js"
    And there is a rewrite from "/((?!api/).*)" to "/index.html"
    And there is a cron job calling "/api/nightly" on "0 3 * * *"
    And there are no warnings

  Scenario: platform.json wins over vercel.json and a Procfile, and both are named as unused
    Given a repository whose platform.json is
      """
      { "processes": { "web": "node server.js" } }
      """
    And its vercel.json is
      """
      { "buildCommand": "make" }
      """
    And its Procfile is
      """
      web: npm start
      """
    When Weft reads its deploy configuration
    Then the configuration comes from platform.json
    And the web process runs "node server.js"
    And there is a warning about vercel.json saying "platform.json takes precedence"
    And there is a warning about the Procfile saying "platform.json takes precedence"

  Scenario Outline: Anything platform.json does not know stops the deploy, saying where it is
    Given a repository whose platform.json is '<document>'
    When Weft reads its deploy configuration
    Then reading it fails with "platform.json" and "<said>"

    Examples:
      | document                                                                      | said                                          |
      | { "redirects": [{ "source": "/a", "destination": "/b", "permanant": true }] } | `redirects[0].permanant` is not a key Weft knows |
      | { "regions": ["iad1"] }                                                       | `regions` is not a key Weft knows               |
      | { "functions": { "api/*.js": { "memory": 1024 } } }                           | `functions.api/*.js.memory` is not a key Weft knows |
      | { "processes": { "web": 1 } }                                                 | `processes.web` must be a string                |
      | { "processes": { "web worker": "node w.js" } }                                | `processes.web worker` is not a name of letters |
      | { "cleanUrls": "yes" }                                                        | `cleanUrls` must be true or false               |
      | [ "processes" ]                                                               | must be an object                             |
      | { "crons": [{ "path": "/a", "command": "node a.js", "schedule": "0 3 * * *" }] } | `crons[0]` has both `path` and `command` |
      | { "crons": [{ "schedule": "0 3 * * *" }] }                                    | `crons[0]` needs a `path` or a `command`      |

  Scenario: A variable whose name says it is a secret is named in a warning that says where secrets go
    Given a repository whose platform.json is
      """
      { "build": { "env": { "API_TOKEN": "not-really", "SITE_NAME": "Shop" } } }
      """
    When Weft reads its deploy configuration
    Then there is a warning about "build.env.API_TOKEN" saying "weft env set"
    And there is no warning about "build.env.SITE_NAME"
