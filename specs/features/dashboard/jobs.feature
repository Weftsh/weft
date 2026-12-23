@browser
Feature: The dashboard: background jobs
  A project's Jobs tab lists its latest background jobs as `weft jobs list` does: where each stands, how many of its
  deliveries have been made, its size and how its last delivery went, never its payload, which is the app's data
  (decision 0057). The tab is there once the project has queued a job; before that it would show nothing.

  Background:
    Given octocat is a member of the team

  Scenario: Each job says where it stands and how its last delivery went
    Given the team has a project "jobs-list" from "acme/jobs-list"
    And "jobs-list" has two ready deployments of "main"
    And "jobs-list" queued a job for "/api/email" with "to=ada"
    And "jobs-list" queued a job for "/api/fail" with 1 attempt
    And "jobs-list" queued a job for "/api/digest" in an hour
    And the server delivered the jobs that were due, "/api/fail" answering 500
    When I open the project "jobs-list" signed in as "octocat"
    And I open its "Jobs" tab
    Then the job at "/api/email" says "Done" and "answered 200"
    And the job at "/api/email" says "1 delivery" and "6 bytes"
    And the job at "/api/fail" says "Dead" and "answered 500"
    And the job at "/api/digest" says "Waiting" and "due in 1 hour"
    And I do not see "to=ada"

  Scenario: A project that has queued no job has no Jobs tab
    Given the team has a project "jobs-none" from "acme/jobs-none"
    And "jobs-none" has two ready deployments of "main"
    When I open the project "jobs-none" signed in as "octocat"
    Then there is no tab "Jobs"

  Scenario: The jobs read well for everyone, on a desktop and on a phone
    Given the team has a project "jobs-read" from "acme/jobs-read"
    And "jobs-read" has two ready deployments of "main"
    And "jobs-read" queued a job for "/api/email" with "to=ada"
    And "jobs-read" queued a job for "/api/a-much-longer-path/that-goes-on/and-on/for-a-phone" with 1 attempt
    And the server delivered the jobs that were due, "/api/a-much-longer-path/that-goes-on/and-on/for-a-phone" answering 500
    When I open the jobs of "jobs-read" signed in as "octocat"
    Then axe finds nothing wrong at desktop and phone widths
    And nothing scrolls sideways on a phone
    And on a phone, "Dead" is drawn on one line
