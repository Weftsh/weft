"use client";

// Connect a cloud account so Weft can make servers in it, as `weft clouds connect` does: which provider, where,
// how many servers Weft may run there at most, and the account's token. The token and the region are checked with
// the provider first (decision 0171), and the form says what token to make for the provider chosen; the token is
// kept sealed, and never shown again; a browser agent is not let read it back (`data-agent-secret`).
//
// The server size stays under "Advanced": left alone, Weft makes servers of 2 vCPUs and about 4 GB. Opened, it
// offers the sizes the provider has in the region, read with the token once both are filled in, each with its
// vCPUs, memory, disk and monthly price.
//
// A token that does not see the servers Weft made with the one before it is refused: kept, it would leave them billed
// and out of Weft's reach. Where they are gone, or a person will remove them at the provider, the refusal is followed by
// a way to connect all the same, asked once more (`weft clouds connect --leave-servers`).

import { call, type CloudSizes } from "@weft/sdk";
import { Button, Confirm, Notice, RadioField, TextField } from "@weft/ui";
import { useRef, useState, type FormEvent } from "react";

import { aRegion, connected, mayLeaveServers, PROVIDERS, providerName, tokenNeeds } from "./cloud-words.ts";
import { Advanced } from "./advanced.tsx";
import { SizePicker } from "./size-picker.tsx";
import { defaultSize } from "./size-words.ts";
import { asApiError } from "./use-operation.ts";

/** The most servers a new account runs, unless a person says otherwise under "Advanced". */
const MOST = "3";

export function ConnectCloud({ onConnected }: { onConnected: (said: string) => void }) {
  const [error, setError] = useState<string>();
  const [pending, setPending] = useState(false);
  const [provider, setProvider] = useState("hetzner");
  const [size, setSize] = useState<string>();
  const [offered, setOffered] = useState<CloudSizes>();
  const [sizesSaid, setSizesSaid] = useState<string>();
  const [unseen, setUnseen] = useState(false);
  const filled = useRef<HTMLFormElement>(null);

  /** Reads the sizes the provider offers in the region, with the token typed, once Advanced is opened. */
  async function loadSizes(form: HTMLFormElement) {
    const data = new FormData(form);
    const region = String(data.get("region") ?? "").trim();
    const token = String(data.get("token") ?? "").trim();
    if (!region || !token) {
      setSizesSaid("Fill in the region and the API token to see the sizes offered there.");
      return;
    }
    if (offered && offered.provider === provider && offered.region === region.toLowerCase()) return;
    setSizesSaid("Reading the sizes from the provider…");
    try {
      const read = await call("clouds.sizes_for_token", { provider, region, token });
      setOffered(read);
      setSizesSaid(read.sizes.length === 0 ? `${provider} offers no size in ${read.region} just now.` : undefined);
    } catch (thrown) {
      setSizesSaid(asApiError(thrown).message);
    }
  }

  /** Connects the account as the form has it now; `leaving` takes on the servers its token does not see. */
  async function connect(form: HTMLFormElement, leaving: boolean) {
    const data = new FormData(form);
    const text = (key: string) => String(data.get(key) ?? "").trim();
    // Left empty under "Advanced", it is what that says it comes to.
    const asked = { provider: text("provider"), region: text("region"), max_servers: text("max_servers") || MOST };
    try {
      const cloud = await call("clouds.connect", {
        ...asked,
        token: text("token"),
        // Left alone, no size is sent: the size Weft picks, or the one the account already has.
        ...(size ? { size } : {}),
        ...(leaving ? { leave_servers: true } : {}),
      });
      onConnected(connected(cloud));
    } catch (thrown) {
      const refused = asApiError(thrown);
      if (!leaving && refused.code === "conflict") {
        const clouds = await call("clouds.list", {}).catch(() => []);
        const held = clouds.find((cloud) => cloud.provider === asked.provider);
        setUnseen(mayLeaveServers(refused.code, asked.max_servers, held));
      }
      throw refused;
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError(undefined);
    setUnseen(false);
    setPending(true);
    try {
      await connect(event.currentTarget, false);
    } catch (thrown) {
      setError(asApiError(thrown).message);
    } finally {
      setPending(false);
    }
  }

  const chosen = size ?? defaultSize(provider);
  return (
    <div className="grid gap-4">
      <form ref={filled} onSubmit={submit} aria-label="Connect a cloud account" className="grid gap-4">
        <RadioField
          name="provider"
          label="Provider"
          options={PROVIDERS}
          defaultValue={provider}
          onChange={(next) => {
            setProvider(next);
            setSize(undefined);
            setOffered(undefined);
            setSizesSaid(undefined);
            setUnseen(false);
          }}
        />
        <TextField
          name="region"
          label="Region"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder={aRegion(provider)}
          description="As the provider names it. Weft asks the provider before it connects."
          hint="Say where to make servers."
        />
        <TextField
          name="token"
          label="API token"
          required
          secret
          autoComplete="off"
          spellCheck={false}
          description={`${tokenNeeds(provider)} Kept sealed, and never shown again.`}
          hint="Paste the account's API token."
          onEdit={() => setUnseen(false)}
        />
        <div
          onClickCapture={(event) => {
            const summary = (event.target as HTMLElement).closest("summary");
            const details = summary?.parentElement as HTMLDetailsElement | null | undefined;
            // A click on the closed summary opens it: read the sizes then.
            if (details && !details.open) void loadSizes(event.currentTarget.closest("form") as HTMLFormElement);
          }}
          onKeyDownCapture={(event) => {
            const summary = (event.target as HTMLElement).closest("summary");
            const details = summary?.parentElement as HTMLDetailsElement | null | undefined;
            if ((event.key === "Enter" || event.key === " ") && details && !details.open) {
              void loadSizes(event.currentTarget.closest("form") as HTMLFormElement);
            }
          }}
        >
          <Advanced defaults={`Weft runs at most ${MOST} servers there, each of ${chosen}`} className="grid">
            <TextField
              name="max_servers"
              label="Most servers"
              defaultValue={MOST}
              inputMode="numeric"
              pattern="[0-9]+"
              description="Weft never runs more than this there."
              hint="A number of servers."
            />
            <SizePicker
              provider={provider}
              label="Server size"
              offered={offered}
              value={chosen}
              onChange={setSize}
              description={
                sizesSaid ?? "The size of each server Weft makes there, from those the provider offers in the region."
              }
            />
          </Advanced>
        </div>
        <div>
          <Button
            type="submit"
            variant="primary"
            disabled={pending}
            focusableWhenDisabled
            data-agent-confirm="Servers made in the account run the team's apps, and hold their variables."
          >
            {pending ? "Connecting…" : "Connect the account"}
          </Button>
        </div>
        {error ? <Notice tone="error">{error}</Notice> : null}
      </form>
      {unseen ? (
        <div>
          <Confirm
            verb="Connect all the same"
            subject={provider}
            title={`Connect ${providerName(provider)} and leave those servers?`}
            consequence={`Weft cannot remove what this token does not see. Any of it that still runs is billed by ${providerName(provider)} until you remove it there.`}
            triggerVariant="secondary"
            name="Connect all the same, leaving those servers"
            confirmLabel="Connect and leave them"
            action={async () => {
              if (filled.current) await connect(filled.current, true);
            }}
          />
        </div>
      ) : null}
    </div>
  );
}
