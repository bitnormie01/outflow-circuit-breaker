import { client, countdown, formatAmount, newEntries, STROOPS } from './chain.js';

const sdk = window.StellarSdk;
const chain = client(sdk);
const $ = (id) => document.getElementById(id);
const STORE = 'outflow-sandbox-v1';
const EXPLORER = 'https://stellar.expert/explorer/testnet';

let recorded;
let guard;
let state;
let seen;
let alerts = false;
let audio;
let drawn;
const busy = new Set();

const sandbox = () => JSON.parse(localStorage.getItem(STORE) ?? 'null');
const short = (a) => `${a.slice(0, 6)}…${a.slice(-4)}`;

function el(tag, text, props = {}) {
  const node = document.createElement(tag);
  node.textContent = text;
  return Object.assign(node, props);
}

const link = (kind, id, text = short(id)) =>
  el('a', text, { href: `${EXPLORER}/${kind}/${id}`, target: '_blank', rel: 'noreferrer' });

function log(text, hash) {
  const item = el('li', `${text} `);
  if (hash) item.append(link('tx', hash, 'transaction'));
  $('log').append(item);
}

/** Run one signing action with its button disabled, and report the outcome. */
async function act(button, label, work) {
  const key = button.dataset.withdraw ?? label;
  busy.add(key);
  button.disabled = true;
  try {
    const result = await work();
    log(`${label}: done.`, result?.hash);
  } catch (error) {
    log(`${label} failed: ${error.message}`);
  }
  await refresh();
  busy.delete(key);
  render();
}

function actionButton(label, title, work) {
  const button = el('button', label, { title });
  button.disabled = busy.has(title);
  button.onclick = () => act(button, title, work);
  return button;
}

/** Settling is open to anyone, so a visitor without keys gets a throwaway one. */
async function anyKey() {
  const saved = sandbox();
  if (saved) return sdk.Keypair.fromSecret(saved.depositor);
  const key = sdk.Keypair.random();
  await fund(key);
  return key;
}

async function fund(key) {
  const response = await fetch(`https://friendbot.stellar.org?addr=${key.publicKey()}`);
  if (!response.ok) throw new Error(`Friendbot answered ${response.status}; try again in a minute`);
}

const guardianKey = () => {
  const saved = sandbox();
  if (!saved || !state) return null;
  const key = sdk.Keypair.fromSecret(saved.guardian);
  return key.publicKey() === state.guardian ? key : null;
};

function render() {
  if (!state) return;
  const now = Math.floor(Date.now() / 1000);
  $('stats').replaceChildren(
    ...state.assets.flatMap((asset) =>
      [
        ['Limit per window', `${formatAmount(asset.cap)} XLM / ${asset.window_secs} s`],
        ['Can leave right now', `${formatAmount(asset.headroom)} XLM`],
        ['Held by the guard', `${formatAmount(asset.held)} XLM`],
      ].map(([name, value]) => {
        const box = el('div', name, { className: 'stat' });
        box.append(el('b', value));
        return box;
      }),
    ),
  );

  const guardian = guardianKey();
  // Rebuild the table only when its contents change: replacing a button every
  // second would drop keyboard focus and swallow clicks.
  const signature = JSON.stringify(
    [guard, Boolean(guardian), state.pending, state.cancelled, [...busy]],
    (_, value) => (typeof value === 'bigint' ? String(value) : value),
  );
  if (signature !== drawn) {
    drawn = signature;
    drawQueue(guardian);
  }
  for (const cell of document.querySelectorAll('[data-ready]')) {
    cell.textContent = countdown(cell.dataset.ready, now);
  }
  for (const button of document.querySelectorAll('[data-settle]')) {
    button.disabled = busy.has(button.title) || Number(button.dataset.settle) > now;
  }
  document.querySelectorAll('[data-withdraw]').forEach((button) => {
    button.disabled = busy.has(button.dataset.withdraw) || sandbox()?.guard !== guard;
  });
}

function drawQueue(guardian) {
  const rows = state.pending.map((entry) => {
    const actions = el('td', '');
    if (guardian) {
      actions.append(
        actionButton('Veto', `Veto #${entry.id}`, () =>
          chain.call(guardian, state.controller, 'veto', chain.u64(entry.id)),
        ),
      );
    }
    const settle = actionButton('Settle', `Settle #${entry.id}`, async () =>
      chain.call(await anyKey(), guard, 'settle', chain.u64(entry.id)),
    );
    settle.dataset.settle = String(entry.ready_at);
    actions.append(settle);
    const delay = el('span', '');
    delay.dataset.ready = String(entry.ready_at);
    return row([`${entry.id}`, formatAmount(entry.remaining), link('account', entry.recipient), delay], actions);
  });
  for (const entry of state.cancelled) {
    const actions = el('td', '');
    actions.append(
      actionButton('Restore shares', `Restore #${entry.id}`, async () =>
        chain.call(await anyKey(), state.controller, 'restore', chain.u64(entry.id)),
      ),
    );
    rows.push(row([`${entry.id}`, formatAmount(entry.amount), '—', 'cancelled'], actions));
  }
  if (!rows.length) {
    const empty = el('td', 'Nothing is waiting.', { colSpan: 5 });
    const line = el('tr', '');
    line.append(empty);
    rows.push(line);
  }
  $('queue').replaceChildren(...rows);
}

