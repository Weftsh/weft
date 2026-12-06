Feature: Deploy from a folder
  `weft deploy <project> --folder <dir>` deploys a folder on this machine, committed or not, a git checkout or not
  (decision 0096). The CLI packs it as `git add -A` would commit it, or, outside git, everything but `.git`,
  `node_modules`, `.weft` and `.env` files; uploads it to the team's bucket, or to the control plane when the team has
  none; and deploys it. The server that builds it fetches the archive, checks it, unpacks it and builds it as it
  would a clone. Once the build is over, the archive is gone from wherever it was.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And a server is connected

  Rule: A folder deploys as it is on this machine, by git's rules in a checkout and Weft's outside one

    @pending
    Scenario: A folder that is not a git checkout deploys to production
      Given a folder holding an app whose message.txt says "hello from my laptop"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Packed 3 files"
      And it prints "Deploying shop (main)"
      When the server took its next job
      Then the router on that server answers "shop.weft.test/" with "hello from my laptop"
      And `weft logs shop` shows "unpacked the folder uploaded for this deploy: 3 files" from "build"

    @pending
    Scenario: A git checkout deploys what is not committed yet, and leaves out what git ignores
      Given a git checkout holding an app whose message.txt says "committed", which ignores ".env.local"
      And its message.txt now says "not committed yet"
      And it holds ".env.local"
      When I run `weft deploy shop --folder .` in the folder
      And the server took its next job
      Then the router on that server answers "shop.weft.test/" with "not committed yet"
      And the router on that server answers "shop.weft.test/ls" with ".gitignore Procfile message.txt server.py"

    @pending
    Scenario: Outside git, .env files, node_modules and .git stay on this machine
      Given a folder holding an app whose message.txt says "hello"
      And it holds ".env"
      And it holds ".env.production"
      And it holds "node_modules/left-pad/index.js"
      When I run `weft deploy shop --folder .` in the folder
      And the server took its next job
      Then the router on that server answers "shop.weft.test/ls" with "Procfile message.txt server.py"

    @pending
    Scenario: A folder deployed with a branch is a preview
      Given a folder holding an app whose message.txt says "trying a change"
      When I run `weft deploy shop --folder . --branch feature/login` in the folder
      Then it prints "https://feature-login--shop.preview.weft.test"
      When the server took its next job
      Then `weft deployments list shop` shows a ready deployment of feature/login

  Rule: The archive goes where the team keeps its data, and is gone once its build is over

    @pending
    Scenario: With the team's bucket, the archive goes straight to the bucket
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And a folder holding an app whose message.txt says "from the bucket"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Uploaded to the team's bucket"
      And the bucket "acme-weft" holds shop's upload
      And the control plane holds no uploads
      When the server took its next job
      Then the router on that server answers "shop.weft.test/" with "from the bucket"
      And the bucket "acme-weft" holds no uploads

    @pending
    Scenario: Without a bucket, the control plane holds the archive until its build is over
      Given a folder holding an app whose message.txt says "held for a moment"
      When I run `weft deploy shop --folder .` in the folder
      Then it prints "Uploaded to the control plane"
      And the control plane holds one upload
      When the server took its next job
      Then the router on that server answers "shop.weft.test/" with "held for a moment"
      And the control plane holds no uploads
