Feature: Deploy from a folder
  `weft deploy <project> --folder <dir>` deploys a folder on this machine, committed or not, a git checkout or not
  (decision 0096). The CLI packs it as `git add -A` would commit it, or, outside git, everything but `.git`,
  `node_modules`, `.weft` and `.env` files; uploads it to the team's bucket, or to the control plane when the team has
  none; and deploys it. The server that builds it fetches the archive, checks it, unpacks it and builds it as it
  would a clone. Once the build is over, the archive is gone from wherever it was.
  A folder has no commit to build again: with the team's bucket another server takes its build from there, and never
  clones the branch, which is not what was deployed.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Rule: A folder deploys as it is on this machine, by git's rules in a checkout and Weft's outside one

    Background:
      Given a server is connected

    Scenario: A folder that is not a git checkout deploys to production
      Given a folder holding an app whose message.txt says "hello from my laptop"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Packed 3 files"
      And it prints "Deploying shop (main)"
      When the server takes its next job
      Then the router on that server answers "shop.weft.test/" with "hello from my laptop"
      And `weft logs shop` shows "unpacked the folder uploaded for this deploy: 3 files" from "build"

    Scenario: A git checkout deploys what is not committed yet, and leaves out what git ignores
      Given a git checkout holding an app whose message.txt says "committed", which ignores ".env.local"
      And its message.txt now says "not committed yet"
      And it holds ".env.local"
      When I run `weft deploy shop --folder .` in the folder
      And the server takes its next job
      Then the router on that server answers "shop.weft.test/" with "not committed yet"
      And the router on that server answers "shop.weft.test/ls" with ".gitignore Procfile message.txt server.py"

    Scenario: Outside git, .env files, node_modules and .git stay on this machine
      Given a folder holding an app whose message.txt says "hello"
      And it holds ".env"
      And it holds ".env.production"
      And it holds "node_modules/left-pad/index.js"
      When I run `weft deploy shop --folder .` in the folder
      And the server takes its next job
      Then the router on that server answers "shop.weft.test/ls" with "Procfile message.txt server.py"

    Scenario: A folder deployed with a branch is a preview
      Given a folder holding an app whose message.txt says "trying a change"
      When I run `weft deploy shop --folder . --branch feature/login` in the folder
      Then it prints "https://feature-login--shop.preview.test"
      When the server takes its next job
      Then `weft deployments list shop` shows a ready deployment of feature/login

  Rule: The archive goes where the team keeps its data, and is gone once its build is over

    Background:
      Given a server is connected

    Scenario: With the team's bucket, the archive goes straight to the bucket
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And a folder holding an app whose message.txt says "from the bucket"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Uploaded to the team's bucket"
      And the bucket "acme-weft" holds shop's upload
      And the control plane holds no uploads
      When the server takes its next job
      Then the router on that server answers "shop.weft.test/" with "from the bucket"
      And the bucket "acme-weft" holds no uploads

    Scenario: Without a bucket, the control plane holds the archive until its build is over
      Given a folder holding an app whose message.txt says "held for a moment"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Uploaded to the control plane"
      And the control plane holds one upload
      When the server takes its next job
      Then the router on that server answers "shop.weft.test/" with "held for a moment"
      And the control plane holds no uploads

  Rule: With the team's bucket, another server runs the build that was deployed

    Background:
      Given the repository acme/shop is an app that answers "the branch's newest"
      And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And a folder holding an app whose message.txt says "hello at /"

    Scenario: An app deployed from a folder moves to another server
      Given srv_1 with 1024 MB runs shop's production, deployed from the folder
      And srv_2 with 1024 MB is connected
      And the bucket "acme-weft" comes to hold shop's build
      And requests for shop keep arriving at srv_1
      When I run `weft servers drain srv_1`
      Then shop's production is served by srv_2
      And no request for shop failed
      And srv_2 ran no build for shop

    Scenario: A busy production deployed from a folder spreads to another server
      Given srv_1 with 2048 MB and 2 processors runs shop's production, deployed from the folder, taking spreads
      And srv_2 with 2048 MB and 2 processors is connected, taking spreads
      And the bucket "acme-weft" comes to hold shop's build
      And shop used 90% of srv_1's processors in each of the last 15 minutes
      When the autoscaler looks at the pool
      Then shop's production is served by srv_1 and srv_2
      And srv_2 ran no build for shop

    Scenario: An app deployed from a folder starts on another server when its own fails
      Given srv_1 with 1024 MB runs shop's production, deployed from the folder
      And srv_2 with 1024 MB is connected
      And the bucket "acme-weft" comes to hold shop's build
      When srv_1 fails
      And a minute passes
      And Weft looks for failed servers
      Then shop's production is served by srv_2
      And srv_2 ran no build for shop

    Scenario: Where the bucket lacks the build, a drain is refused and says why, and the app stays where it was
      Given srv_1 with 1024 MB runs shop's production, deployed from the folder
      And srv_2 with 1024 MB is connected
      And the bucket "acme-weft" comes to hold shop's build
      And the bucket "acme-weft" loses shop's build
      When I run `weft servers drain srv_1`
      Then the command fails with exit code 6
      And it says "the build of shop's production, which was deployed from a folder, is not in the team's bucket yet, so no other server can get it"
      And srv_1 is "online", and no app moves
      And shop's production is still served by srv_1
      And srv_2 ran no build for shop
