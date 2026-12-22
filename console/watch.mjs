// Alert when a withdrawal is queued. Polls the guard's state, so it needs no event index.
//   node console/watch.mjs <guard-contract-id>
// WEBHOOK_URL (optional) receives a JSON POST with `text` and `content` fields,
// which Slack and Discord incoming webhooks both accept.
import * as sdk from '@stellar/stellar-sdk';
import { pathToFileURL } from 'node:url';
import { client, countdown, formatAmount, newEntries, RPC_URL } from './chain.js';

export async function check(snapshot, seen, notify, now = Math.floor(Date.now() / 1000)) {
  const { pending } = await snapshot();
  for (const entry of newEntries(seen, pending)) {
    await notify(
      `Queued withdrawal #${entry.id}: ${formatAmount(entry.remaining)} units to ${entry.recipient}, ` +
        `${countdown(entry.ready_at, now)}. Veto it if you did not expect it.`,
    );
    // Marked only after delivery, so a failed alert is sent again.
    seen.add(String(entry.id));
  }
}

export async function post(url, text) {
  const response = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ text, content: text }),
  });
  if (!response.ok) throw new Error(`webhook answered ${response.status}`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const guard = process.argv[2];
  if (!guard) {
    console.error('usage: node console/watch.mjs <guard-contract-id>');
    process.exit(2);
  }
  const chain = client(sdk, process.env.RPC_URL ?? RPC_URL);
  const seen = new Set();
  const notify = async (text) => {
    console.log(`${new Date().toISOString()} ${text}`);
    if (process.env.WEBHOOK_URL) await post(process.env.WEBHOOK_URL, text);
  };
  console.log(`watching ${guard}`);
  for (;;) {
    try {
      await check(() => chain.snapshot(guard), seen, notify);
    } catch (error) {
      console.error(`${new Date().toISOString()} check failed: ${error.message}`);
    }
    if (process.env.ONCE) break;
    await new Promise((resolve) => setTimeout(resolve, 10_000));
  }
}
