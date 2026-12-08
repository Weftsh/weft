// Weft's host for a build's functions (decisions 0023, 0135): serves on PORT what `functions.mjs` runs, a build
// output's functions, or those in `api/` whose manifest `WEFT_API` names.
import http from 'node:http';
import { functions } from './functions.mjs';

http.createServer(functions({ manifest: process.env.WEFT_API })).listen(Number(process.env.PORT), '127.0.0.1');
