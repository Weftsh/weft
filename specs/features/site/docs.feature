@browser
Feature: weft.sh/docs: the guides, as they are written
  The docs stay at /docs (PRD; decision 0104): the guides in docs/ rendered as they are written, every link in them
  leading somewhere real on weft.sh or in the repository, and each served as Markdown too, for agents.

  Scenario Outline: <page> renders <file>, and every link in it leads somewhere real
    When a reader opens "<page>"
    Then its heading is the first line of "<markdown>"
    And every link in it leads to a page or section weft.sh serves, or to a file the repository has

    Examples:
      | page               | file                 | markdown              |
      | /docs/guide        | docs/guide.md        | /docs/guide.md        |
      | /docs/self-hosting | docs/self-hosting.md | /docs/self-hosting.md |

  Scenario Outline: <page> lists each of its sections, and each item goes to one
    When a reader opens "<page>"
    Then "On this page" lists every section, in order, each linked to its heading

    Examples:
      | page               |
      | /docs/guide        |
      | /docs/self-hosting |

  Scenario Outline: <markdown> is the guide as Markdown, its links where they lead on weft.sh
    When an agent reads "<markdown>"
    Then every link in it is to weft.sh, to a section of it, or to another site over HTTPS

    Examples:
      | markdown              |
      | /docs/guide.md        |
      | /docs/self-hosting.md |

  Scenario: /docs starts a reader hosted or on their own server, and leads to every guide
    When a reader opens "/docs"
    Then the quick start is there, with the command that self-hosts
    And every guide it lists is served
    And "Docs" is the page the main navigation marks
    When a reader opens "/docs/guide"
    Then "Docs" is the page the main navigation marks
