use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Burn, Mint, Token, TokenAccount, Transfer},
};
use crate::state::AmmConfig;
use crate::errors::AmmError;

pub fn withdraw(
    ctx: Context<Withdraw>,
    amount_lp: u64,
    min_x: u64,
    min_y: u64,
) -> Result<()> {
    require!(amount_lp > 0, AmmError::InvalidAmount);

    let lp_supply = ctx.accounts.lp_mint.supply;
    require!(lp_supply > 0, AmmError::InsufficientLiquidity);

    let vault_x = ctx.accounts.vault_x.amount;
    let vault_y = ctx.accounts.vault_y.amount;

    let amount_x = (amount_lp as u128)
        .checked_mul(vault_x as u128)
        .and_then(|v| v.checked_div(lp_supply as u128))
        .map(|v| v as u64)
        .ok_or(AmmError::InvalidAmount)?;

    let amount_y = (amount_lp as u128)
        .checked_mul(vault_y as u128)
        .and_then(|v| v.checked_div(lp_supply as u128))
        .map(|v| v as u64)
        .ok_or(AmmError::InvalidAmount)?;

    require!(amount_x >= min_x && amount_y >= min_y, AmmError::SlippageExceeded);

    let seed_bytes = ctx.accounts.config.seed.to_le_bytes();
    let seeds = &[
        b"config",
        seed_bytes.as_ref(),
        &[ctx.accounts.config.bump],
    ];
    let signer_seeds = &[&seeds[..]];

    // Burn LP tokens
    token::burn(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Burn {
                mint: ctx.accounts.lp_mint.to_account_info(),
                from: ctx.accounts.user_lp.to_account_info(),
                authority: ctx.accounts.user.to_account_info(),
            },
        ),
        amount_lp,
    )?;

    // Transfer tokens from vaults to user
    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_x.to_account_info(),
                to: ctx.accounts.user_x.to_account_info(),
                authority: ctx.accounts.config.to_account_info(),
            },
            signer_seeds,
        ),
        amount_x,
    )?;

    token::transfer(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_y.to_account_info(),
                to: ctx.accounts.user_y.to_account_info(),
                authority: ctx.accounts.config.to_account_info(),
            },
            signer_seeds,
        ),
        amount_y,
    )?;

    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub user: Signer<'info>,

    #[account(
        seeds = [b"config", config.seed.to_le_bytes().as_ref()],
        bump = config.bump,
    )]
    pub config: Box<Account<'info, AmmConfig>>,

    pub mint_x: Box<Account<'info, Mint>>,
    pub mint_y: Box<Account<'info, Mint>>,

    #[account(
        mut,
        seeds = [b"lp", config.key().as_ref()],
        bump
    )]
    pub lp_mint: Box<Account<'info, Mint>>,

    #[account(
        mut,
        associated_token::mint = mint_x,
        associated_token::authority = config,
    )]
    pub vault_x: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = mint_y,
        associated_token::authority = config,
    )]
    pub vault_y: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = mint_x,
        associated_token::authority = user,
    )]
    pub user_x: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = mint_y,
        associated_token::authority = user,
    )]
    pub user_y: Box<Account<'info, TokenAccount>>,

    #[account(
        mut,
        associated_token::mint = lp_mint,
        associated_token::authority = user,
    )]
    pub user_lp: Box<Account<'info, TokenAccount>>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}
