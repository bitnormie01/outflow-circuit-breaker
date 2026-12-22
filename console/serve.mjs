// Minimal static server for the console: node console/serve.mjs  (http://localhost:8080)
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('.', import.meta.url));
const types = { '.html': 'text/html', '.js': 'text/javascript', '.json': 'application/json', '.css': 'text/css' };
const served = new Set(['/index.html', '/app.js', '/chain.js', '/testnet.json']);
const port = Number(process.env.PORT ?? 8080);

createServer(async (request, response) => {
  const path = new URL(request.url, 'http://localhost').pathname.replace(/^\/$/, '/index.html');
  if (!served.has(path)) return response.writeHead(404).end('not found');
  response.writeHead(200, { 'content-type': `${types[extname(path)]}; charset=utf-8` });
  response.end(await readFile(join(root, normalize(path))));
}).listen(port, '127.0.0.1', () => console.log(`console: http://localhost:${port}`));
