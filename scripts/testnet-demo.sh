#!/usr/bin/env bash
# Deploy a fresh guarded SEP-56 vault on Stellar TESTNET and run the whole path:
# pay, queue, veto, queue, wait out the review delay, settle.
# Needs: bash, Rust (see rust-toolchain.toml) and Stellar CLI 30.0.1 on PATH. Takes about 4 minutes.
# Keys are new, Friendbot-funded throwaways in a temporary directory that is deleted on exit.
# No existing identity, account or secret is read.
# Optional: RECORD=path.json writes the addresses and transaction hashes there.
set -euo pipefail

cd "$(dirname "$0")/.."
export STELLAR_NETWORK=testnet
CFG=$(mktemp -d)
trap 'rm -rf "$CFG"' EXIT
s() { stellar --config-dir "$CFG" "$@"; }
TXS=""

# Run a signing command, print its transaction link, and keep its result in $OUT.
tx() {
  local label=$1
  shift
  if ! OUT=$(s "$@" 2>"$CFG/log"); then
    cat "$CFG/log" >&2
    exit 1
  fi
  local hash
  hash=$(sed -n 's/.*Signing transaction: \([0-9a-f]\{64\}\).*/\1/p' "$CFG/log" | tail -n 1)
  printf '%-28s https://stellar.expert/explorer/testnet/tx/%s\n' "$label" "$hash"
  TXS+="${TXS:+,}"$'\n'"    {\"step\": \"$label\", \"hash\": \"$hash\"}"
}
view() { s contract invoke --source-account deployer --send=no --id "$@" 2>/dev/null; }
XLM=10000000 # stroops

echo "== Building contracts"
stellar contract build >/dev/null 2>&1 || stellar contract build
WASM=target/wasm32v1-none/release

echo "== Creating throwaway Testnet accounts"
for name in deployer guardian depositor keeper; do
  s keys generate "$name" --fund >/dev/null 2>&1 || { echo "Friendbot funding failed for $name" >&2; exit 1; }
done
DEPLOYER=$(s keys address deployer)
GUARDIAN=$(s keys address guardian)
DEPOSITOR=$(s keys address depositor)
TOKEN=$(s contract id asset --asset native)

echo "== Deploying the vault and its guard (asset: native XLM; cap 10 XLM per 60 s; review 60 s)"
tx "deploy vault" contract deploy --source-account deployer --wasm "$WASM/guarded_vault.wasm" -- \
  --admin "$DEPLOYER" --asset "$TOKEN" --name "Guarded XLM Vault" --symbol gXLM
VAULT=$OUT
tx "deploy guard" contract deploy --source-account deployer --wasm "$WASM/outflow_guard.wasm" -- \
  --controller "$VAULT" --guardian "$GUARDIAN" \
  --policies "[{\"token\":\"$TOKEN\",\"cap\":\"$((10 * XLM))\",\"window_secs\":60,\"review_secs\":60}]"
GUARD=$OUT
tx "bind guard to vault" contract invoke --source-account deployer --id "$VAULT" -- bind_guard --guard "$GUARD"
tx "deposit 100 XLM" contract invoke --source-account depositor --id "$VAULT" -- \
  deposit --assets $((100 * XLM)) --receiver "$DEPOSITOR" --from "$DEPOSITOR" --operator "$DEPOSITOR"

withdraw() {
  tx "$1" contract invoke --source-account depositor --id "$VAULT" -- \
    withdraw --assets $(($2 * XLM)) --receiver "$DEPOSITOR" --owner "$DEPOSITOR" --operator "$DEPOSITOR"
}
echo "== Small withdrawal is paid; a large one is queued and the guardian vetoes it"
withdraw "withdraw 10 (paid)" 10
withdraw "withdraw 50 (queued #1)" 50
tx "guardian vetoes #1" contract invoke --source-account guardian --id "$VAULT" -- veto --id 1
echo "== Another one is queued and settled after the review delay"
withdraw "withdraw 8 (queued #2)" 8
echo "   waiting 75 s for the review delay and the rolling window"
sleep 75
tx "anyone settles #2" contract invoke --source-account keeper --id "$GUARD" -- settle --id 2
echo "== One entry is left open for the console to show"
withdraw "withdraw 30 (part queued #3)" 30

FIRST=$(view "$GUARD" -- pending --id 1)
SECOND=$(view "$GUARD" -- pending --id 2)
OPEN=$(view "$GUARD" -- pending --id 3)
HELD=$(view "$TOKEN" -- balance --id "$GUARD")
VAULT_HOLDS=$(view "$TOKEN" -- balance --id "$VAULT")
echo "== Result"
echo "vault: $VAULT"
echo "guard: $GUARD"
echo "vault holds $VAULT_HOLDS, guard holds $HELD stroops"
# Deposited 100; paid 10 + 8 + 2; 28 XLM stays queued in the guard; 52 stays in the vault.
[[ $FIRST == null && $SECOND == null && $OPEN == *'"remaining":"280000000"'* \
  && $HELD == '"280000000"' && $VAULT_HOLDS == '"520000000"' ]] || { echo "FAIL" >&2; exit 1; }

if [[ -n ${RECORD:-} ]]; then
  cat >"$RECORD" <<EOF
{
  "network": "testnet",
  "recorded": "$(date -u +%Y-%m-%dT%H:%MZ)",
  "vault": "$VAULT",
  "guard": "$GUARD",
  "token": "$TOKEN",
  "guardian": "$GUARDIAN",
  "depositor": "$DEPOSITOR",
  "transactions": [$TXS
  ]
}
EOF
  echo "wrote $RECORD"
fi
echo "PASS"
