#!/usr/bin/env bash
set -e
cd ~/code/turbin3-wk5/core-staking
KEY=~/.config/solana/turbin3-class.json

# 1. Build (the same two commands as abuild)
anchor build --no-idl -- --tools-version v1.52
anchor idl build -o target/idl/core_staking.json -t target/types/core_staking.ts

# 2. Fresh Surfpool in the background, funded with the class key
pkill -f "surfpool start" || true
surfpool start --no-tui --no-deploy -y -k $KEY > /tmp/surfpool.log 2>&1 &
trap "pkill -f 'surfpool start'" EXIT

# 3. Wait until it answers (up to 60 seconds)
for i in $(seq 1 60); do
  solana cluster-version -u localhost >/dev/null 2>&1 && break
  sleep 1
done
solana balance -k $KEY -u localhost

# 4. Deploy + test
anchor test --skip-local-validator --skip-build
