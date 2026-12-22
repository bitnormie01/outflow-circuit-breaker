<!-- readme-schema: R2-contract-protocol v1 + event-overlay -->
# Outflow Circuit Breaker

A Soroban contract that holds a vault's tokens and caps how fast they can leave. A withdrawal above the rolling limit is not lost and not sent: the excess waits in a queue that a separate guardian can cancel.

**Status:** unaudited hackathon demo, deployed on Stellar **Testnet** only. No web UI; you verify it from a terminal or a block explorer.

[![Watch the narrated demo (2:29): pay, queue and cancel on Stellar Testnet](media/demo-thumbnail.png)](media/demo.mp4)

**[Watch the demo](media/demo.mp4)** (2:29, synthetic voice). Terminal scenes replay the real output of a run on 2026-12-22 with waiting removed; the explorer scenes are that run's transactions: [paid](https://stellar.expert/explorer/testnet/tx/7be83631e028e7de8ecee4a8fc4157e630a48ab4ca44cfb5eefc97ff219d08fa), [queued](https://stellar.expert/explorer/testnet/tx/27fa7594d4c3e7f394d68899dc036ffe4a37320bb2e52d4f6a5edb76aeaf73b1), [cancelled](https://stellar.expert/explorer/testnet/tx/beb40827fa7b815e583010b729d8fc524284f3aced50e7b5a93ba92340cbed20).

## Demo

The guard holds 100 units with a cap of 10 per window:

| Step | Paid now | Queued | Guard holds | Recipient has |
| --- | --- | --- | --- | --- |
| Operator withdraws 10 | 10 | 0 | 90 | 10 |
| Operator withdraws 50 | 0 | 50 | 90 | 10 |
| Guardian cancels the queued entry | 0 | 0 | 90 | 10 |

Three ways to check this, from cheapest to most complete:

