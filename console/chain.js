// Reading and writing the guard and vault on Stellar Testnet. Used by the console
// (app.js) and the watcher (watch.mjs); the Stellar SDK is passed in by each.
export const RPC_URL = 'https://soroban-testnet.stellar.org';
export const STROOPS = 10_000_000n;
const MAX_SCAN = 200n;

export function formatAmount(stroops) {
  const value = BigInt(stroops);
  const fraction = (value % STROOPS).toString().padStart(7, '0').replace(/0+$/, '');
  return `${value / STROOPS}${fraction ? '.' + fraction : ''}`;
}

export function countdown(readyAt, now) {
  const left = Number(readyAt) - now;
  if (left <= 0) return 'ready to settle';
  const hours = Math.floor(left / 3600);
  const minutes = Math.floor((left % 3600) / 60);
  const seconds = left % 60;
  return [hours && `${hours}h`, (hours || minutes) && `${minutes}m`, `${seconds}s`].filter(Boolean).join(' ');
}

export function newEntries(seen, pending) {
  return pending.filter((entry) => !seen.has(String(entry.id)));
}

export function client(sdk, rpcUrl = RPC_URL) {
  const server = new sdk.rpc.Server(rpcUrl);
  const passphrase = sdk.Networks.TESTNET;
  // Simulations are never signed, so any well-formed source address will do.
  const nobody = sdk.Keypair.random().publicKey();

  const addr = (a) => new sdk.Address(a).toScVal();
  const u64 = (n) => sdk.nativeToScVal(BigInt(n), { type: 'u64' });
  const i128 = (n) => sdk.nativeToScVal(BigInt(n), { type: 'i128' });
  const string = (s) => sdk.nativeToScVal(s, { type: 'string' });

  const build = (source, operation) =>
    new sdk.TransactionBuilder(source, { fee: '1000000', networkPassphrase: passphrase })
      .addOperation(operation)
      .setTimeout(60)
      .build();

  async function read(contract, method, ...args) {
    const tx = build(new sdk.Account(nobody, '0'), new sdk.Contract(contract).call(method, ...args));
    const sim = await server.simulateTransaction(tx);
    if (sdk.rpc.Api.isSimulationError(sim)) throw new Error(`${method}: ${sim.error.split('\n')[0]}`);
    return sdk.scValToNative(sim.result.retval);
  }

  async function send(keypair, operation) {
    const source = await server.getAccount(keypair.publicKey());
    const tx = await server.prepareTransaction(build(source, operation));
    tx.sign(keypair);
    const sent = await server.sendTransaction(tx);
    if (sent.status === 'ERROR') throw new Error('the network rejected the transaction');
    const done = await server.pollTransaction(sent.hash, { attempts: 30 });
    if (done.status !== 'SUCCESS') throw new Error(`transaction ${done.status}: ${sent.hash}`);
    return { hash: sent.hash, value: done.returnValue && sdk.scValToNative(done.returnValue) };
  }

  const call = (keypair, contract, method, ...args) =>
    send(keypair, new sdk.Contract(contract).call(method, ...args));

  const deploy = (keypair, wasmHash, constructorArgs) =>
    send(
      keypair,
      sdk.Operation.createCustomContract({
        address: new sdk.Address(keypair.publicKey()),
        wasmHash: Uint8Array.from(wasmHash.match(/../g), (byte) => parseInt(byte, 16)),
        constructorArgs,
      }),
    );

  // A Soroban struct is a map with its field names in alphabetical order.
  const policy = (token, cap, windowSecs, reviewSecs) =>
    sdk.xdr.ScVal.scvMap(
      [
        ['cap', i128(cap)],
        ['review_secs', u64(reviewSecs)],
        ['token', addr(token)],
        ['window_secs', u64(windowSecs)],
      ].map(([key, val]) => new sdk.xdr.ScMapEntry({ key: sdk.xdr.ScVal.scvSymbol(key), val })),
    );

  /** Everything the console and watcher show about one guard. */
  async function snapshot(guard) {
    const [policies, nextId, guardian, controller] = await Promise.all(
      ['policies', 'next_id', 'guardian', 'controller'].map((method) => read(guard, method)),
    );
    const assets = await Promise.all(
      policies.map(async (p) => ({
        ...p,
        headroom: await read(guard, 'headroom', addr(p.token)),
        held: await read(p.token, 'balance', addr(guard)),
      })),
    );
    const first = nextId > MAX_SCAN ? nextId - MAX_SCAN : 1n;
    const ids = [];
    for (let id = first; id < nextId; id++) ids.push(id);
    const pending = (await Promise.all(ids.map((id) => read(guard, 'pending', u64(id))))).filter(Boolean);
    const open = new Set(pending.map((entry) => entry.id));
    const cancelled = (
      await Promise.all(
        ids
          .filter((id) => !open.has(id))
          .map(async (id) => {
            const record = await read(guard, 'returnable', u64(id));
            return record && { id, ...record };
          }),
      )
    ).filter(Boolean);
    return { guardian, controller, assets, pending, cancelled, nextId };
  }

  return { server, addr, u64, i128, string, read, call, deploy, policy, snapshot };
}
