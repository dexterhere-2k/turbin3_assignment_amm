/// LiteSVM integration tests for the anchor-amm program.
///
/// Run after `anchor build`:
///   cargo test -p amm --test amm_litesvm
use litesvm::LiteSVM;
use sha2::{Digest, Sha256};
use solana_sdk::{
    instruction::{AccountMeta, Instruction, InstructionError},
    program_pack::Pack,
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    system_instruction, system_program,
    transaction::{Transaction, TransactionError},
};
use spl_associated_token_account::{
    get_associated_token_address,
    instruction::create_associated_token_account,
};
use spl_token::state::{Account as SplTokenAccount, Mint as SplMint};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

const PROGRAM_ID: Pubkey = amm::ID;
const TOKEN_PROGRAM_ID: Pubkey = spl_token::ID;

/// Anchor error codes (6000 + enum index order in errors.rs)
const ERR_INVALID_FEE: u32 = 6000;
const ERR_SLIPPAGE_EXCEEDED: u32 = 6001;
#[allow(dead_code)]
const ERR_POOL_LOCKED: u32 = 6002;
const ERR_INSUFFICIENT_LIQUIDITY: u32 = 6003;
const ERR_INVALID_AMOUNT: u32 = 6004;

// ---------------------------------------------------------------------------
// Test fixture
// ---------------------------------------------------------------------------

struct Amm {
    svm: LiteSVM,
    payer: Keypair,
    mint_x: Pubkey,
    mint_y: Pubkey,
    seed: u64,
    // derived
    config: Pubkey,
    lp_mint: Pubkey,
    vault_x: Pubkey,
    vault_y: Pubkey,
    // user ATAs
    user_x: Pubkey,
    user_y: Pubkey,
    user_lp: Pubkey,
}

impl Amm {
    fn new(seed: u64, fee: u16) -> Self {
        let mut svm = LiteSVM::new();

        // Load the compiled program
        let so_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/deploy/amm.so"
        );
        svm.add_program_from_file(PROGRAM_ID, so_path)
            .expect("failed to load amm.so — run `anchor build` first");

        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();

        // Create two mints
        let mint_x = create_mint(&mut svm, &payer, 6);
        let mint_y = create_mint(&mut svm, &payer, 6);

        // Derive pool PDAs
        let (config, _) = derive_config(seed);
        let (lp_mint, _) = derive_lp_mint(config);
        let vault_x = get_associated_token_address(&config, &mint_x);
        let vault_y = get_associated_token_address(&config, &mint_y);

        // Create user ATAs and fund them
        let user_x = create_ata(&mut svm, &payer, payer.pubkey(), mint_x);
        let user_y = create_ata(&mut svm, &payer, payer.pubkey(), mint_y);
        mint_tokens(&mut svm, &payer, mint_x, user_x, 1_000_000_000);
        mint_tokens(&mut svm, &payer, mint_y, user_y, 1_000_000_000);

        // user_lp is created by init_if_needed on first deposit
        let user_lp = get_associated_token_address(&payer.pubkey(), &lp_mint);

        // Initialize pool
        let ix = ix_initialize(payer.pubkey(), mint_x, mint_y, seed, fee);
        send_tx(&mut svm, &[ix], &payer);

