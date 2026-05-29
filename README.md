# Solana AMM (Automated Market Maker)

A constant-product AMM built with Anchor on Solana. Supports liquidity provision, token swaps, and withdrawals with fee mechanics.

## Overview

This AMM uses the classic `x * y = k` invariant. Liquidity providers deposit token pairs and receive LP tokens. Traders swap between tokens paying a configurable fee, which accrues to LPs.

- **Model:** Constant product (`x * y = k`)
- **Fees:** Configurable per pool, in basis points (max 99.99%)
- **LP tokens:** Minted proportionally; first deposit = `sqrt(x * y)`
- **Slippage protection:** `max_x`/`max_y` ceilings on deposit, `min_out` floor on swap, `min_x`/`min_y` floors on withdraw

## Program ID

```
G1BHLxN1SFGiLkTpntTovgVFks22Wgd2How1PPbeSJ2r
```

## Instructions

| Instruction | Accounts | Parameters | Description |
|---|---|---|---|
| `initialize` | payer, mint_x, mint_y, config PDA, lp_mint PDA, vault_x/y ATAs | `seed: u64`, `fee: u16` | Creates a new AMM pool with two token mints |
| `deposit` | user, config, mints, lp_mint, vaults, user ATAs | `amount_lp: u64`, `max_x: u64`, `max_y: u64` | Adds liquidity; `amount_lp=0` for first deposit |
| `swap` | user, config, mints, vaults, user ATAs | `is_x: bool`, `amount_in: u64`, `min_out: u64` | Swap X→Y or Y→X with fee applied |
| `withdraw` | user, config, mints, lp_mint, vaults, user ATAs | `amount_lp: u64`, `min_x: u64`, `min_y: u64` | Burns LP tokens and returns proportional reserves |

## Errors

| Code | Name | Description |
|---|---|---|
| 6000 | `InvalidFee` | Fee >= 10,000 bps (>100%) |
| 6001 | `SlippageExceeded` | Deposit/swap/withdraw constraints not met |
| 6002 | `PoolLocked` | Pool is locked (reserved) |
| 6003 | `InsufficientLiquidity` | Pool has no reserves |
| 6004 | `InvalidAmount` | Zero or arithmetic overflow |

## PDA Seeds

| Account | Seeds |
|---|---|
| Config | `[b"config", seed.to_le_bytes()]` |
| LP Mint | `[b"lp", config.key()]` |
| Vault X / Y | ATA of config with each mint |

## Project Structure

```
amm/
├── programs/amm/
│   ├── src/
│   │   ├── lib.rs              # Program entry point
│   │   ├── errors.rs            # Custom error codes
│   │   ├── state/
│   │   │   └── config.rs        # AmmConfig account struct
│   │   └── instructions/
│   │       ├── initialize.rs    # Pool creation
│   │       ├── deposit.rs       # Add liquidity
│   │       ├── swap.rs          # Token exchange
│   │       └── withdraw.rs      # Remove liquidity
│   └── tests/
│       └── amm_litesvm.rs       # 27 integration tests
├── Anchor.toml
├── Cargo.toml
└── tests/
    └── amm.ts                   # TypeScript test skeleton
```

## Prerequisites

- [Rust](https://rustup.rs/) (toolchain 1.89.0+)
- [Solana CLI](https://docs.solana.com/cli/install) (>=1.18)
- [Anchor CLI](https://www.anchor-lang.com/docs/installation) (0.32.1)
- [Node.js](https://nodejs.org/) & [Yarn](https://yarnpkg.com/)

## Build

```bash
anchor build
```

## Test

```bash
anchor test
```

Runs 27 LiteSVM integration tests covering:

- Pool initialization (valid/invalid fees, duplicate seed)
- Deposits (first mint, proportional, slippage, zero amounts)
- Swaps (X→Y, Y→X, constant product, fee calculation, slippage, zero-fee pools)
- Withdrawals (proportional returns, slippage, full drain, insufficient LP)
- Fee accumulation over multiple trades

LiteSVM runs the program in-process without requiring a local test validator, making tests fast and deterministic.

## Deploy

Build optimized release:

```bash
anchor build
```

Deploy to devnet:

```bash
anchor deploy --provider.cluster devnet
```

Deploy to mainnet:

```bash
anchor deploy --provider.cluster mainnet
```

## License

ISC
