use anchor_lang::prelude::*;

#[error_code]
pub enum AmmError {
    #[msg("Invalid fee")]
    InvalidFee,
    #[msg("Slippage exceeded")]
    SlippageExceeded,
    #[msg("Pool locked")]
    PoolLocked,
    #[msg("Insufficient liquidity")]
    InsufficientLiquidity,
    #[msg("Invalid amount")]
    InvalidAmount,
}
