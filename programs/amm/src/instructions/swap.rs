use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token::{self, Mint, Token, TokenAccount, Transfer},
};
use crate::state::AmmConfig;
use crate::errors::AmmError;

pub fn swap(
    ctx: Context<Swap>,
    is_x: bool,
    amount_in: u64,
    min_out: u64,
) -> Result<()> {
    require!(amount_in > 0, AmmError::InvalidAmount);

    let vault_x = ctx.accounts.vault_x.amount;
    let vault_y = ctx.accounts.vault_y.amount;
    require!(vault_x > 0 && vault_y > 0, AmmError::InsufficientLiquidity);

    let (reserve_in, reserve_out) = if is_x {
        (vault_x, vault_y)
    } else {
        (vault_y, vault_x)
    };

    let fee = ctx.accounts.config.fee as u128;
    let dx_eff = (amount_in as u128)
        .checked_mul(10000 - fee)
        .and_then(|v| v.checked_div(10000))
        .ok_or(AmmError::InvalidAmount)?;

    let amount_out = (reserve_out as u128)
        .checked_mul(dx_eff)
        .and_then(|v| v.checked_div((reserve_in as u128).checked_add(dx_eff).unwrap()))
        .map(|v| v as u64)
        .ok_or(AmmError::InvalidAmount)?;

    require!(amount_out >= min_out, AmmError::SlippageExceeded);

    let seed_bytes = ctx.accounts.config.seed.to_le_bytes();
    let seeds = &[
        b"config",
        seed_bytes.as_ref(),
        &[ctx.accounts.config.bump],
    ];
    let signer_seeds = &[&seeds[..]];

    if is_x {
        token::transfer(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.user_x.to_account_info(),
                    to: ctx.accounts.vault_x.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            amount_in,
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
            amount_out,
        )?;
    } else {
        token::transfer(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.user_y.to_account_info(),
                    to: ctx.accounts.vault_y.to_account_info(),
                    authority: ctx.accounts.user.to_account_info(),
                },
            ),
            amount_in,
        )?;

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
            amount_out,
        )?;
    }

    Ok(())
}

#[derive(Accounts)]
pub struct Swap<'info> {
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

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}
