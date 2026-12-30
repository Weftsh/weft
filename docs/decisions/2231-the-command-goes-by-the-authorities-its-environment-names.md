# 2231: The `weft` command goes by the authorities its environment names too

Date: 2026-12-30. Status: accepted. Takes 2001's rule to the command line. Beside 0013, 0058, 0085, 0096, 2226 and 2228.

## Question

On a machine behind a proxy that opens every HTTPS connection and shows a certificate of its own, every `weft` command
ended with `invalid peer certificate: UnknownIssuer`: its clients trusted Mozilla's authorities alone. Should they go by
`SSL_CERT_FILE`, as the agent (2001) and the control plane (2228) do?

## Decision

1. **Yes, by the same rule**: Mozilla's authorities, and only where those refuse the certificate, the ones in the PEM file
   that `SSL_CERT_FILE` names. This is settled before anything is sent, so no file, token or code arrives twice
   by it (`weft_reach::Trust`).
2. **It holds for every call a command makes**: to the control plane, `weft login`'s exchange of its code for a token among
   them; to the team's bucket by a signed URL (`weft blobs put` and `get`, `weft deploy --folder`); and to a server's
   router by its link (`weft logs --whole`, `weft metrics --full`). Whatever makes a client is handed the `Trust` that
   `client::trust` reads.
3. **The variable is read from the command's own environment**, never from a project's `.env` or a linked folder: a
   repository somebody cloned may not say whom the person's token is shown to. Unset or empty, nothing changes.
4. **Checking is never turned off.** Another authority's certificate, or one for another name, is refused.
5. **A file that is missing or cannot be read stops no command that Mozilla's authorities are enough for.** Where both
   refuse, the message gives Mozilla's reason, then the file and the reason by it. It holds no signed URL and no log's
   grant.
6. **A command says nothing when the named authorities are what it went by.** The agent and the control plane warn in
   their logs; scripts read what a command prints, and whoever set the variable did so in the shell they run it in.
7. **The client for the control plane keeps its connections between calls**, as before: `weft mcp` and `weft logs --follow`
   make one call after another. It lets go of one after 15 seconds idle, and the control plane after 150, so none is closed
   there as a call is written on it. The clients for the bucket and for routers are made for one call and keep none.

## What whoever runs that proxy can then read and change

Whoever holds the named authority's key and stands between the person and what the command calls:

- **reads the person's token**, in every call to the control plane and in the answer to `weft login`, and can do with it
  what they can do, until it runs out or is revoked;
- **reads the values of variables** that commands send and print (`weft env set`, `weft env pull`, `weft dev`), and the
  other secrets a command sends: a bucket's secret key, a cloud's token;
- **reads the files and folders sent to the bucket or the control plane, the files fetched, and an app's logs and
  metrics**, and can use a signed URL or a log's link it read until that runs out;
- **changes what is sent and what is answered**: the folder that is deployed, and so what the app runs; the variables and
  the dev command that `weft dev` uses, though a dev command that only the project's settings name is still shown and
  accepted before it runs; and whatever a command prints.

## Why that is the person's to choose

Only the person whose shell it is sets the variable, and whoever can set it can already point `WEFT_API_URL` anywhere and
read `WEFT_TOKEN`. Other command-line programs read it for the same purpose.

## Not chosen

- **The named authorities in place of Mozilla's**, **a setting of its own**, or **the system's store**: for the reasons in
  2001.
- **A line on stderr when they are used**: every command behind such a proxy would print it.

## What this leaves

`git`, the programs that `weft dev` starts and the install script's `curl` have settings of their own.
