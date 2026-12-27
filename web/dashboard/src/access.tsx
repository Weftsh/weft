"use client";

// A project's Access tab, as `weft access`, `weft share`, `weft share-links`, `weft bypass` and `weft firewall` drive
// it (decisions 0019, 0020, 0056, 0102, 0167 and 0186): nine lines, each saying how one thing stands and offering the
// one thing to do about it. Who may open previews, the share links, the bypass tokens, the firewall's addresses and
// its rate limit open their controls in place; making it private, production's sign-in, turning share links on and
// putting Cloudflare in front happen at once; its networks are changed on their own page, as `weft networks` changes
// them.

import type { Project } from "@weft/sdk";

import { AccessWho } from "./access-who.tsx";
import { bypassTokens, previewsOpenTo, production, reach, SHARE_LINKS, shareLinks } from "./access-words.ts";
import { BypassTokens } from "./bypass-tokens.tsx";
import { CloudflareInFront } from "./cloudflare-in-front.tsx";
import { FirewallLimit, FirewallRules } from "./firewall.tsx";
import { addresses, cloudflare, rateLimit } from "./firewall-words.ts";
import { NETWORKS_HREF } from "./links.ts";
import { Loading } from "./loading.tsx";
import { MakePrivate } from "./make-private.tsx";
import { inNetworks } from "./network-words.ts";
import { NotRead } from "./old-answer.tsx";
import { ProtectProduction } from "./protect-production.tsx";
import { Setting } from "./setting.tsx";
import { TurnOnShareLinks } from "./share-link.tsx";
import { ShareLinks } from "./share-link-list.tsx";
import { useOperation } from "./use-operation.ts";

function Who({ allowed }: { allowed: readonly string[] }) {
  return (
    <ul className="grid gap-0.5">
      {previewsOpenTo(allowed).map((who) => (
        <li key={who}>{who}</li>
      ))}
    </ul>
  );
}

export function Access({ project, onChanged }: { project: Project; onChanged: () => void }) {
  const name = project.name;
  const access = useOperation("access.show", { name });
  // Nothing is drawn before the first of them is in.
  const shown = { drawn: Boolean(access.data) };
  const bypass = useOperation("bypass.list", { name }, undefined, shown);
  const firewall = useOperation("firewall.show", { name }, undefined, shown);
  const links = useOperation("share_links.list", { name }, undefined, shown);
  const networks = useOperation("networks.list", {}, undefined, shown);
  if (access.error) return <NotRead read={access} what="the access settings" />;
  if (!access.data) return <Loading />;
  const { allowed, protect_production: protect, private: isPrivate } = access.data;
  const sharing = allowed.includes(SHARE_LINKS);
  const tokens = bypass.data?.tokens;
  // The project's header, deployments and Domains tab show its address: they read the project again.
  const reached = () => {
    access.reload();
    onChanged();
  };
  return (
    <ul aria-label="Access settings" className="divide-y divide-border rounded-lg border border-border bg-card">
      <Setting
        label="Address"
        state={reach(name, isPrivate)}
        action={<MakePrivate name={name} isPrivate={isPrivate} onChanged={reached} />}
      />
      <Setting
        label="Networks"
        state={networks.data ? inNetworks(name, networks.data) : networks.error?.message}
        action={
          <a
            href={NETWORKS_HREF}
            className="inline-block py-0.5 text-sm font-medium text-accent underline-offset-4 hover:underline"
          >
            See networks
          </a>
        }
      />
      <Setting
        label="Previews"
        state={<Who allowed={allowed} />}
        change={{ words: "Change", name: "Change who may open previews" }}
      >
        <AccessWho name={name} allowed={allowed.filter((who) => who !== SHARE_LINKS)} onChanged={access.reload} />
      </Setting>
      <Setting
        label="Production"
        state={production(protect)}
        action={<ProtectProduction name={name} protect={protect} onChanged={access.reload} />}
      />
      {sharing ? (
        <Setting
          label="Share links"
          state={shareLinks(true, links.data?.links)}
          change={{ words: "Manage", name: "Manage share links" }}
        >
          <ShareLinks
            name={name}
            branch={project.production_branch}
            links={links.data?.links}
            error={links.error?.message}
            onChanged={access.reload}
            onListChanged={links.reload}
          />
        </Setting>
      ) : (
        <Setting
          label="Share links"
          state={shareLinks(false)}
          action={<TurnOnShareLinks name={name} onChanged={access.reload} />}
        />
      )}
      <Setting
        label="Bypass tokens"
        state={tokens ? bypassTokens(tokens.length) : bypass.error?.message}
        change={{ words: "Manage", name: "Manage bypass tokens" }}
      >
        <BypassTokens name={name} tokens={tokens ?? []} onChanged={bypass.reload} />
      </Setting>
      <Setting
        label="Addresses"
        state={firewall.data ? addresses(firewall.data.rules) : firewall.error?.message}
        change={{ words: "Change", name: "Change which addresses reach it" }}
      >
        <FirewallRules name={name} rules={firewall.data?.rules ?? []} onChanged={firewall.reload} />
      </Setting>
      <Setting
        label="Rate limit"
        state={firewall.data ? rateLimit(firewall.data.rate_limit) : firewall.error?.message}
        change={{ words: "Change", name: "Change the rate limit" }}
      >
        <FirewallLimit name={name} limit={firewall.data?.rate_limit} onChanged={firewall.reload} />
      </Setting>
      <Setting
        label="Cloudflare"
        state={firewall.data ? cloudflare(firewall.data.cloudflare ?? false) : firewall.error?.message}
        action={
          firewall.data ? (
            <CloudflareInFront name={name} on={firewall.data.cloudflare ?? false} onChanged={firewall.reload} />
          ) : null
        }
      />
    </ul>
  );
}
