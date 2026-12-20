@browser
Feature: The dashboard: the team's own bucket
  A team keeps its servers' builds in its own S3-compatible bucket, so an app moves between servers without being
  built again. On the Servers page a member reads the least-privilege policy for the key, connects a bucket (the
  control plane writes, reads and deletes a test object first, and a refusal names the permission the key lacks),
  sees where builds are kept and the key's id, never its secret, and disconnects it after typing the bucket's name,
  as `weft storage` does. The Team page's Storage tab (/team/?tab=storage) has the same section, so a member who looks
  for the bucket among the team's settings connects, reads and disconnects it the same way. The browser tests' control plane reaches an S3 stand-in (tools/e2e/s3.mjs).

  Background:
    Given octocat is a member of the team
    And the team has no bucket

  Scenario: A member connects a bucket, and the API has it, never its secret
    When I open the servers signed in as "octocat"
    Then I see "Builds stay on the server that made them"
    When I connect the bucket "acme-weft" with the key "AKIAWEFT"
    Then the "Connect a bucket" form closes, saying "Connected acme-weft/weft/: writing, reading and deleting all worked."
    And the page says servers keep their builds in "acme-weft/weft/"
    And the API says the team's bucket is "acme-weft" under "weft"
    And the page does not show the bucket's secret
    And the secret field is marked secret for a browser agent

  Scenario: A key whose policy refuses deletes is refused, and says which permission to add
    When I open the servers signed in as "octocat"
    And I connect the bucket "acme-weft" with the key "AKIANODELETE"
    Then I see "the credentials cannot delete objects"
    And the API says the team has no bucket

  Scenario: The policy for the key is written for the bucket and prefix as they are typed
    When I open the servers signed in as "octocat"
    And I start connecting the bucket "acme-weft" under "apps/weft"
    And I open the key's policy
    Then the policy reads "arn:aws:s3:::acme-weft/apps/weft/*"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: With the forms that add a server and a bucket open together, each button says what it connects
    When I open the servers signed in as "octocat"
    And I open the form that adds a server
    And I start connecting the bucket "acme-weft" under "weft"
    Then axe finds nothing wrong at desktop and phone widths
    When I choose servers Weft makes in my cloud
    Then axe finds nothing wrong at desktop and phone widths

  Scenario: Disconnecting asks for the bucket's name to be typed, and then the API has none
    Given the team's bucket is "acme-weft"
    When I open the servers signed in as "octocat"
    And I start disconnecting the bucket "acme-weft"
    Then disconnecting stays shut until "acme-weft" is typed
    When I type "acme-weft" and disconnect it
    Then the API says the team has no bucket
    And I see "Builds stay on the server that made them"

  Scenario: The servers page with a bucket reads well for everyone, on a desktop and on a phone
    Given the team's bucket is "acme-weft"
    When I open the servers signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: A bucket that stops answering a server says so above it, until the server finds it answering again
    Given the team's bucket is "acme-weft"
    And the server says the bucket does not answer it: "the store refused to write: the credentials lack that permission"
    When I open the servers signed in as "octocat"
    Then the bucket's notice says "Degraded: the bucket stopped answering one of the team's servers."
    And the bucket's notice names the server and "the store refused to write: the credentials lack that permission"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    When the server says the bucket answers it again
    And I reload the page
    Then I see "Servers keep their builds in acme-weft/weft/"
    And I do not see "Degraded"

  Scenario: On the Team page's Storage tab, a member connects a bucket as on the Servers page, and the API has it, never its secret
    When I open the team's storage signed in as "octocat"
    Then I see "Builds stay on the server that made them"
    And the Storage tab is the open one
    When I connect the bucket "acme-weft" with the key "AKIAWEFT"
    Then the "Connect a bucket" form closes, saying "Connected acme-weft/weft/: writing, reading and deleting all worked."
    And the page says servers keep their builds in "acme-weft/weft/"
    And the team's bucket shows the endpoint, the region "eu-central-1" and the access key "AKIAWEFT"
    And the API says the team's bucket is "acme-weft" under "weft"
    And the page does not show the bucket's secret

  Scenario: On the Team page's Storage tab, a key whose policy refuses deletes is refused, says which permission to add, and the secret field is cleared
    When I open the team's storage signed in as "octocat"
    And I connect the bucket "acme-weft" with the key "AKIANODELETE"
    Then I see "the credentials cannot delete objects"
    And the secret field is empty
    And the API says the team has no bucket

  Scenario: On the Team page's Storage tab, the policy for the key is written for the bucket and prefix as they are typed
    When I open the team's storage signed in as "octocat"
    And I start connecting the bucket "acme-weft" under "apps/weft"
    And I open the key's policy
    Then the policy reads "arn:aws:s3:::acme-weft/apps/weft/*"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: On the Team page's Storage tab, a connected bucket shows the policy its key needs
    Given the team's bucket is "acme-weft"
    When I open the team's storage signed in as "octocat"
    And I open the connected bucket's policy
    Then the connected bucket's policy reads "arn:aws:s3:::acme-weft/weft/*"
    And axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone

  Scenario: On the Team page's Storage tab, disconnecting asks for the bucket's name to be typed, and then the API has none
    Given the team's bucket is "acme-weft"
    When I open the team's storage signed in as "octocat"
    And I start disconnecting the bucket "acme-weft"
    Then disconnecting stays shut until "acme-weft" is typed
    When I type "acme-weft" and disconnect it
    Then the API says the team has no bucket
    And I see "Builds stay on the server that made them"

  Scenario: The Team page's Storage tab reads well for everyone, with no bucket and with one, on a desktop and on a phone
    When I open the team's storage signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And opened on a phone, the open tab "Storage" is in view