function row(cells, actions) {
  const line = el('tr', '');
  for (const cell of cells) {
    const td = el('td', '');
    td.append(cell);
    line.append(td);
  }
  line.append(actions);
  return line;
}

function alarm(entries) {
  for (const entry of entries) {
    const text = `Queued withdrawal #${entry.id}: ${formatAmount(entry.remaining)} XLM`;
    if (window.Notification?.permission === 'granted') new Notification(text);
    log(`ALERT. ${text}.`);
  }
  document.title = `(${entries.length} new) Outflow guardian console`;
  const tone = audio.createOscillator();
  tone.connect(audio.destination);
  tone.start();
  tone.stop(audio.currentTime + 0.4);
}

let latest = 0;
async function refresh() {
  const request = ++latest;
  const watching = guard;
  try {
    const next = await chain.snapshot(watching);
    if (request !== latest) return;
    state = next;
    // Entries already there when we started watching are listed, not alerted.
    const fresh = seen ? newEntries(seen, state.pending) : [];
    seen = new Set([...(seen ?? []), ...state.pending.map((entry) => String(entry.id))]);
    if (alerts && fresh.length) alarm(fresh);
    $('status').textContent = `Live from ${short(watching)}. ${
      guardianKey() ? 'You hold this guard’s guardian demo key.' : 'Read-only: only this guard’s guardian can veto.'
    } Updated ${new Date().toLocaleTimeString()}.`;
    render();
  } catch (error) {
    if (request !== latest) return;
    $('status').textContent = `Could not read this guard: ${error.message}. Testnet may have been reset; the recorded run below does not depend on it.`;
  }
}

async function watch(id) {
  guard = id.trim();
  state = seen = undefined;
  $('guard').value = guard;
  $('stats').replaceChildren();
  $('queue').replaceChildren();
  drawn = undefined;
  $('status').textContent = 'Loading.';
  history.replaceState(null, '', `?guard=${encodeURIComponent(guard)}`);
  await refresh();
}

async function createSandbox(button) {
  button.disabled = true;
  try {
    const depositor = sdk.Keypair.random();
    const guardian = sdk.Keypair.random();
    log('Funding two demo keys with Friendbot.');
    await Promise.all([fund(depositor), fund(guardian)]);
    const token = sdk.Asset.native().contractId(sdk.Networks.TESTNET);
    const me = chain.addr(depositor.publicKey());
    const vault = await chain.deploy(depositor, recorded.wasm.vault, [
      me,
      chain.addr(token),
      chain.string('Sandbox XLM Vault'),
      chain.string('gXLM'),
    ]);
    log('Vault deployed.', vault.hash);
    const made = await chain.deploy(depositor, recorded.wasm.guard, [
      chain.addr(vault.value),
      chain.addr(guardian.publicKey()),
      sdk.xdr.ScVal.scvVec([chain.policy(token, 10n * STROOPS, 60, 60)]),
    ]);
    log('Guard deployed.', made.hash);
    const bound = await chain.call(depositor, vault.value, 'bind_guard', chain.addr(made.value));
    log('Guard bound to the vault.', bound.hash);
    const paid = await chain.call(depositor, vault.value, 'deposit', chain.i128(100n * STROOPS), me, me, me);
    log('Deposited 100 XLM.', paid.hash);
    localStorage.setItem(
      STORE,
      JSON.stringify({ depositor: depositor.secret(), guardian: guardian.secret(), vault: vault.value, guard: made.value }),
    );
    await watch(made.value);
  } catch (error) {
    log(`Sandbox failed: ${error.message}`);
  }
  button.disabled = false;
}

$('open').onsubmit = (event) => {
  event.preventDefault();
  watch($('guard').value);
};
$('recorded').onclick = () => watch(recorded.guard);
$('create').onclick = () => createSandbox($('create'));
$('forget').onclick = () => {
  localStorage.removeItem(STORE);
  log('Demo keys removed from this browser.');
  render();
};
document.querySelectorAll('[data-withdraw]').forEach((button) => {
  button.onclick = async () => {
    const saved = sandbox();
    const key = sdk.Keypair.fromSecret(saved.depositor);
    const me = chain.addr(key.publicKey());
    const amount = BigInt(button.dataset.withdraw);
    await act(button, `Withdraw ${amount} XLM`, () =>
      chain.call(key, saved.vault, 'withdraw', chain.i128(amount * STROOPS), me, me, me),
    );
  };
});
$('alerts').onclick = async () => {
  audio ??= new AudioContext();
  alerts = !alerts;
  if (alerts && window.Notification?.permission === 'default') await Notification.requestPermission();
  $('alerts').textContent = alerts ? 'Turn off alerts' : 'Turn on alerts';
  $('alertState').textContent = alerts
    ? `Alerts are on: a beep${window.Notification?.permission === 'granted' ? ' and a notification' : ''} for each new entry while this tab is open.`
    : 'Alerts are off.';
};

recorded = await (await fetch('testnet.json')).json();
$('recordedNote').textContent = `Run of ${recorded.recorded}, saved with this page, so it is listed even if the RPC has dropped the events.`;
$('history').replaceChildren(
  ...recorded.transactions.map((t) => {
    const item = el('li', `${t.step}: `);
    item.append(link('tx', t.hash));
    return item;
  }),
);
await watch(new URLSearchParams(location.search).get('guard') ?? recorded.guard);
setInterval(refresh, 8000);
setInterval(render, 1000);
