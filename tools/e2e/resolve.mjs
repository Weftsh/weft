// Asks a name server as a resolver would, with Node's own (c-ares): `node tools/e2e/resolve.mjs NAME [NS|SOA]`
// prints each of the name's addresses on a line of its own (IPv4, then IPv6), or its name servers, or its SOA,
// or what the server said instead: ENOTFOUND for no such name, ENODATA for a name with nothing of that kind,
// EREFUSED for a name it does not answer for. It asks 127.0.0.1:5353, where tools/e2e/up.sh has the control
// plane answer (decision 0050), unless WEFT_DNS names another server.
import { Resolver } from 'node:dns/promises';

const [name, kind = 'ADDRESSES'] = process.argv.slice(2);
if (!name || !['ADDRESSES', 'NS', 'SOA'].includes(kind)) {
  console.error('usage: node tools/e2e/resolve.mjs NAME [NS|SOA]');
  process.exit(2);
}
const resolver = new Resolver({ timeout: 2000, tries: 1 });
resolver.setServers([process.env.WEFT_DNS || '127.0.0.1:5353']);

/** What the server said, or the code it said instead of an answer. */
async function asked(question) {
  try {
    return { answer: await question() };
  } catch (error) {
    return { code: error.code };
  }
}

if (kind === 'NS' || kind === 'SOA') {
  const { answer, code } = await asked(() => (kind === 'NS' ? resolver.resolveNs(name) : resolver.resolveSoa(name)));
  console.log(code ?? (kind === 'NS' ? answer.join('\n') : JSON.stringify(answer)));
  process.exit(code ? 1 : 0);
}
const found = [];
for (const question of [() => resolver.resolve4(name), () => resolver.resolve6(name)]) {
  const { answer, code } = await asked(question);
  if (code && code !== 'ENODATA') {
    console.log(code);
    process.exit(1);
  }
  found.push(...(answer ?? []));
}
console.log(found.length ? found.join('\n') : 'ENODATA');
