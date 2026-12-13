# Core NFT Staking (Turbin3 Q4 2026, Week 5)

An Anchor program that stakes Metaplex Core NFTs without moving them out of the owner's wallet. Built from scratch for the Week 5 NFT Staking Core challenge.

Staking state lives on the NFT itself (Attributes plugin), the NFT is locked in place (FreezeDelegate plugin), and collection-wide stats live on the Collection account. There is no per-NFT stake account.

Program ID (localnet): `7wNJRa8MTCwyAZi7jPwdHygQsa3fs3BaiwFK2HrHRjfn`

## Challenge coverage

| Task | Instruction | Status |
| --- | --- | --- |
| 1.1 Claim rewards without unstaking | `claim_rewards` | Done, tested |
| 1.2 Burn-to-earn | `burn_staked_nft` | Done, tested |
| 1.3 Collection-level staking stats | `total_staked` attribute, updated in `stake` / `unstake` / `burn_staked_nft` | Done, tested |
| 2 Oracle plugin (optional) | Not attempted | |

## Instructions

| Instruction | What it does |
| --- | --- |
| `create_collection` | Creates a Core collection whose update authority is a program PDA, so only this program controls the NFTs in it |
| `mint_nft` | Mints a Core NFT into the collection |
| `initialize_config` | Creates the per-collection `Config` (reward rate, freeze period) and the rewards token mint, with `Config` as mint authority |
| `stake` | Writes `staked = true` and `staked_at = <timestamp>` to the NFT's Attributes, freezes the NFT, and adds 1 to the collection's `total_staked` |
| `unstake` | Requires the freeze period to have passed, pays whole days staked, resets the attributes, thaws the NFT, and subtracts 1 from `total_staked` |
| `claim_rewards` | Pays whole days staked so far while the NFT stays staked and frozen, then moves `staked_at` forward by the days paid |
| `burn_staked_nft` | Pays days staked plus a 100-day bonus, thaws the NFT, burns it, and subtracts 1 from `total_staked` |

## Accounts (PDAs)

| Account | Seeds | Purpose |
| --- | --- | --- |
| Update authority | `["update_authority", collection]` | Signs for the collection and its NFTs. Holds no data |
| Config | `["config", collection]` | `points_per_stake`, `freeze_period`, bumps. Mint authority for rewards |
| Rewards mint | `["rewards", config]` | SPL token mint, 6 decimals |

## Design decisions

**Escrowless staking.** The NFT never leaves the owner's wallet. On first stake the owner signs to add FreezeDelegate (an owner-managed plugin), but the plugin authority is set to the program's PDA, so only the program can thaw it.

**Claim math keeps partial days.** After a claim, `staked_at` becomes `old staked_at + days_paid × 86,400`, not "now". A user who has been staked 2 days and 20 hours is paid for 2 days, and the 20 hours carry forward. The same day can never be paid twice.

**Claiming restarts the freeze timer.** `unstake` checks the freeze period against `staked_at`, and claiming moves `staked_at` forward. After a claim, the owner must wait the freeze period again before unstaking. This is a known trade-off of keeping a single timestamp.

**Burn thaws first, then burns with the owner's signature.** A frozen Core asset cannot be burned, so `burn_staked_nft` thaws it (signed by the PDA) and then calls Core's `BurnV1` signed by the owner. Because the owner is present in the transaction, the BurnDelegate plugin is not needed. It would only be needed to burn on someone's behalf without their signature.

**The freeze period also guards the burn bonus.** `burn_staked_nft` keeps the freeze-period check so nobody can mint, stake and burn in one sitting to farm the 100-day bonus.

**Collection stats in one helper.** `utils::adjust_total_staked(delta)` creates the collection's Attributes plugin on first use, or updates the existing `total_staked` value while keeping any other collection attributes. The count cannot go below zero.

**Reward units.** Rewards are minted in raw units. With 6 decimals, `points_per_stake = 10_000_000` pays 10 tokens per staked day.

## Tests

`./test.sh` builds the program, starts a fresh Surfpool local network (clock reset, class keypair funded), deploys, and runs the full suite. Surfpool's `surfnet_timeTravel` is used to move the clock forward between steps.

Latest run, 11 passing:

| Step | Result |
| --- | --- |
| Create collection, mint, initialize config | Pass |
| Stake | Pass, `total_staked = 1` |
| Travel 8 days, claim | 80 tokens |
| Travel 8 more days, unstake | 160 tokens total, `total_staked = 0` |
| Re-stake the same NFT | Pass (exercises the "plugins already exist" path) |
| Travel 8 more days, burn | 1,240 tokens total (160 + (8 + 100) × 10). NFT account reduced to Core's 1-byte burned marker |

## Running it

Requirements: Anchor CLI 0.32.1 (via `avm`), Solana CLI, Node and Yarn, Surfpool.

```bash
yarn install
./test.sh
```

Edit `KEY` in `test.sh` to point at your own devnet/localnet keypair.

**Build note.** `mpl-core` pulls in dependencies that need Rust edition 2024, which the default Solana build tools for Anchor 0.32 do not support. `test.sh` builds with a newer toolchain and builds the IDL separately:

```bash
anchor build --no-idl -- --tools-version v1.52
anchor idl build -o target/idl/core_staking.json -t target/types/core_staking.ts
```

## Stack

Anchor 0.32.1, mpl-core 0.11, anchor-spl 0.32, Surfpool 1.6.

## Credit

Built from scratch, using Andreia Canadas's [nft-staking-core](https://github.com/AndreiaCanadas/nft-staking-core) as the reference implementation. The TypeScript test suite starts from her tests, extended for the challenge instructions.