| Check | How | You need |
| --- | --- | --- |
| Already on Testnet | [Explorer links and read-only commands](#contract-addresses) | A browser |
| Local test, no network | `cargo test --locked -p demo-vault --test money_shot -- --nocapture` | Rust |
| Fresh deployment on Testnet | `bash scripts/testnet-demo.sh` | Rust, Stellar CLI, network |

## What it does

**Problem.** A vault that can pay out its whole balance in one transaction loses everything to one bad transaction: a bug, or a stolen operator key.

**What the guard changes.** The vault keeps no funds. The guard holds them and enforces a rolling cap per token:

- Within the cap, the payment goes out immediately.
- Above the cap, the excess is reserved in a queue instead of reverting.
- A guardian can cancel a queued entry. After the review delay, anyone can settle it to its original recipient, still subject to the cap.

**Who it is for.** Teams building Soroban treasuries, payout services or vaults who can route every outflow through one custody contract and have someone able to react during the review delay.

**What is and is not new.** Rolling-limit circuit breakers are a known idea on other chains; this is a Soroban take on the one in [ERC-7265](https://github.com/ethereum/EIPs/pull/7265), not an implementation of that proposal. Our research before building (December 2026) found no drop-in Soroban guard that queues the excess for a guardian; OpenZeppelin's Stellar spending-limit policy covers smart accounts and rejects instead. That search was not exhaustive.

**What is real, mocked and unfinished:**

| Part | State |
| --- | --- |
| Guard contract: cap, queue, cancel, settle | Real. Tested locally and deployed on Testnet |
| Demo vault | A minimal stand-in: one operator, no user shares or accounting |
| Token | A synthetic Stellar Asset Contract (`OFLW`) with no value |
| Settlement after the review delay | Covered by local tests; not exercised in the Testnet run |
| Pause, key rotation, policy changes, upgrades, recovery of funds | Not built. All roles and limits are fixed at deployment |
| Web UI, monitoring, alerts, exploit detection | Not built |
| Integration with a live protocol | None |
| Audit | None |

## Quickstart

Install [rustup](https://rustup.rs) (on Windows, also the MSVC build tools it asks for). [`rust-toolchain.toml`](rust-toolchain.toml) selects Rust 1.91.1 and the `wasm32v1-none` target; rustup fetches them on first use. Then, from the repository root:

```sh
cargo test --locked -p demo-vault --test money_shot -- --nocapture
```

No account, key or environment variable is needed. The first run downloads the locked dependencies. Success ends with `3 passed; 0 failed`, after lines such as:

```text
local receipt 1/3: request=10 paid=10; events=sac.transfer,guard.paid; guard=90 recipient_delta=+10
local receipt 2/3: request=50 paid=0 queued=50 id=1 ready_at=1121; event=guard.queued
```

## Built at Stellar Hacks: Full Orbit

The contracts, tests, scripts and Testnet deployment were written during the submission period (December 2026). The code was written with AI coding assistants.


## Contract addresses

Network: **Stellar Testnet** (protocol 30, passphrase `Test SDF Network ; September 2015`).

| What | Address |
| --- | --- |
| Guard | [`CBJPPV3QB5XQUOB7UZAZ7IRWMHIJMRDG5EM277CTEFQHGXJJ3CZVNRKN`](https://stellar.expert/explorer/testnet/contract/CBJPPV3QB5XQUOB7UZAZ7IRWMHIJMRDG5EM277CTEFQHGXJJ3CZVNRKN) |
| Demo vault | [`CC6XK2THEISMO7MFH6VZU3QTPM53X4WWBWRBOQ2UG6IJWWEF7LEDSZF2`](https://stellar.expert/explorer/testnet/contract/CC6XK2THEISMO7MFH6VZU3QTPM53X4WWBWRBOQ2UG6IJWWEF7LEDSZF2) |
| Token (`OFLW` asset contract) | [`CBHY4RZXTD4RNEDDVHG2AOY3IEEDRS22KIFRETZMLUASIYWAW2S6QMYA`](https://stellar.expert/explorer/testnet/contract/CBHY4RZXTD4RNEDDVHG2AOY3IEEDRS22KIFRETZMLUASIYWAW2S6QMYA) |
| Recipient account | `GBO2UR7PUPK3IC5HOI7YLWB6KC5MZKNUUDHFBXIEGKUMKOLDBJK4C42W` |

Policy: cap 10 base units, window 600 s, review delay 600 s.

| Transaction (2026-12-19) | Hash |
| --- | --- |
| Deploy vault | [`ed3221f5…b34feb02e93`](https://stellar.expert/explorer/testnet/tx/ed3221f5fbb90d51ba3d796dbed8ef3016061101c91c8a5b705a1c34feb02e93) |
| Deploy guard | [`54b3b3f1…4ede0f43b9`](https://stellar.expert/explorer/testnet/tx/54b3b3f15731ccbb169310c69cb54878ef10ba755f30c4bc21ae5b4ede0f43b9) |
| Bind vault to guard | [`3384a4d5…2bc57c0a200`](https://stellar.expert/explorer/testnet/tx/3384a4d5eba532636250dc8cae213384736ecdcacaae6e74740d02bc57c0a200) |
| **Withdraw 10: paid** | [`c5d0d5097c4e69063e08e446e4668fef2c4566c85c2288348f92a24b26301048`](https://stellar.expert/explorer/testnet/tx/c5d0d5097c4e69063e08e446e4668fef2c4566c85c2288348f92a24b26301048) |
| **Withdraw 50: queued** | [`43e6738439a0b06ec8c06a91a65109ce24b2a267d0065a8cbd309b4cedf3edba`](https://stellar.expert/explorer/testnet/tx/43e6738439a0b06ec8c06a91a65109ce24b2a267d0065a8cbd309b4cedf3edba) |
| **Guardian cancels** | [`89fe9374438b31536399d800ef54bd7ec95110bb1cdc69669138a9b6dffc5253`](https://stellar.expert/explorer/testnet/tx/89fe9374438b31536399d800ef54bd7ec95110bb1cdc69669138a9b6dffc5253) |

### Check the current state yourself

These are read-only simulations: nothing is signed, so any existing Testnet account works as the source (here, the public address that deployed the demo).

```sh
stellar contract invoke --network testnet --send=no --source-account GBCZN5GO2EWTYV33THNSP24SGNUJRP4XCIYDAMADRJU3WRMXNSCKEMXN --id CBHY4RZXTD4RNEDDVHG2AOY3IEEDRS22KIFRETZMLUASIYWAW2S6QMYA -- balance --id CBJPPV3QB5XQUOB7UZAZ7IRWMHIJMRDG5EM277CTEFQHGXJJ3CZVNRKN
```

Expected `"90"`. For the queue entry:

```sh
stellar contract invoke --network testnet --send=no --source-account GBCZN5GO2EWTYV33THNSP24SGNUJRP4XCIYDAMADRJU3WRMXNSCKEMXN --id CBJPPV3QB5XQUOB7UZAZ7IRWMHIJMRDG5EM277CTEFQHGXJJ3CZVNRKN -- pending --id 1
```

Expected `null`. To confirm the deployed code is this source, compare the hashes that `stellar contract build` prints (see [Build & test](#build--test)) with the ones below. They matched from a fresh copy on x86_64 Windows and Linux; macOS is untested.

| Contract | Wasm SHA-256 |
| --- | --- |
| Guard | `6b3c8ad0a4294f6dbce79bf87a333ef35c2b51e2290b8183082f9f287c66ac07` |
| Demo vault | `05e527e8545e69e519b8af8b27fb6c851f4846c7a0ac5d4a97446fde8957eecb` |

Testnet is reset from time to time, which erases contracts and history. If these links are empty, run `bash scripts/testnet-demo.sh` for a new deployment.

## How it works

```text
operator ──withdraw──▶ demo vault ──request──▶ guard (holds the tokens)
                                                 ├─ within cap ──▶ recipient
                                                 └─ excess ──▶ queue entry
                                       guardian ──cancel──▶ entry removed
                          anyone, after review delay ──settle──▶ recipient (within cap)
```

| Guard function | Who can call it |
| --- | --- |
| `request(token, recipient, amount)` | The controller set at deployment (here, the vault) |
| `cancel(id)` | The guardian |
| `settle(id)` | Anyone, once the entry's review delay has passed |
| `pending(id)`, `controller()`, `guardian()` | Anyone (read-only) |

The window is split into 12 time buckets plus the current one, so the cap holds in any rolling window; capacity can return up to one bucket later than with exact payment history. Each token has its own budget, with at most 8 tokens and 32 open queue entries per token. The contract publishes `paid`, `queued`, `cancelled` and `settled` events.

To integrate, deploy your vault, deploy the guard with that vault as `controller`, move the protected funds to the guard, and call `request` for every payout. [`contracts/demo-vault/src/lib.rs`](contracts/demo-vault/src/lib.rs) is a complete example.

## Security notes

**Unaudited demonstration. Do not use it with real value.**

- **Only funds held by the guard are covered.** Anything the vault or another contract holds is outside the limit.
- **The cap slows a thief; it does not stop one.** A stolen operator key can still take up to the cap every window. There is no pause or key rotation, and the guardian can only cancel queued entries.
- **The guardian must act in time.** After the review delay anyone can settle an entry nobody cancelled.
- **The queue can be filled.** 32 open entries block further requests that would need queueing until some are cancelled or settled. Settlement is not FIFO and not automatic.
- **Tokens must be trusted asset contracts.** The guard cannot check this. An issuer with clawback or freeze rights can override a reservation.
- **Role separation is not proven on-chain.** Different addresses do not mean different people.
- **Storage expires on Stellar.** Contracts and records need their time-to-live extended (`stellar contract extend`) or restoring if archived. Restoration has only been tested with local snapshots.

## Build & test

Building Wasm also needs [Stellar CLI](https://developers.stellar.org/docs/tools/cli/install-cli) 30.0.1 ([release binary](https://github.com/stellar/stellar-cli/releases/tag/v30.0.1), or `cargo install --locked stellar-cli@30.0.1`). The Soroban SDK is pinned to 30.0.0.

```sh
cargo test --workspace --locked
(cd contracts/guard && stellar contract build)
(cd contracts/demo-vault && stellar contract build)
```

32 tests: 29 in the guard (authorization, window boundaries, queue limits, failed transfers, snapshot restoration) and 3 end-to-end with the vault. No credentials needed.

| Path | Contents |
| --- | --- |
| [`contracts/guard`](contracts/guard/src) | The guard and its tests |
| [`contracts/demo-vault`](contracts/demo-vault) | Example integrator and the end-to-end test |
| [`scripts/testnet-demo.sh`](scripts/testnet-demo.sh) | Deploy and run the scenario on Testnet |
| [`docs/gates/testnet-evidence.md`](docs/gates/testnet-evidence.md) | Receipts from the recorded run |

## Deploy

```sh
bash scripts/testnet-demo.sh
```

The script builds both contracts, creates four throwaway accounts funded by Friendbot, deploys a test asset, the vault and the guard, runs pay, queue and cancel, checks the balances and prints an explorer link for each transaction. It ends with `PASS` and takes a few minutes. It only targets Testnet, keeps its keys in a temporary directory and deletes them on exit. On Windows, run it in Git Bash.

## How to run

The one command that starts the demo, with no network or keys:

```sh
cargo test --locked -p demo-vault --test money_shot -- --nocapture
```

The same scenario live on Testnet (needs Stellar CLI 30.0.1):

```sh
bash scripts/testnet-demo.sh
```

There are no environment variables to set and no secrets to supply.

## License

[MIT](LICENSE).

