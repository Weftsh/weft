// Weft's host for a build's functions (decisions 0023, 0135): serves on PORT what `functions.mjs` runs, a build
// output's functions, or those in `api/` whose manifest `WEFT_API` names. Started by a host on Node to run the functions
// a build output gives to Bun (decision 0159), it serves them on the socket `WEFT_BUN_SOCKET` names instead.
import http from 'node:http';
import { functions } from './functions.mjs';

const socket = process.env.WEFT_BUN_SOCKET;
delete process.env.WEFT_BUN_SOCKET;
const server = http.createServer(functions({ manifest: process.env.WEFT_API, beside: Boolean(socket) }));
if (socket) server.listen(socket);
else server.listen(Number(process.env.PORT), '127.0.0.1');
