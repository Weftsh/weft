import assert from "node:assert/strict";
import { test } from "node:test";
import { withReportedAddresses } from "./reported-addresses.ts";

const TYPED = "not-public-yet.example";

test("tells PostHog nothing a visitor typed, wherever an event holds the page's address", () => {
  const page = `https://weft.sh/tools/domain-check?domain=${TYPED}&utm_source=hn#domain=${TYPED}`;
  const event = {
    event: "$autocapture",
    timestamp: new Date(0),
    properties: {
      $current_url: page,
      $referrer: `https://weft.sh/tools/domain-check?domain=${TYPED}`,
      $elements: [{ tag_name: "a", attr__href: page }],
      $elements_chain: `a:href="${page}"nth-child="1"`,
      $heatmap_data: { [page]: [{ x: 1, y: 2 }] },
      $exception_list: [{ value: `Failed to fetch ${page}` }],
    },
    $set_once: { $initial_current_url: page },
  };
  const sent = withReportedAddresses(event);
  assert.ok(!JSON.stringify(sent).includes(TYPED), JSON.stringify(sent));
  assert.equal(sent.properties.$current_url, "https://weft.sh/tools/domain-check?utm_source=hn");
  assert.equal(sent.properties.$elements_chain, `a:href="${sent.properties.$current_url}"nth-child="1"`);
  assert.deepEqual(sent.timestamp, new Date(0));
});

test("keeps how a visitor came: the campaign, and a referral that is a word", () => {
  const kept = "https://weft.sh/?utm_source=hn&utm_campaign=launch&ref=a1b2c3d4";
  assert.equal(withReportedAddresses(kept), kept);
  assert.equal(withReportedAddresses("https://weft.sh/pricing"), "https://weft.sh/pricing");
  const outside = `https://weft.sh/?ref=${encodeURIComponent(`https://search.example/?q=${TYPED}`)}`;
  assert.equal(withReportedAddresses(outside), "https://weft.sh/");
});