        Self {
            svm,
            payer,
            mint_x,
            mint_y,
            seed,
            config,
            lp_mint,
            vault_x,
            vault_y,
            user_x,
            user_y,
            user_lp,
        }
    }

    fn deposit(&mut self, amount_lp: u64, max_x: u64, max_y: u64) {
        let ix = ix_deposit(
            self.payer.pubkey(),
            self.config,
            self.mint_x,
            self.mint_y,
            self.lp_mint,
            self.vault_x,
            self.vault_y,
            self.user_x,
            self.user_y,
            self.user_lp,
            amount_lp,
            max_x,
            max_y,
        );
        send_tx(&mut self.svm, &[ix], &self.payer);
    }

    fn try_deposit(
        &mut self,
        amount_lp: u64,
        max_x: u64,
        max_y: u64,
    ) -> Result<(), TransactionError> {
        let ix = ix_deposit(
            self.payer.pubkey(),
            self.config,
            self.mint_x,
            self.mint_y,
            self.lp_mint,
            self.vault_x,
            self.vault_y,
            self.user_x,
            self.user_y,
            self.user_lp,
            amount_lp,
            max_x,
            max_y,
        );
        try_tx(&mut self.svm, &[ix], &self.payer)
    }

    fn try_swap(
        &mut self,
        is_x: bool,
        amount_in: u64,
        min_out: u64,
    ) -> Result<(), TransactionError> {
        let ix = ix_swap(
            self.payer.pubkey(),
            self.config,
            self.mint_x,
            self.mint_y,
            self.vault_x,
            self.vault_y,
            self.user_x,
            self.user_y,
            is_x,
            amount_in,
            min_out,
        );
        try_tx(&mut self.svm, &[ix], &self.payer)
    }

    fn swap(&mut self, is_x: bool, amount_in: u64, min_out: u64) {
        self.try_swap(is_x, amount_in, min_out).unwrap();
    }

    fn try_withdraw(
        &mut self,
        amount_lp: u64,
        min_x: u64,
        min_y: u64,
    ) -> Result<(), TransactionError> {
        let ix = ix_withdraw(
            self.payer.pubkey(),
            self.config,
            self.mint_x,
            self.mint_y,
            self.lp_mint,
            self.vault_x,
            self.vault_y,
            self.user_x,
            self.user_y,
            self.user_lp,
            amount_lp,
            min_x,
            min_y,
        );
        try_tx(&mut self.svm, &[ix], &self.payer)
    }

    fn withdraw(&mut self, amount_lp: u64, min_x: u64, min_y: u64) {
        self.try_withdraw(amount_lp, min_x, min_y).unwrap();
    }

    fn token_balance(&self, ata: Pubkey) -> u64 {
        token_balance(&self.svm, ata)
    }
}

// ---------------------------------------------------------------------------
// Happy-path tests
// ---------------------------------------------------------------------------

#[test]
fn test_initialize_stores_correct_state() {
    // Pool already initialized inside Amm::new; just verify on-chain state.
    let amm = Amm::new(1, 30);
    // Config must exist (non-zero lamports)
    assert!(amm.svm.get_account(&amm.config).is_some());
    // LP mint must exist
    assert!(amm.svm.get_account(&amm.lp_mint).is_some());
    // Vaults must exist
    assert!(amm.svm.get_account(&amm.vault_x).is_some());
    assert!(amm.svm.get_account(&amm.vault_y).is_some());
}

#[test]
fn test_deposit_first_mints_sqrt_of_product() {
    let mut amm = Amm::new(10, 30);

    let max_x: u64 = 100_000_000;
    let max_y: u64 = 400_000_000;
    amm.deposit(0, max_x, max_y);

    // LP = floor(sqrt(100_000_000 * 400_000_000)) = 200_000_000
    let expected_lp = integer_sqrt((max_x as u128) * (max_y as u128));
    assert_eq!(amm.token_balance(amm.user_lp), expected_lp);
    assert_eq!(amm.token_balance(amm.vault_x), max_x);
    assert_eq!(amm.token_balance(amm.vault_y), max_y);
}

