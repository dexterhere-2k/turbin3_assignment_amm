use anchor_lang::prelude::*;

#[account]
pub struct AmmConfig {
    pub seed: u64,
    pub fee: u16,
    pub mint_x: Pubkey,
    pub mint_y: Pubkey,
    pub bump: u8,
}

impl AmmConfig {
    pub const LEN: usize = 8 + 2 + 32 + 32 + 1;
}
