Feature: Vercel config compatibility
  A repo that deploys on Vercel deploys on Weft with no edits: vercel.json is honoured key by key, and
  anything Weft does not support is named in a warning, never skipped silently.

  Scenario: Rewrites, redirects and headers are read as Vercel reads them
    Given a repository whose vercel.json is
      """
      {
        "redirects": [{ "source": "/old-blog/:slug", "destination": "/blog/:slug" }],
        "rewrites": [{ "source": "/api/:path*", "destination": "https://api.example.com/:path*" }],
        "headers": [{ "source": "/(.*)", "headers": [{ "key": "X-Frame-Options", "value": "DENY" }] }]
      }
      """
    When Weft reads its deploy configuration
    Then there is a permanent redirect from "/old-blog/:slug" to "/blog/:slug"
    And there is a rewrite from "/api/:path*" to "https://api.example.com/:path*"
    And every response gets the header "X-Frame-Options: DENY"

  Scenario Outline: Requests are routed the way Vercel routes them
    Given a repository whose vercel.json is
      """
      {
        "redirects": [{ "source": "/old-blog/:slug", "destination": "/blog/:slug" }],
        "rewrites": [
          { "source": "/api/:path*", "destination": "https://api.example.com/:path*" },
          { "source": "/(.*)", "destination": "/index.html" }
        ],
        "headers": [{ "source": "/(.*)", "headers": [{ "key": "X-Frame-Options", "value": "DENY" }] }]
      }
      """
    And the build produced the file "/logo.png"
    When a request for "<path>" arrives
    Then it is <outcome>
    And the response carries "X-Frame-Options: DENY"

    Examples:
      | path            | outcome                                         |
      | /old-blog/hello | redirected to "/blog/hello" with status 308     |
      | /api/v1/users   | rewritten to "https://api.example.com/v1/users" |
      | /logo.png       | served as it is                                 |
      | /pricing        | rewritten to "/index.html"                      |

  Scenario Outline: A single-page app sends every path but its API to its page, with a look-ahead
    Given a repository whose vercel.json is
      """
      { "rewrites": [{ "source": "/((?!api/).*)", "destination": "/index.html" }] }
      """
    When a request for "<path>" arrives
    Then it is <outcome>

    Examples:
      | path          | outcome                    |
      | /pricing      | rewritten to "/index.html" |
      | /apis         | rewritten to "/index.html" |
      | /api/v1/users | served as it is            |

  Scenario Outline: A condition's value can be tests the request's value must pass, as Vercel writes them
    Given a repository whose vercel.json is
      """
      {
        "rewrites": [{ "source": "/dashboard", "destination": "/admin.html",
                       "has": [{ "type": "cookie", "key": "role", "value": { "eq": "admin" } }] }]
      }
      """
    When a request for "/dashboard" arrives with the cookie "<cookie>"
    Then it is <outcome>

    Examples:
      | cookie     | outcome                    |
      | role=admin | rewritten to "/admin.html" |
      | role=guest | served as it is            |

  Scenario Outline: A condition's key given no value fills the destination with its value, as Vercel fills it
    Given a repository whose vercel.json is
      """
      {
        "rewrites": [{ "source": "/team/:name", "destination": "/teams/:team/:name.html",
                       "has": [{ "type": "cookie", "key": "team" }] }]
      }
      """
    When a request for "/team/alice" arrives with the cookie "<cookie>"
    Then it is <outcome>

    Examples:
      | cookie    | outcome                               |
      | team=acme | rewritten to "/teams/acme/alice.html" |
      | other=1   | served as it is                       |

  Scenario: A group a condition's value names fills the destination
    Given a repository whose vercel.json is
      """
      {
        "redirects": [{ "source": "/docs", "destination": "/docs/v:major", "permanent": false,
                        "has": [{ "type": "cookie", "key": "version", "value": "v(?<major>[0-9]+)" }] }]
      }
      """
    When a request for "/docs" arrives with the cookie "version=v3"
    Then it is redirected to "/docs/v3" with status 307

  Scenario: A rewrite passes the parameters its destination does not say in its query, as Vercel does
    Given a repository whose vercel.json is
      """
      { "rewrites": [{ "source": "/blog/:slug", "destination": "/post.html" }] }
      """
    When a request for "/blog/hello" arrives
    Then it is rewritten to "/post.html?slug=hello"

  Scenario: A rule fills the project's variables it lists where it sends the request, and no others
    Given a repository whose vercel.json is
      """
      {
        "rewrites": [{ "source": "/docs/:path*", "destination": "$DOCS_ORIGIN/:path*", "env": ["DOCS_ORIGIN"] }],
        "redirects": [{ "source": "/old", "destination": "/$OTHER", "permanent": false }]
      }
      """
    And the project's variable "DOCS_ORIGIN" is "https://docs.example.com"
    And the project's variable "OTHER" is "never-filled"
    When a request for "/docs/start" arrives
    Then it is rewritten to "https://docs.example.com/start"
    When a request for "/old" arrives
    Then it is redirected to "/$OTHER" with status 307

  Scenario Outline: Clean URLs drop .html and index, and trailingSlash false drops the slash
    Given a repository whose vercel.json is
      """
      { "cleanUrls": true, "trailingSlash": false }
      """
    And the build produced the file "/about.html"
    When a request for "<path>" arrives
    Then it is <outcome>

    Examples:
      | path        | outcome                                |
      | /about.html | redirected to "/about" with status 308 |
      | /index.html | redirected to "/" with status 308      |
      | /blog/index | redirected to "/blog" with status 308  |
      | /about/     | redirected to "/about" with status 308 |
      | /about      | served as it is                        |

  Scenario Outline: trailingSlash true adds the slash to pages and takes it off files
    Given a repository whose vercel.json is
      """
      { "trailingSlash": true }
      """
    And the build produced the file "/logo.png"
    When a request for "<path>" arrives
    Then it is <outcome>

    Examples:
      | path                      | outcome                                   |
      | /docs                     | redirected to "/docs/" with status 308    |
      | /logo.png/                | redirected to "/logo.png" with status 308 |
      | /logo.png                 | served as it is                           |
      | /.well-known/security.txt | served as it is                           |

  Scenario Outline: A route the router could not serve stops the deploy, which says why
    Given a repository whose vercel.json is
      """
      { "rewrites": [{ "source": "<source>", "destination": "/about.html" }] }
      """
    When Weft reads its deploy configuration
    Then reading it fails with "vercel.json" and "<said>"

    Examples:
      | source        | said                                                                          |
      | /((?(5)a)*/x) | it uses a conditional, which JavaScript's regular expressions do not have     |
      | /(a(?P>1)?)   | it uses a subroutine call, which JavaScript's regular expressions do not have |
      | /docs/{intro} | `{...}` groups are not supported                                              |

  Scenario: vercel.json crons are read as cron jobs
    Given a repository whose vercel.json is
      """
      { "crons": [{ "path": "/api/nightly-report", "schedule": "0 3 * * *" }] }
      """
    When Weft reads its deploy configuration
    Then there is a cron job calling "/api/nightly-report" on "0 3 * * *"

  Scenario: Unsupported keys produce a warning that names them, and the deploy goes on
    Given a repository whose vercel.json is
      """
      { "buildCommand": "npm run build", "regions": ["iad1"], "public": true }
      """
    When Weft reads its deploy configuration
    Then the build command is "npm run build"
    And there is a warning about "regions" saying "autoscaling decides placement"
    And there is a warning about "public"

  Scenario: vercel.json wins over a Procfile, and the Procfile is named as unused
    Given a repository whose vercel.json is
      """
      { "buildCommand": "make" }
      """
    And its Procfile is
      """
      web: node server.js
      """
    When Weft reads its deploy configuration
    Then the configuration comes from vercel.json
    And there is a warning about the Procfile saying "vercel.json takes precedence"