#[test]
fn test_deposit_subsequent_is_proportional() {
    let mut amm = Amm::new(11, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // first deposit → 200_000_000 LP

    let lp_supply: u128 = 200_000_000;
    let vault_x: u128 = 100_000_000;
    let vault_y: u128 = 400_000_000;
    let lp_to_mint: u64 = 20_000_000; // 10% of supply

    // Expected proportional amounts
    let expected_x = (lp_to_mint as u128 * vault_x / lp_supply) as u64; // 10_000_000
    let expected_y = (lp_to_mint as u128 * vault_y / lp_supply) as u64; // 40_000_000

    let x_before = amm.token_balance(amm.user_x);
    let y_before = amm.token_balance(amm.user_y);
    let lp_before = amm.token_balance(amm.user_lp);

    amm.deposit(lp_to_mint, 10_000_000, 40_000_000);

    assert_eq!(x_before - amm.token_balance(amm.user_x), expected_x);
    assert_eq!(y_before - amm.token_balance(amm.user_y), expected_y);
    assert_eq!(amm.token_balance(amm.user_lp) - lp_before, lp_to_mint);
}

#[test]
fn test_swap_x_for_y_constant_product_with_fee() {
    let mut amm = Amm::new(20, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let amount_in: u64 = 1_000_000;
    let y_before = amm.token_balance(amm.user_y);

    amm.swap(true, amount_in, 1);

    // Expected output using constant product with fee
    let dx_eff = amount_in as u128 * (10_000 - 30) / 10_000; // 997_000
    let expected_out = (400_000_000u128 * dx_eff / (100_000_000u128 + dx_eff)) as u64;

    let y_received = amm.token_balance(amm.user_y) - y_before;
    assert_eq!(y_received, expected_out);
    // vault X grew by the full amount_in (fee stays in reserve)
    assert_eq!(amm.token_balance(amm.vault_x), 100_000_000 + amount_in);
}

#[test]
fn test_swap_y_for_x_constant_product_with_fee() {
    let mut amm = Amm::new(21, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let amount_in: u64 = 2_000_000;
    let x_before = amm.token_balance(amm.user_x);

    amm.swap(false, amount_in, 1);

    let dx_eff = amount_in as u128 * (10_000 - 30) / 10_000; // 1_994_000
    let expected_out = (100_000_000u128 * dx_eff / (400_000_000u128 + dx_eff)) as u64;

    let x_received = amm.token_balance(amm.user_x) - x_before;
    assert_eq!(x_received, expected_out);
}

#[test]
fn test_withdraw_proportional_to_lp_share() {
    let mut amm = Amm::new(30, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // LP supply = 200_000_000

    // Burn half the LP (100_000_000)
    let burn_lp: u64 = 100_000_000;
    let x_before = amm.token_balance(amm.user_x);
    let y_before = amm.token_balance(amm.user_y);

    amm.withdraw(burn_lp, 0, 0);

    // Should receive half of each reserve
    let x_out = amm.token_balance(amm.user_x) - x_before;
    let y_out = amm.token_balance(amm.user_y) - y_before;
    assert_eq!(x_out, 50_000_000);
    assert_eq!(y_out, 200_000_000);

    // LP balance halved
    let remaining_lp = amm.token_balance(amm.user_lp);
    assert_eq!(remaining_lp, 100_000_000);
}

#[test]
fn test_fee_accumulates_in_reserves_for_lps() {
    let mut amm = Amm::new(40, 30);
    amm.deposit(0, 100_000_000, 100_000_000); // square pool; LP = 100_000_000

    // A second keypair (the "trader") swaps X → Y, paying fees into the pool.
    // Using a fresh signer avoids AlreadyProcessed (payer signed the deposit above).
    let trader = Keypair::new();
    amm.svm.airdrop(&trader.pubkey(), 10_000_000_000).unwrap();
    let trader_x = create_ata(&mut amm.svm, &amm.payer, trader.pubkey(), amm.mint_x);
    let trader_y = create_ata(&mut amm.svm, &amm.payer, trader.pubkey(), amm.mint_y);
    mint_tokens(&mut amm.svm, &amm.payer, amm.mint_x, trader_x, 100_000_000);

    // Swap varying amounts so each transaction has a unique signature
    for i in 0..5u64 {
        let amount = 1_000_000 + i; // unique each iteration → unique tx signature
        let ix = ix_swap(
            trader.pubkey(),
            amm.config,
            amm.mint_x,
            amm.mint_y,
            amm.vault_x,
            amm.vault_y,
            trader_x,
            trader_y,
            true,
            amount,
            1,
        );
        let tx = Transaction::new_signed_with_payer(
            &[ix],
            Some(&trader.pubkey()),
            &[&trader],
            amm.svm.latest_blockhash(),
        );
        amm.svm.send_transaction(tx).unwrap();
    }

    // vault_x grew by the sum of the trader's inputs (fee embedded inside)
    assert!(
        amm.token_balance(amm.vault_x) > 100_000_000,
        "vault X should have grown from trading fees"
    );

    // LP (the payer, owns 100% of supply) withdraws — gets more X than deposited
    let x_before = amm.token_balance(amm.user_x);
    let lp = amm.token_balance(amm.user_lp);
    amm.withdraw(lp, 0, 0);
    let x_received = amm.token_balance(amm.user_x) - x_before;

    assert!(
        x_received > 100_000_000,
        "LP should receive more X than deposited (fee revenue); got {x_received}"
    );
}

// ---------------------------------------------------------------------------
// Initialize edge cases
// ---------------------------------------------------------------------------

#[test]
fn test_initialize_max_valid_fee() {
    // fee = 9999 bps is the highest valid fee (one below 10000)
    let amm = Amm::new(100, 9_999);
    assert!(amm.svm.get_account(&amm.config).is_some());
}

#[test]
fn test_initialize_invalid_fee_exact_boundary() {
    // fee = 10_000 bps must be rejected
    let mut svm = LiteSVM::new();
    let so_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/deploy/amm.so"
    );
    svm.add_program_from_file(PROGRAM_ID, so_path).unwrap();

    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();

    let mint_x = create_mint(&mut svm, &payer, 6);
    let mint_y = create_mint(&mut svm, &payer, 6);
    let seed: u64 = 999;

    let ix = ix_initialize(payer.pubkey(), mint_x, mint_y, seed, 10_000);
    let err = try_tx(&mut svm, &[ix], &payer).unwrap_err();
    assert_custom_error(err, ERR_INVALID_FEE);
}

#[test]
fn test_initialize_invalid_fee_max_u16() {
    let mut svm = LiteSVM::new();
    let so_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/deploy/amm.so"
    );
    svm.add_program_from_file(PROGRAM_ID, so_path).unwrap();

    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 100_000_000_000).unwrap();

    let mint_x = create_mint(&mut svm, &payer, 6);
    let mint_y = create_mint(&mut svm, &payer, 6);

    let ix = ix_initialize(payer.pubkey(), mint_x, mint_y, 998, u16::MAX);
    let err = try_tx(&mut svm, &[ix], &payer).unwrap_err();
    assert_custom_error(err, ERR_INVALID_FEE);
}

#[test]
fn test_initialize_duplicate_seed_fails() {
    let mut amm = Amm::new(200, 30); // pool initialized inside Amm::new

    // Re-use the same seed but a different fee so the transaction signature differs
    // (same data → AlreadyProcessed; different fee → new sig, still hits the PDA collision).
    let ix = ix_initialize(amm.payer.pubkey(), amm.mint_x, amm.mint_y, amm.seed, 50);
    let err = try_tx(&mut amm.svm, &[ix], &amm.payer).unwrap_err();

    // Anchor's `init` constraint rejects an already-initialized PDA
    assert!(
        matches!(err, TransactionError::InstructionError(_, _)),
        "expected instruction error, got {:?}",
        err
    );
}

// ---------------------------------------------------------------------------
// Deposit edge cases
// ---------------------------------------------------------------------------

#[test]
fn test_deposit_zero_max_x_fails() {
    let mut amm = Amm::new(300, 30);
    // max_x = 0 violates require!(max_x > 0 && max_y > 0)
    let err = amm.try_deposit(0, 0, 100_000_000).unwrap_err();
    assert_custom_error(err, ERR_INVALID_AMOUNT);
}

#[test]
fn test_deposit_zero_max_y_fails() {
    let mut amm = Amm::new(301, 30);
    let err = amm.try_deposit(0, 100_000_000, 0).unwrap_err();
    assert_custom_error(err, ERR_INVALID_AMOUNT);
}

#[test]
fn test_deposit_slippage_exceeded_max_x_too_low() {
    let mut amm = Amm::new(310, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // LP supply = 200_000_000

    // Requesting 20_000_000 LP needs 10_000_000 X and 40_000_000 Y.
    // Setting max_x = 9_999_999 must trigger SlippageExceeded.
    let err = amm.try_deposit(20_000_000, 9_999_999, 40_000_000).unwrap_err();
    assert_custom_error(err, ERR_SLIPPAGE_EXCEEDED);
}

#[test]
fn test_deposit_slippage_exceeded_max_y_too_low() {
    let mut amm = Amm::new(311, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let err = amm.try_deposit(20_000_000, 10_000_000, 39_999_999).unwrap_err();
    assert_custom_error(err, ERR_SLIPPAGE_EXCEEDED);
}

#[test]
fn test_deposit_subsequent_zero_lp_amount_fails() {
    let mut amm = Amm::new(320, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // pool now has liquidity

    // amount_lp = 0 when supply > 0 triggers InvalidAmount
    let err = amm.try_deposit(0, 10_000_000, 40_000_000).unwrap_err();
    assert_custom_error(err, ERR_INVALID_AMOUNT);
}

// ---------------------------------------------------------------------------
// Swap edge cases
// ---------------------------------------------------------------------------

#[test]
fn test_swap_on_empty_pool_fails() {
    let mut amm = Amm::new(400, 30);
    // No deposit — vaults are empty
    let err = amm.try_swap(true, 1_000_000, 1).unwrap_err();
    assert_custom_error(err, ERR_INSUFFICIENT_LIQUIDITY);
}

#[test]
fn test_swap_zero_amount_in_fails() {
    let mut amm = Amm::new(401, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let err = amm.try_swap(true, 0, 0).unwrap_err();
    assert_custom_error(err, ERR_INVALID_AMOUNT);
}

#[test]
fn test_swap_min_out_not_met_fails() {
    let mut amm = Amm::new(410, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    // Compute actual expected output, then ask for one more
    let amount_in: u128 = 1_000_000;
    let fee: u128 = 30;
    let dx_eff = amount_in * (10_000 - fee) / 10_000;
    let expected = (400_000_000u128 * dx_eff / (100_000_000u128 + dx_eff)) as u64;

    let err = amm.try_swap(true, amount_in as u64, expected + 1).unwrap_err();
    assert_custom_error(err, ERR_SLIPPAGE_EXCEEDED);
}

#[test]
fn test_swap_x_for_y_exact_min_out_succeeds() {
    // min_out exactly equal to computed output must succeed
    let mut amm = Amm::new(411, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let amount_in: u128 = 1_000_000;
    let fee: u128 = 30;
    let dx_eff = amount_in * (10_000 - fee) / 10_000;
    let expected = (400_000_000u128 * dx_eff / (100_000_000u128 + dx_eff)) as u64;

    // Should not fail
    amm.swap(true, amount_in as u64, expected);
}

#[test]
fn test_swap_zero_fee_pool() {
    // Fee = 0 → pure constant product, no fee taken
    let mut amm = Amm::new(420, 0);
    amm.deposit(0, 100_000_000, 100_000_000);

    let amount_in: u64 = 10_000_000;
    let y_before = amm.token_balance(amm.user_y);
    amm.swap(true, amount_in, 1);
    let y_out = amm.token_balance(amm.user_y) - y_before;

    // Pure AMM: dy = 100M * 10M / (100M + 10M) = 9_090_909
    let expected = 100_000_000u128 * amount_in as u128 / (100_000_000 + amount_in as u128);
    assert_eq!(y_out, expected as u64);
}

// ---------------------------------------------------------------------------
// Withdraw edge cases
// ---------------------------------------------------------------------------

#[test]
fn test_withdraw_zero_lp_fails() {
    let mut amm = Amm::new(500, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let err = amm.try_withdraw(0, 0, 0).unwrap_err();
    assert_custom_error(err, ERR_INVALID_AMOUNT);
}

#[test]
fn test_withdraw_from_empty_pool_fails() {
    let mut amm = Amm::new(501, 30);

    // Create the user_lp ATA explicitly so Anchor's account-resolution step passes.
    // Without this, Anchor returns AccountNotInitialized (3012) before our guard fires.
    create_ata(&mut amm.svm, &amm.payer, amm.payer.pubkey(), amm.lp_mint);

    // LP supply is still zero (no deposit) → InsufficientLiquidity
    let err = amm.try_withdraw(1, 0, 0).unwrap_err();
    assert_custom_error(err, ERR_INSUFFICIENT_LIQUIDITY);
}

#[test]
fn test_withdraw_min_x_not_met_fails() {
    let mut amm = Amm::new(510, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // LP = 200_000_000

    // Burning 100_000_000 LP returns exactly 50_000_000 X; min_x = 50_000_001 fails
    let err = amm.try_withdraw(100_000_000, 50_000_001, 0).unwrap_err();
    assert_custom_error(err, ERR_SLIPPAGE_EXCEEDED);
}

#[test]
fn test_withdraw_min_y_not_met_fails() {
    let mut amm = Amm::new(511, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let err = amm.try_withdraw(100_000_000, 0, 200_000_001).unwrap_err();
    assert_custom_error(err, ERR_SLIPPAGE_EXCEEDED);
}

#[test]
fn test_withdraw_more_lp_than_owned_fails() {
    let mut amm = Amm::new(520, 30);
    amm.deposit(0, 100_000_000, 400_000_000); // LP balance = 200_000_000

    // Burning 1 more than owned will fail at the SPL burn instruction
    let too_many = amm.token_balance(amm.user_lp) + 1;
    let err = amm.try_withdraw(too_many, 0, 0).unwrap_err();
    // This is an SPL error (insufficient funds), not a custom Anchor error
    assert!(
        matches!(err, TransactionError::InstructionError(_, _)),
        "expected instruction error, got {:?}",
        err
    );
}

#[test]
fn test_full_withdraw_leaves_empty_pool() {
    let mut amm = Amm::new(530, 30);
    amm.deposit(0, 100_000_000, 400_000_000);

    let lp = amm.token_balance(amm.user_lp);
    amm.withdraw(lp, 0, 0);

    // Vaults should be empty (or very close — rounding)
    assert_eq!(amm.token_balance(amm.vault_x), 0);
    assert_eq!(amm.token_balance(amm.vault_y), 0);
    assert_eq!(amm.token_balance(amm.user_lp), 0);
}

// ---------------------------------------------------------------------------
// Low-level helpers
// ---------------------------------------------------------------------------

fn integer_sqrt(n: u128) -> u64 {
    if n == 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x as u64
}

fn discriminator(name: &str) -> [u8; 8] {
    let hash = Sha256::digest(format!("global:{name}").as_bytes());
    hash[..8].try_into().unwrap()
}

fn assert_custom_error(err: TransactionError, code: u32) {
    match err {
        TransactionError::InstructionError(_, InstructionError::Custom(c)) => {
            assert_eq!(c, code, "expected Anchor error {code}, got {c}");
        }
        other => panic!("expected InstructionError::Custom({code}), got {:?}", other),
    }
}

fn send_tx(svm: &mut LiteSVM, ixs: &[Instruction], payer: &Keypair) {
    let tx = Transaction::new_signed_with_payer(
        ixs,
        Some(&payer.pubkey()),
        &[payer],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx)
        .unwrap_or_else(|e| panic!("tx failed: {:?}", e.err));
}

fn try_tx(
    svm: &mut LiteSVM,
    ixs: &[Instruction],
    payer: &Keypair,
) -> Result<(), TransactionError> {
    let tx = Transaction::new_signed_with_payer(
        ixs,
        Some(&payer.pubkey()),
        &[payer],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).map(|_| ()).map_err(|e| e.err)
}

fn token_balance(svm: &LiteSVM, ata: Pubkey) -> u64 {
    svm.get_account(&ata)
        .and_then(|a| SplTokenAccount::unpack(&a.data).ok())
        .map(|t| t.amount)
        .unwrap_or(0)
}

fn create_mint(svm: &mut LiteSVM, payer: &Keypair, decimals: u8) -> Pubkey {
    let mint = Keypair::new();
    let rent = svm.minimum_balance_for_rent_exemption(SplMint::LEN);
    let ixs = [
        system_instruction::create_account(
            &payer.pubkey(),
            &mint.pubkey(),
            rent,
            SplMint::LEN as u64,
            &TOKEN_PROGRAM_ID,
        ),
        spl_token::instruction::initialize_mint(
            &TOKEN_PROGRAM_ID,
            &mint.pubkey(),
            &payer.pubkey(),
            None,
            decimals,
        )
        .unwrap(),
    ];
    let tx = Transaction::new_signed_with_payer(
        &ixs,
        Some(&payer.pubkey()),
        &[payer, &mint],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).unwrap();
    mint.pubkey()
}

fn create_ata(svm: &mut LiteSVM, payer: &Keypair, owner: Pubkey, mint: Pubkey) -> Pubkey {
    let ata = get_associated_token_address(&owner, &mint);
    let ix = create_associated_token_account(&payer.pubkey(), &owner, &mint, &TOKEN_PROGRAM_ID);
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&payer.pubkey()),
        &[payer],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).unwrap();
    ata
}

fn mint_tokens(svm: &mut LiteSVM, payer: &Keypair, mint: Pubkey, to: Pubkey, amount: u64) {
    let ix = spl_token::instruction::mint_to(
        &TOKEN_PROGRAM_ID,
        &mint,
        &to,
        &payer.pubkey(),
        &[],
        amount,
    )
    .unwrap();
    let tx = Transaction::new_signed_with_payer(
        &[ix],
        Some(&payer.pubkey()),
        &[payer],
        svm.latest_blockhash(),
    );
    svm.send_transaction(tx).unwrap();
}

fn derive_config(seed: u64) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"config", &seed.to_le_bytes()], &PROGRAM_ID)
}

fn derive_lp_mint(config: Pubkey) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[b"lp", config.as_ref()], &PROGRAM_ID)
}

// ---------------------------------------------------------------------------
// Instruction builders
// ---------------------------------------------------------------------------

fn ix_initialize(
    payer: Pubkey,
    mint_x: Pubkey,
    mint_y: Pubkey,
    seed: u64,
    fee: u16,
) -> Instruction {
    let (config, _) = derive_config(seed);
    let (lp_mint, _) = derive_lp_mint(config);
    let vault_x = get_associated_token_address(&config, &mint_x);
    let vault_y = get_associated_token_address(&config, &mint_y);

    let mut data = discriminator("initialize").to_vec();
    data.extend_from_slice(&seed.to_le_bytes());
    data.extend_from_slice(&fee.to_le_bytes());

    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(payer, true),
            AccountMeta::new_readonly(mint_x, false),
            AccountMeta::new_readonly(mint_y, false),
            AccountMeta::new(config, false),
            AccountMeta::new(lp_mint, false),
            AccountMeta::new(vault_x, false),
            AccountMeta::new(vault_y, false),
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),
            AccountMeta::new_readonly(spl_associated_token_account::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn ix_deposit(
    user: Pubkey,
    config: Pubkey,
    mint_x: Pubkey,
    mint_y: Pubkey,
    lp_mint: Pubkey,
    vault_x: Pubkey,
    vault_y: Pubkey,
    user_x: Pubkey,
    user_y: Pubkey,
    user_lp: Pubkey,
    amount_lp: u64,
    max_x: u64,
    max_y: u64,
) -> Instruction {
    let mut data = discriminator("deposit").to_vec();
    data.extend_from_slice(&amount_lp.to_le_bytes());
    data.extend_from_slice(&max_x.to_le_bytes());
    data.extend_from_slice(&max_y.to_le_bytes());

    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(user, true),
            AccountMeta::new_readonly(config, false),
            AccountMeta::new_readonly(mint_x, false),
            AccountMeta::new_readonly(mint_y, false),
            AccountMeta::new(lp_mint, false),
            AccountMeta::new(vault_x, false),
            AccountMeta::new(vault_y, false),
            AccountMeta::new(user_x, false),
            AccountMeta::new(user_y, false),
            AccountMeta::new(user_lp, false),
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),
            AccountMeta::new_readonly(spl_associated_token_account::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn ix_withdraw(
    user: Pubkey,
    config: Pubkey,
    mint_x: Pubkey,
    mint_y: Pubkey,
    lp_mint: Pubkey,
    vault_x: Pubkey,
    vault_y: Pubkey,
    user_x: Pubkey,
    user_y: Pubkey,
    user_lp: Pubkey,
    amount_lp: u64,
    min_x: u64,
    min_y: u64,
) -> Instruction {
    let mut data = discriminator("withdraw").to_vec();
    data.extend_from_slice(&amount_lp.to_le_bytes());
    data.extend_from_slice(&min_x.to_le_bytes());
    data.extend_from_slice(&min_y.to_le_bytes());

    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(user, true),
            AccountMeta::new_readonly(config, false),
            AccountMeta::new_readonly(mint_x, false),
            AccountMeta::new_readonly(mint_y, false),
            AccountMeta::new(lp_mint, false),
            AccountMeta::new(vault_x, false),
            AccountMeta::new(vault_y, false),
            AccountMeta::new(user_x, false),
            AccountMeta::new(user_y, false),
            AccountMeta::new(user_lp, false),
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),
            AccountMeta::new_readonly(spl_associated_token_account::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn ix_swap(
    user: Pubkey,
    config: Pubkey,
    mint_x: Pubkey,
    mint_y: Pubkey,
    vault_x: Pubkey,
    vault_y: Pubkey,
    user_x: Pubkey,
    user_y: Pubkey,
    is_x: bool,
    amount_in: u64,
    min_out: u64,
) -> Instruction {
    let mut data = discriminator("swap").to_vec();
    data.push(is_x as u8);
    data.extend_from_slice(&amount_in.to_le_bytes());
    data.extend_from_slice(&min_out.to_le_bytes());

    Instruction {
        program_id: PROGRAM_ID,
        accounts: vec![
            AccountMeta::new(user, true),
            AccountMeta::new_readonly(config, false),
            AccountMeta::new_readonly(mint_x, false),
            AccountMeta::new_readonly(mint_y, false),
            AccountMeta::new(vault_x, false),
            AccountMeta::new(vault_y, false),
            AccountMeta::new(user_x, false),
            AccountMeta::new(user_y, false),
            AccountMeta::new_readonly(TOKEN_PROGRAM_ID, false),
            AccountMeta::new_readonly(spl_associated_token_account::ID, false),
            AccountMeta::new_readonly(system_program::ID, false),
        ],
        data,
    }
}
