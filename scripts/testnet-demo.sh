#!/usr/bin/env bash
# Deploy a fresh guard and demo vault on Stellar TESTNET and run pay -> queue -> cancel.
# Needs: bash, Rust (see rust-toolchain.toml) and Stellar CLI 30.0.1 on PATH.
# Keys are new, Friendbot-funded throwaways kept in a temporary directory that is
# deleted on exit. No existing identity, account or secret is read.
set -euo pipefail

cd "$(dirname "$0")/.."
export STELLAR_NETWORK=testnet
CFG=$(mktemp -d)
trap 'rm -rf "$CFG"' EXIT
s() { stellar --config-dir "$CFG" "$@"; }

# Run a signing command, show its transaction link, and keep its result in $OUT.
tx() {
  local label=$1
  shift
  if ! OUT=$(s "$@" 2>"$CFG/log"); then
    cat "$CFG/log" >&2
    exit 1
  fi
  local hash
  hash=$(sed -n 's/.*Signing transaction: \([0-9a-f]\{64\}\).*/\1/p' "$CFG/log" | tail -n 1)
  printf '%-22s https://stellar.expert/explorer/testnet/tx/%s\n' "$label" "$hash"
}

echo "== Building contracts"
(cd contracts/guard && stellar contract build >/dev/null 2>&1)
(cd contracts/demo-vault && stellar contract build >/dev/null 2>&1)
WASM=target/wasm32v1-none/release

echo "== Creating throwaway Testnet accounts"
for name in operator guardian issuer recipient; do
  s keys generate "$name" --fund >/dev/null 2>&1 || { echo "Friendbot funding failed for $name" >&2; exit 1; }
done
OPERATOR=$(s keys address operator)
GUARDIAN=$(s keys address guardian)
ISSUER=$(s keys address issuer)
RECIPIENT=$(s keys address recipient)

echo "== Deploying a test asset, the vault and the guard"
tx "recipient trustline" tx new change-trust --source-account recipient --line "OFLW:$ISSUER"
tx "asset contract" contract asset deploy --source-account issuer --asset "OFLW:$ISSUER"
TOKEN=$OUT
tx "vault deploy" contract deploy --source-account operator --wasm "$WASM/demo_vault.wasm" -- --operator "$OPERATOR"
VAULT=$OUT
tx "guard deploy" contract deploy --source-account operator --wasm "$WASM/outflow_guard.wasm" -- \
  --controller "$VAULT" --guardian "$GUARDIAN" \
  --policies "[{\"token\":\"$TOKEN\",\"cap\":\"10\",\"window_secs\":600,\"review_secs\":600}]"
GUARD=$OUT
tx "mint 100 to guard" contract invoke --source-account issuer --id "$TOKEN" -- mint --to "$GUARD" --amount 100
tx "bind guard" contract invoke --source-account operator --id "$VAULT" -- bind_guard --guard "$GUARD"

echo "== Cap is 10 base units per 600 s"
tx "withdraw 10 (paid)" contract invoke --source-account operator --id "$VAULT" -- \
  withdraw --token "$TOKEN" --recipient "$RECIPIENT" --amount 10
echo "  result: $OUT"
tx "withdraw 50 (queued)" contract invoke --source-account operator --id "$VAULT" -- \
  withdraw --token "$TOKEN" --recipient "$RECIPIENT" --amount 50
echo "  result: $OUT"
tx "guardian cancels" contract invoke --source-account guardian --id "$GUARD" -- cancel --id 1
echo "  released: $OUT"

view() { s contract invoke --source-account operator --send=no --id "$@" 2>/dev/null; }
GUARD_BALANCE=$(view "$TOKEN" -- balance --id "$GUARD")
RECIPIENT_BALANCE=$(view "$TOKEN" -- balance --id "$RECIPIENT")
PENDING=$(view "$GUARD" -- pending --id 1)

echo "== Result"
echo "guard:     $GUARD"
echo "vault:     $VAULT"
echo "token:     $TOKEN"
echo "guard balance:     $GUARD_BALANCE (expected \"90\")"
echo "recipient balance: $RECIPIENT_BALANCE (expected \"10\")"
echo "queue entry 1:     $PENDING (expected null)"
[[ $GUARD_BALANCE == '"90"' && $RECIPIENT_BALANCE == '"10"' && $PENDING == null ]] || { echo "FAIL" >&2; exit 1; }
echo "PASS"
