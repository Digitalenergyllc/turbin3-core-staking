use anchor_lang::prelude::*;
use anchor_spl::{
    associated_token::AssociatedToken,
    token_interface::{mint_to_checked, Mint, MintToChecked, TokenAccount, TokenInterface},
};
use mpl_core::{
    ID as MPL_CORE_ID,
    accounts::{BaseAssetV1, BaseCollectionV1},
    fetch_plugin,
        instructions::{BurnV1CpiBuilder, UpdatePluginV1CpiBuilder},
    types::{Attribute, Attributes, FreezeDelegate, Plugin, PluginType, UpdateAuthority},
};
use crate::state::Config;
use crate::errors::StakingError;
use crate::utils::adjust_total_staked;

const SECONDS_PER_DAY: i64 = 86_400;
const BURN_BONUS_DAYS: u64 = 100; // burning pays 100 extra days of rewards

#[derive(Accounts)]
pub struct BurnStakedNft<'info> {
    #[account(mut)]
    pub user: Signer<'info>,
    /// CHECK: PDA Update authority
    #[account(seeds = [b"update_authority", collection.key().as_ref()], bump)]
    pub update_authority: UncheckedAccount<'info>,
    #[account(seeds = [b"config", collection.key().as_ref()], bump = config.config_bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [b"rewards", config.key().as_ref()], bump = config.rewards_bump)]
    pub rewards_mint: InterfaceAccount<'info, Mint>,
    #[account(
        init_if_needed,
        payer = user,
        associated_token::mint = rewards_mint,
        associated_token::authority = user,
    )]
    pub user_rewards_ata: InterfaceAccount<'info, TokenAccount>,
    /// CHECK: checked in the function and by the Core program
    #[account(mut)]
    pub nft: UncheckedAccount<'info>,
    /// CHECK: checked in the function and by the Core program
    #[account(mut)]
    pub collection: UncheckedAccount<'info>,
    /// CHECK: This is the ID of the Metaplex Core program
    #[account(address = MPL_CORE_ID)]
    pub mpl_core_program: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
    pub token_program: Interface<'info, TokenInterface>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

impl<'info> BurnStakedNft<'info> {
    pub fn burn_staked_nft(&mut self, bumps: &BurnStakedNftBumps) -> Result<()> {
               // 1. Safety checks (same three as stake)
        let base_asset = BaseAssetV1::try_from(&self.nft.to_account_info())?;
        require!(base_asset.owner == self.user.key(), StakingError::InvalidOwner);
        require!(base_asset.update_authority == UpdateAuthority::Collection(self.collection.key()), StakingError::InvalidAuthority);
        let base_collection = BaseCollectionV1::try_from(&self.collection.to_account_info())?;
        require!(base_collection.update_authority == self.update_authority.key(), StakingError::InvalidAuthority);

        // 2. Read the Attributes; no plugin means it was never staked
        let (_, fetched, _) = fetch_plugin::<BaseAssetV1, Attributes>(&self.nft.to_account_info(), PluginType::Attributes)
            .map_err(|_| StakingError::NotStaked)?;

        // 3. Find staked + staked_at, and rebuild the list with them reset
        let mut staked_at: Option<i64> = None;
        let mut is_staked = false;
        let mut attribute_list: Vec<Attribute> = Vec::new();
        for attribute in fetched.attribute_list {
            if attribute.key == "staked" {
                is_staked = attribute.value == "true";
            } else if attribute.key == "staked_at" {
                staked_at = Some(attribute.value.parse::<i64>().map_err(|_| StakingError::InvalidTimestamp)?);
            } else {
                attribute_list.push(attribute); // keep other traits
            }
        }
        require!(is_staked, StakingError::NotStaked);
        attribute_list.push(Attribute { key: "staked".to_string(), value: "false".to_string() });
        attribute_list.push(Attribute { key: "staked_at".to_string(), value: "0".to_string() });

        // 4. Whole days staked, and the freeze-period check
        let now = Clock::get()?.unix_timestamp;
        let elapsed = now.checked_sub(staked_at.ok_or(StakingError::InvalidTimestamp)?)
            .ok_or(StakingError::InvalidTimestamp)?;
        let days = elapsed / SECONDS_PER_DAY;
        require!(days >= self.config.freeze_period as i64, StakingError::FreezePeriodNotElapsed); 
               // 5. Our PDA signs the next two Core calls
        let collection_key = self.collection.key();
        let signer_seeds = &[
            b"update_authority",
            collection_key.as_ref(),
            &[bumps.update_authority],
        ];

        // 6. Save staked = false, staked_at = 0 back onto the NFT
        UpdatePluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin(Plugin::Attributes(Attributes { attribute_list }))
            .invoke_signed(&[signer_seeds])?;

        // 7. Thaw the NFT (the plugin stays, set to frozen: false)
        UpdatePluginV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.update_authority.to_account_info()))
            .system_program(&self.system_program.to_account_info())
            .plugin(Plugin::FreezeDelegate(FreezeDelegate { frozen: false }))
            .invoke_signed(&[signer_seeds])?;

        // 8. Mint rewards: days x points_per_stake, with Config signing as mint authority
                let amount = (days as u64)
            .checked_add(BURN_BONUS_DAYS)
            .ok_or(StakingError::Overflow)?
            .checked_mul(self.config.points_per_stake as u64)
            .ok_or(StakingError::Overflow)?;
        let config_seeds: &[&[&[u8]]] = &[&[b"config", collection_key.as_ref(), &[self.config.config_bump]]];
        mint_to_checked(
            CpiContext::new_with_signer(
                self.token_program.to_account_info(),
                MintToChecked {
                    mint: self.rewards_mint.to_account_info(),
                    to: self.user_rewards_ata.to_account_info(),
                    authority: self.config.to_account_info(),
                },
                config_seeds,
            ),
            amount,
            self.rewards_mint.decimals,
        )?;
                        // 9. Burn the NFT. It's thawed (step 7), and the owner signs, so Core allows it
        BurnV1CpiBuilder::new(&self.mpl_core_program.to_account_info())
            .asset(&self.nft.to_account_info())
            .collection(Some(&self.collection.to_account_info()))
            .payer(&self.user.to_account_info())
            .authority(Some(&self.user.to_account_info()))
            .system_program(Some(&self.system_program.to_account_info()))
            .invoke()?;
                // 6. Collection stats: one fewer NFT staked
        adjust_total_staked(
            &self.collection.to_account_info(),
            &self.update_authority.to_account_info(),
            &self.user.to_account_info(),
            &self.system_program.to_account_info(),
            &self.mpl_core_program.to_account_info(),
            signer_seeds,
            -1,
        )?;
        Ok(())
    }
}