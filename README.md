# Outflow Circuit Breaker

A rate limit for money leaving a Stellar vault. Withdrawals inside a rolling cap are paid at once. Anything above it waits in a queue that a guardian can veto, and a veto gives the owner their vault shares back.

**Status:** unaudited hackathon code, Stellar **Testnet** only.

**Live guardian console (Testnet, read-only without a wallet):** https://bitnormie01.github.io/outflow-circuit-breaker/

[![Watch the narrated demo (2:36): pay, queue, veto and settle on Stellar Testnet](media/demo-thumbnail.png)](media/demo.mp4)

**[Watch the demo](media/demo.mp4)** (2:36, synthetic voice): stills from a real run in headless Chrome, with the waiting cut.

## The problem

A tokenized vault can pay out everything it holds in one transaction. If a bug in its share accounting or a stolen key is behind that transaction, there is no moment at which anyone can stop it.

On 22 February 2026 a lending pool on Stellar's Blend protocol was drained through a manipulated oracle price (write-ups by [BlockSec](https://blocksec.com/blog/yieldblox-dao-incident-on-stellar-oracle-misconfiguration-enabled-a-10m-drain) and [Halborn](https://www.halborn.com/blog/post/explained-the-yieldblox-hack-february-2026)). That was a borrow from a lending pool, not a vault withdrawal, and this project has not been integrated with Blend: it is evidence that fast drains happen on Stellar, not that this code would have stopped that one. On Ethereum, a standard for halting outflows above a threshold has been proposed as [ERC-7265](https://ethereum-magicians.org/t/eip-7265-circuit-breaker-standard/14909).

**Who it is for:** teams shipping a [SEP-56](https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0056.md) vault or a treasury on Soroban that has someone who can respond within a review delay. **Nobody has asked us for this.** We have no users, pilots or interviews.

## What you get

