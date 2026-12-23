-------------------------- MODULE AskedAtGitHubMC --------------------------
(* Two people, two kinds, two teams, two requests and one crash. octocat's session is in b1, and in b2, where somebody
   else may sit; hubot's is in b3. Names of a kind are interchangeable, so the first request stands for every first
   one: octocat's, from b1, to sign the command line in for t1. The second is the same again, or another kind for
   another team, or from another browser, or somebody else's. It may come back twice, and the first need not. *)
EXTENDS AskedAtGitHub

MCPeople == {"octocat", "hubot"}
MCBrowsers == {"b1", "b2", "b3"}
MCKinds == {"cli", "member"}
MCTeams == {"t1", "t2"}
MCSession == [b \in MCBrowsers |-> IF b = "b3" THEN "hubot" ELSE "octocat"]

MCAsk(b, kind, team) == [browser |-> b, kind |-> kind, team |-> team]
MCAsks ==
    <<{MCAsk("b1", "cli", "t1")},
      {MCAsk("b1", "cli", "t1"), MCAsk("b1", "member", "t2"), MCAsk("b2", "cli", "t1"), MCAsk("b3", "cli", "t1")}>>
MCTwice == {2}
=============================================================================
