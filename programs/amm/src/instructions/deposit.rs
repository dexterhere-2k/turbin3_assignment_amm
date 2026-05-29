use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Mint, MintTo, Token, TokenAccount, Transfer},
};
use crate::state::AmmConfig;
use crate::errors::AmmError;

pub fn deposit(
    ctx: Context<Deposit>,
    amount_lp: u64,
    max_x: u64,
    max_y: u64,
) -> Result<()> {
    require!(max_x > 0 && max_y > 0, AmmError::InvalidAmount);

    let lp_supply = ctx.accounts.lp_mint.supply;
    let amount_x: u64;
    let amount_y: u64;
    let mint_lp: u64;

    if lp_supply == 0 {
        // First deposit: LP = sqrt(x * y)
        mint_lp = (max_x as u128)
            .checked_mul(max_y as u128)
            .map(|prod| (prod as f64).sqrt() as u64)
            .ok_or(AmmError::InvalidAmount)?;
        amount_x = max_x;
        amount_y = max_y;
    } else {
        // Subsequent deposit: proportional
        require!(amount_lp > 0, AmmError::InvalidAmount);
        let vault_x = ctx.accounts.vault_x.amount;
        let vault_y = ctx.accounts.vault_y.amount;

        amount_x = (amount_lp as u128)
            .checked_mul(vault_x as u128)
            .and_then(|v| v.checked_div(lp_supply as u128))
            .map(|v| v as u64)
            .ok_or(AmmError::InvalidAmount)?;

        amount_y = (amount_lp as u128)
            .checked_mul(vault_y as u128)
            .and_then(|v| v.checked_div(lp_supply as u128))
            .map(|v| v as u64)
            .ok_or(AmmError::InvalidAmount)?;

        require!(amount_x <= max_x && amount_y <= max_y, AmmError::SlippageExceeded);
        mint_lp = amount_lp;
    }

    // Transfer tokens to vaults
    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_x.to_account_info(),
                to: ctx.accounts.vault_x.to_account_info(),
                authority: ctx.accounts.user.to_account_info(),
            },
        ),
        amount_x,
    )?;

    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.user_y.to_account_info(),
                to: ctx.accounts.vault_y.to_account_info(),
                authority: ctx.accounts.user.to_account_info(),
            },
        ),
        amount_y,
    )?;

    // Mint LP tokens
    let seed_bytes = ctx.accounts.config.seed.to_le_bytes();
    let seeds = &[
        b"config",
        seed_bytes.as_ref(),
        &[ctx.accounts.config.bump],
    ];
    let signer_seeds = &[&seeds[..]];

    token::mint_to(
        CpiContext::new_with_signer(
            ctx.accounts.token_program.to_account_info(),
            MintTo {
                mint: ctx.accounts.lp_mint.to_account_info(),
                to: ctx.accounts.user_lp.to_account_info(),
                authority: ctx.accounts.config.to_account_info(),
            },
            signer_seeds,
        ),
        mint_lp,
    )?;

    Ok(())
}

#[derive(Accounts)]
pub struct Deposit<'info> {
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
        init_if_needed,
        payer = user,
        associated_token::mint = lp_mint,
        associated_token::authority = user,
    )]
    pub user_lp: Box<Account<'info, TokenAccount>>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}
