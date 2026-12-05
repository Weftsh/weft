Feature: Apps from a Dockerfile
  Any Dockerfile works: a repository with one is built into an image on its server and runs as that image says,
  on whatever port it listens on (decision 0077). platform.json, vercel.json and a Procfile come before it, and
  nothing is filled in from package.json: the Dockerfile says how the app is built.

  Scenario: A Dockerfile says how its app is built, and nothing is filled in
    Given a repository whose Dockerfile is
      """
      FROM node:22-alpine
      WORKDIR /app
      COPY . .
      EXPOSE 3000
      CMD ["node", "server.js"]
      """
    And its package.json is
      """
      { "scripts": { "build": "tsc", "start": "node dist/server.js" } }
      """
    When Weft reads its deploy configuration
    Then the configuration comes from the Dockerfile
    And the app's image is built from "Dockerfile"
    And nothing is filled in from package.json

  Scenario: A Procfile beside a Dockerfile wins, and says the Dockerfile is not used
    Given a repository whose Dockerfile is
      """
      FROM node:22-alpine
      CMD ["node", "server.js"]
      """
    And its Procfile is
      """
      web: node server.js
      """
    When Weft reads its deploy configuration
    Then the configuration comes from the Procfile
    And there is a warning about "(whole file)" saying "Procfile takes precedence"

  Scenario: What Weft does not apply in a Dockerfile is named
    Given a repository whose Dockerfile is
      """
      FROM node:22-alpine
      USER node
      HEALTHCHECK CMD wget -q -O- http://localhost:3000/
      CMD ["node", "server.js"]
      """
    When Weft reads its deploy configuration
    Then there is a warning about "USER (line 2)" saying "the app runs as the container's root"
    And there is a warning about "HEALTHCHECK (line 3)" saying "checks an image app by its port"

  Scenario: A file named Dockerfile that is not one is refused, saying where
    Given a repository whose Dockerfile is
      """
      FROM node:22-alpine
      npm start
      """
    When Weft reads its deploy configuration
    Then reading it fails with "Dockerfile" and "line 2 has `NPM`, which is not a Dockerfile instruction"
