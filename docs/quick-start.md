# Quick start

From nothing to your app open in a browser. Choose one of two ways:

- [On the hosted Weft](#on-the-hosted-weft): Weft runs the control plane, and your apps run on a server you bring.
- [On a server of your own](#on-a-server-of-your-own): you run all of Weft yourself, for free.

## What you need

- **A server** with Ubuntu 24.04 or later, or Debian 13 or later, on x86-64 or arm64. You reach it over SSH as root, or
  as a user with sudo without a password. It has a public address, and ports 80 and 443 are free and open to the
  internet, also in your provider's firewall.
- **On a server of your own, port 4700 open too**, or the port the script says it took. The dashboard and signing in
  answer there until you put a domain with HTTPS in front. The first deploy does not need it open.
- **A GitHub repository with an app in it.** Next.js, Astro, SvelteKit, Vite and others need no settings, and a
  Dockerfile works too. No app yet? Weft's own starter, `https://github.com/Weftsh/weft-starter`, is not public yet.
  Until it is, make a public repository with one file in it, `index.html`: Weft serves it as it is.

## On the hosted Weft

It is $5 a month including two servers, $3 for each server after that, and needs no card until your first app is live.
After that, the next deploy asks for one.

1. Open https://app.weft.sh, press "Continue with GitHub" and sign in. You see "Get your first app live".
2. Press "Add a server". You have two ways:
   - **"A server you have".** Type its address under "Host" (another user or SSH port is under "Advanced") and press
     "Connect the server". The server's row shows a command that adds Weft's key: copy it and run it on your own
     machine, where you can already reach the server over SSH. Then press "Install over SSH" in the same row. Weft
     checks the server first, and installs nothing on one that cannot run it: the row says what to change.
   - **"Servers Weft makes in your cloud".** Choose Hetzner, DigitalOcean or Vultr, type the region and an API token,
     and press "Connect the account", then "Make a server". [Which token to
     give](guide.md#servers-in-your-own-cloud-account).
3. Wait until the server's row says "online". That takes a minute or two.
4. Go back to "Projects" and press "Pick a repository". Type its `owner/name`. If it is private, press "Install Weft's
   GitHub App" first, and choose the repository on GitHub: it is then in the list.
5. Give the project a name and press "Deploy". The project's page opens and shows the build step by step.
6. When it says "Running" and "Production", press "Open". That is your app, at the address Weft gave it.

The same with the `weft` command, on your own machine:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
export WEFT_API_URL=https://app.weft.sh
weft login                                    # prints a link: sign in there with GitHub
weft servers connect <host>                   # prints its id, and a command that adds Weft's key: run it
weft servers install <id>                     # checks the server, then installs Weft on it over SSH
weft servers list                             # until it says online
weft projects create hello --repo <owner>/<repo>
weft deploy hello
weft deployments list hello                   # until it says running: the line with * is your app's address
```

## On a server of your own

Sign in to the server over SSH, and run:

```sh
curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo bash
```

It takes a few minutes. It installs the control plane with Postgres and the `weft` command, and connects this server to
itself, so there is no server to add. It ends with "Weft … is running on this server", then the dashboard's address, how
your apps' addresses look, and where the operator's token is. [What the script does](self-hosting.md#one-command).

Make the first deploy on the same server. The operator's token opens everything, and until you have HTTPS it would cross
the network unencrypted, so use it here and leave it here:

```sh
export WEFT_TOKEN=$(sudo cat /etc/weft/token)
weft projects create hello --repo <owner>/<repo>    # a public repository, for now
weft deploy hello
weft deployments list hello                         # until it says running
```

If the script said that the control plane took another port than 4700, run `export WEFT_API_URL=http://127.0.0.1:<port>`
first. With port 4700 you do not need it.

The line with `*` is production. Open the address Weft prints there, such as `https://hello-7h7awf7q.<address>.sslip.io`
on a new server, where `<address>` is the server's own with hyphens for its dots. Such names need no DNS set up. The
certificate comes a little after the first deploy: until then, open the address with `http://`.

Your app is live. Then, in this order:

1. **GitHub sign-in.** Before it there is no dashboard, and nobody can sign in to a preview: one opens only by a share
   link or a bypass token ([previews and who may open them](guide.md#previews-and-who-may-open-them)). Make a GitHub
   OAuth app, put its two values in `/etc/weft/control-plane.env`, and let yourself in
   ([how](self-hosting.md#github-sign-in-the-github-app-and-webhooks)):

   ```sh
   sudo systemctl restart weft-control-plane && sleep 5    # it takes a moment to answer again
   export WEFT_TOKEN=$(sudo cat /etc/weft/token)           # each new SSH session needs it again
   weft members add <your GitHub login>
   ```

2. **A domain with HTTPS.** Your apps' addresses can end in a domain of your own, such as `apps.example.com`. Make its
   DNS records first, because the move takes every app off its sslip.io address at once. Where your domain's DNS is
   kept, add two A records with this server's public address: `*.apps.example.com` for the apps, and
   `*.preview.apps.example.com` for the previews ([more](self-hosting.md#dns)). Go on when this prints that address for
   both names:

   ```sh
   getent hosts hello.apps.example.com main.preview.apps.example.com
   ```

   Run the script again with the domain. It keeps everything else:

   ```sh
   curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/self-host.sh | sudo WEFT_DOMAIN=apps.example.com bash
   weft deployments list hello    # the line with * is your app's new address
   ```

   Put the control plane behind HTTPS too, and name that address in `WEFT_PUBLIC_URL`
   ([how](self-hosting.md#one-command)). Until then the dashboard answers over plain HTTP. The OAuth app's callback has
   to follow the new address.
3. **The GitHub App.** Before it, Weft reads no private repository, and a push deploys only where you add a webhook
   yourself. Register one ([how](self-hosting.md#github-sign-in-the-github-app-and-webhooks)), then install it on your
   repositories.

## When it does not work

Run these where you ran `weft` above. A new terminal needs the `export` lines from there again. The dashboard shows the
first two as well: "Diagnose" in the server's row, and the build's output on the project's page.

| What you see | What says why |
| --- | --- |
| The server is not online | `weft servers diagnose <id>`, with the id from `weft servers list` |
| The build failed | `weft deployments logs <project> <id>`, with the id from `weft deployments list <project>` |
| The repository was not found | `weft github repos`: the repositories Weft's GitHub App reads. A private one that is missing there needs the App installed on it. On a server of your own without the App it says so, and only public ones work |
| The address does not answer yet | `weft deployments list <project>`: it has to say running. Only `https://` fails? The [certificate](self-hosting.md#a-certificate-is-not-issued) is not there yet: ports 80 and 443 have to be open |

`weft deploy` prints the address of the branch's preview, which is closed to visitors. Your app's own address is the one
in `weft deployments list <project>`, on the line with `*`.

## What next

- [Deploy on every push](guide.md#on-every-push-with-a-comment-on-each-pull-request), with a preview for every branch.
- [Set environment variables](guide.md#environment-variables).
- [Put your app on your own domain](guide.md#domains-and-https).
- [Go back to an earlier deployment](guide.md#going-back).
- [Everything else Weft does](guide.md), and [running your own control plane](self-hosting.md).