| Piece | What it does |
| --- | --- |
| [`contracts/guard`](contracts/guard/src) | Holds queued money, enforces a rolling cap per token, lets the guardian veto |
| [`contracts/vault`](contracts/vault/src/lib.rs) | A SEP-56 vault built on [OpenZeppelin's `FungibleVault`](https://github.com/OpenZeppelin/stellar-contracts/tree/239b89c85c515e72a8c9f9c29d59a48381e583f3/packages/tokens/src/vault), with `withdraw` and `redeem` routed through the guard |
| [`console/`](console) | Static web page: queue, countdowns, veto and settle, browser alerts, and a one-click Testnet sandbox |
| [`console/watch.mjs`](console/watch.mjs) | Sends each newly queued withdrawal to a Slack, Discord or other webhook |

```text
owner ─withdraw/redeem─▶ vault ─assets─▶ guard ─┬─ within cap ─▶ receiver
                        (burns shares)          └─ excess ─▶ queue
                                    guardian veto ─▶ assets back to vault, shares back to owner
                                    after the delay, anyone ─settle─▶ receiver (still within cap)
```

## How to run

**The console, in a browser, no wallet and no build** (Node 22.12 or later only serves the files):

```sh
node console/serve.mjs      # then open http://localhost:8080
```

It opens read-only on the recorded Testnet deployment. Press **Create my sandbox** to deploy your own vault and guard with throwaway keys generated in the page (takes under a minute), then withdraw 10 XLM (paid), withdraw 50 (queued), and veto it, or wait 60 seconds and settle it.

**Tests** ([rustup](https://rustup.rs) picks up the pinned toolchain; the first run fetches OpenZeppelin from GitHub):

```sh
cargo test --locked
(cd console && npm ci && npm test)
```

**The whole path on Testnet from your machine** (Git Bash on Windows; needs [Stellar CLI](https://developers.stellar.org/docs/tools/cli/install-cli) 30.0.1; about 4 minutes; uses its own throwaway keys):

```sh
bash scripts/testnet-demo.sh
```

**Alerts:**

```sh
cd console && npm ci
WEBHOOK_URL=https://your-webhook node watch.mjs <guard-contract-id>
```

No secrets or environment variables are required.

## Check it on Testnet

Vault [`CB6UNS5TDAWI2FYXQVWIMHXOF6M6P5LLQU6CQ3QJAFJEOTXMYY6GAQDI`](https://stellar.expert/explorer/testnet/contract/CB6UNS5TDAWI2FYXQVWIMHXOF6M6P5LLQU6CQ3QJAFJEOTXMYY6GAQDI) and guard [`CC4JEAPMFGT3WG3VLADQ6HAOQA5MUFBE5ZE7JGJJBLC5DPGNEH6DYGBX`](https://stellar.expert/explorer/testnet/contract/CC4JEAPMFGT3WG3VLADQ6HAOQA5MUFBE5ZE7JGJJBLC5DPGNEH6DYGBX), asset native XLM, cap 10 XLM per 60 s, review delay 60 s. Recorded 2026-12-22T22:10Z.

| Step | Transaction |
| --- | --- |
| deploy vault | [`2fec46abb8de…`](https://stellar.expert/explorer/testnet/tx/2fec46abb8de4e5535a4a891706f3e13a12502331607a91d42518c96a20b5929) |
| deploy guard | [`1bef94576f15…`](https://stellar.expert/explorer/testnet/tx/1bef94576f15605a90c5945778df9869d14459a1c334d55222859edadccd6c1e) |
| bind guard to vault | [`b24a153a31ea…`](https://stellar.expert/explorer/testnet/tx/b24a153a31ea612ab0a3d507113656d84938ee2e56ccb8016974b8696dde7762) |
| deposit 100 XLM | [`0ac2d12d80d9…`](https://stellar.expert/explorer/testnet/tx/0ac2d12d80d980767e25498422f8c54ebe478a01628a9a885efc477ee865781c) |
| withdraw 10 (paid) | [`ba358d8c7317…`](https://stellar.expert/explorer/testnet/tx/ba358d8c7317ba57be6cae7c572b5c54085ed55d7901f71528e82cbca0b082bb) |
| withdraw 50 (queued #1) | [`3b23745aeb7e…`](https://stellar.expert/explorer/testnet/tx/3b23745aeb7ea7a891092716f608d5f98527619c8b0a7afb28e1a8394f50d335) |
| guardian vetoes #1 | [`74fae9a02fa2…`](https://stellar.expert/explorer/testnet/tx/74fae9a02fa27340d9cc10dc52f3ab142442f4107cadd4eb46cc8e74ab979c4b) |
| withdraw 8 (queued #2) | [`05b853519650…`](https://stellar.expert/explorer/testnet/tx/05b853519650d14f5af9435589adedd514d9ef7d3488dbf12c038abc2fcd3c18) |
| anyone settles #2 | [`7c54c198e204…`](https://stellar.expert/explorer/testnet/tx/7c54c198e2048a0666642eda5415cbcdf776f557f1fbac84c7e7056b7e599035) |
| withdraw 30 (part queued #3) | [`0359e41febec…`](https://stellar.expert/explorer/testnet/tx/0359e41febecad45450ff3e3a3e182c65fc37a6b3b0d181ae4aa2427e6bc8209) |

The last step leaves 28 XLM queued on purpose. Read it (nothing is signed; any funded Testnet account can be the source):

```sh
stellar contract invoke --network testnet --send=no --source-account GBCZN5GO2EWTYV33THNSP24SGNUJRP4XCIYDAMADRJU3WRMXNSCKEMXN --id CC4JEAPMFGT3WG3VLADQ6HAOQA5MUFBE5ZE7JGJJBLC5DPGNEH6DYGBX -- pending --id 3
```

Settling is open to anyone, so a visitor may have settled part of it since. The transactions above do not change.

The deployed Wasm is what this source builds with `stellar contract build` (SHA-256 guard `1fbab67048b038df38abaae4f3bc0bcd46e20b493fe150f25ffed208576856e6`, vault `471bdbd1577fc2409750c9a3c0a399a23b9ad17e0f3d3523ba9ef8036916a436`; checked on x86_64 Windows).

## Integrating your own vault

The change from a plain OpenZeppelin vault is one function, [`pay_through_guard`](contracts/vault/src/lib.rs): the usual `Vault::withdraw_internal` burns the shares and sends the assets to the **guard** instead of the receiver, then the vault calls `guard.request(asset, receiver, assets)` and remembers the owner of any queued entry. Add `veto` and `restore` to give shares back. Deploy the vault, deploy the guard with the vault as `controller`, then call `bind_guard` once.

A contract that is not a vault can use the guard alone: transfer the amount to the guard and call `request` in the same transaction, and call `reclaim(id)` to take back a vetoed amount.

## Storage lifetime

Soroban storage expires unless extended. Every write extends the guard's and vault's instance (and code), asset records, queue entries and claims to 120 days once less than 90 remain, far beyond the longest review delay (7 days). `keep_alive(ids)` lets anyone extend them without a withdrawal, which matters for a quiet vault. A persistent entry that is archived anyway is not deleted: the network's restoration brings it back ([state archival](https://developers.stellar.org/docs/learn/fundamentals/contract-development/storage/state-archival)); that path is not exercised by these tests.

## Limits you should know

- **The cap slows a thief; it does not stop one.** Up to the cap still leaves every window.
- **A veto returns the shares to their owner.** If the owner's key is stolen, or a bug created the shares, the attacker can ask again. There is no freeze, pause, key rotation or upgrade.
- **The guardian must act within the review delay.** After it, anyone can settle.
- **Not a drop-in for callers that expect full payment.** `withdraw` burns all the shares and returns as SEP-56 does, but the receiver may get only part now. A contract calling this vault must handle that. `max_withdraw` includes amounts that would queue.
- **The cap is shared by all depositors** and is a fixed amount set at deployment, not a percentage of the balance.
- **The queue holds 32 open entries per token.** A depositor can fill it with small over-cap requests and block others' over-cap withdrawals until entries are vetoed or settled.
- **Only withdrawals through `withdraw` and `redeem` are covered**, and only tokens you trust: an issuer with clawback can override a reservation.
- **Concurrent transactions** can make a withdrawal fail if the queue changed after it was simulated; retry it.
- The console's sandbox keys sit in browser local storage. The console has no wallet-extension signing; a real guardian would sign `veto` with the Stellar CLI or add a wallet.
- OpenZeppelin is pinned to an unreleased commit on its main branch, because its releases still target soroban-sdk 28. **Neither it at that commit nor this code has been audited.**

## Similar work

[Sluice](https://github.com/n0rv-TvT/sluice), another entry in this hackathon (published 18 December 2026), is also a Soroban outflow breaker with escrow and a guardian, and it has things this project does not: a limit that scales with the protocol's balance, a trip-and-cooldown state, an admin who can freeze and refund claims, a budgeted smart account, and a replay of the Blend drain. Its README describes its dashboard as read-only with no alerting (checked 23 December 2026; we did not run it).

What differs here: the guard is wired into a standard OpenZeppelin SEP-56 vault so a veto restores the owner's shares; the console can veto and settle, and alerts; and there is no admin who can raise limits or move queued money, which is safer against a compromised team key and less flexible.

OpenZeppelin's smart-account spending limit on Stellar rejects a payment over the limit and does not queue it; it protects an account, not a vault.

## Built at Stellar Hacks: Full Orbit

Written during the submission period (December 2026) with AI coding assistants. [MIT](LICENSE).
