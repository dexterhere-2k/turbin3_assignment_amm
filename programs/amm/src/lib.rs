use anchor_lang::prelude::*;

pub mod instructions;
pub mod state;
pub mod errors;

use instructions::*;

declare_id!("G1BHLxN1SFGiLkTpntTovgVFks22Wgd2How1PPbeSJ2r");

#[program]
pub mod amm {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>, seed: u64, fee: u16) -> Result<()> {
        instructions::initialize(ctx, seed, fee)
    }

    pub fn deposit(ctx: Context<Deposit>, amount_lp: u64, max_x: u64, max_y: u64) -> Result<()> {
        instructions::deposit(ctx, amount_lp, max_x, max_y)
    }

    pub fn withdraw(ctx: Context<Withdraw>, amount_lp: u64, min_x: u64, min_y: u64) -> Result<()> {
        instructions::withdraw(ctx, amount_lp, min_x, min_y)
    }

    pub fn swap(ctx: Context<Swap>, is_x: bool, amount_in: u64, min_out: u64) -> Result<()> {
        instructions::swap(ctx, is_x, amount_in, min_out)
    }
}
