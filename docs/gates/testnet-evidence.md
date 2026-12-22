# Verified Stellar Testnet receipts

These are the three successful payouts-and-review rehearsal transactions. The official Testnet RPC and Horizon were used to verify the receipts and contract events. Local test output is separate.

```text
network: testnet
guard: CBJPPV3QB5XQUOB7UZAZ7IRWMHIJMRDG5EM277CTEFQHGXJJ3CZVNRKN
vault: CC6XK2THEISMO7MFH6VZU3QTPM53X4WWBWRBOQ2UG6IJWWEF7LEDSZF2
token: CBHY4RZXTD4RNEDDVHG2AOY3IEEDRS22KIFRETZMLUASIYWAW2S6QMYA
payout: c5d0d5097c4e69063e08e446e4668fef2c4566c85c2288348f92a24b26301048
queue: 43e6738439a0b06ec8c06a91a65109ce24b2a267d0065a8cbd309b4cedf3edba
cancel: 89fe9374438b31536399d800ef54bd7ec95110bb1cdc69669138a9b6dffc5253
guard_before: 100
guard_after: 90
recipient_delta: 10
pending_after: 0
custody_balance_check: verified
sac_and_guard_events: verified
```

## Read-only closing check · 2026-12-21

Each link below returned HTTP 200 from Stellar Testnet Horizon. In each returned transaction, the full hash matched the committed receipt and `successful` was true. The labels come from the original rehearsal.

| Rehearsal label | Official transaction | Ledger | Transaction time |
|---|---|---:|---|
| Payout | [c5d0d5097c4e…](https://horizon-testnet.stellar.org/transactions/c5d0d5097c4e69063e08e446e4668fef2c4566c85c2288348f92a24b26301048) | 6,338,171 | 2026-12-19 21:08:31 UTC |
| Queue | [43e6738439a0…](https://horizon-testnet.stellar.org/transactions/43e6738439a0b06ec8c06a91a65109ce24b2a267d0065a8cbd309b4cedf3edba) | 6,338,175 | 2026-12-19 21:08:51 UTC |
| Cancel | [89fe9374438b…](https://horizon-testnet.stellar.org/transactions/89fe9374438b31536399d800ef54bd7ec95110bb1cdc69669138a9b6dffc5253) | 6,338,179 | 2026-12-19 21:09:11 UTC |

These lookups establish that the three transactions were retrievable and successful when checked. The contract IDs, custody change (100 → 90), recipient gain (+10), events and empty pending queue are evidence from the original rehearsal, not balance or event queries repeated today. No new transaction was signed or sent; no deployment, account, wallet or funding operation was performed. This says nothing about current balances.

## Re-verification · 2026-12-22

Read-only calls against Testnet returned: guard token balance 90, recipient balance 10, `pending(1)` null, and the expected guardian and controller. `stellar contract fetch` of the deployed guard and vault, and a Wasm build from a fresh clone, both gave SHA-256 `6b3c8ad0…07` and `05e527e8…cb` as listed in the README. All six deploy, bind and rehearsal transaction links in the README resolved.

**Storage lifetime extended.** The entries were due to be archived around 2026-12-27, before the submission deadline. A throwaway Friendbot key extended them; no contract was redeployed and no state changed. Estimated at 5 s per ledger, the guard code now lasts to early March 2027 and the other six entries to June 2027. Transactions: [guard](https://stellar.expert/explorer/testnet/tx/589f18ea3e70df1c7479bb0092eaa113c1a29617b20c9b656b58c825013882d7), [vault](https://stellar.expert/explorer/testnet/tx/31c9161b7c78fbfaf8de7e9b54916121b3ea3c65fbbca5e4b08c1eca3eaf89ed), [token](https://stellar.expert/explorer/testnet/tx/54fafac286a91e1ea5120d114272af21b5dba08a09633032461f30736867bf0f), [vault code](https://stellar.expert/explorer/testnet/tx/15f8265f8955c1bc5363b4ddd03d02a79e7b5d3df250d436412790363d4d52ca), [guard state](https://stellar.expert/explorer/testnet/tx/0310a7dd5b99df2c4c521292964293892e122e3f754e8b94747063a329acfe4e), [guard balance](https://stellar.expert/explorer/testnet/tx/6f9fb90b9a05b16eeedf3b2e63dbb6bb9c492abbe6617a07b1e0e1e4a5717cbe), [guard code 1](https://stellar.expert/explorer/testnet/tx/badcc20cc3d1ac2dc5ead82dabeb53ad8ce8bdcafc2fde16e71b5b81f4f6dcab), [guard code 2](https://stellar.expert/explorer/testnet/tx/1f39645ebfb32de82a82c7f89c5eeeafc0e1c1db5b5ef358a679d6d769e7e426).

**Fresh live run.** `scripts/testnet-demo.sh` deployed a second guard and passed: [withdraw 10, paid](https://stellar.expert/explorer/testnet/tx/259f9de0ae93d443ada113d2c4164d5ff446aafa7aa3848d212d66731d606bf2), [withdraw 50, queued](https://stellar.expert/explorer/testnet/tx/9d4289598f3e6c0170d2830a4e6ba3c2363318617c9e5b441f85dac9beae3bf3), [guardian cancel](https://stellar.expert/explorer/testnet/tx/20b93c4b503fabaace5d6f13a60ce24a8b4ba7cf0b7145ca907791b8574a5e26), guard `CAYW3XLFQAOIBOTCHXUV4QKPHWHMKSIZLXQLHONUEUOG2RYOUHVCA5NQ`.

**Run shown in the demo video.** `scripts/testnet-demo.sh` from a fresh clone at `a46e3db`, 2026-12-22 13:07 UTC, passed: [withdraw 10, paid](https://stellar.expert/explorer/testnet/tx/7be83631e028e7de8ecee4a8fc4157e630a48ab4ca44cfb5eefc97ff219d08fa), [withdraw 50, queued](https://stellar.expert/explorer/testnet/tx/27fa7594d4c3e7f394d68899dc036ffe4a37320bb2e52d4f6a5edb76aeaf73b1), [guardian cancel](https://stellar.expert/explorer/testnet/tx/beb40827fa7b815e583010b729d8fc524284f3aced50e7b5a93ba92340cbed20), guard `CCWTXOYUFEMUCKP3LV7CXFRU4EZIU23FPN3RN6C7ZGVFWMYFLC5RDO7Q`. This third guard's storage was not extended; its transactions stay in history until a Testnet reset.

