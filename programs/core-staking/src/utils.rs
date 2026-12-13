use anchor_lang::prelude::*;
use mpl_core::{
    accounts::BaseCollectionV1,
    fetch_plugin,
    instructions::{AddCollectionPluginV1CpiBuilder, UpdateCollectionPluginV1CpiBuilder},
    types::{Attribute, Attributes, Plugin, PluginAuthority, PluginType},
};
use crate::errors::StakingError;

/// Add `delta` (+1 or -1) to the "total_staked" attribute on the Collection.
pub fn adjust_total_staked<'info>(
    collection: &AccountInfo<'info>,
    update_authority: &AccountInfo<'info>,
    payer: &AccountInfo<'info>,
    system_program: &AccountInfo<'info>,
    mpl_core_program: &AccountInfo<'info>,
    signer_seeds: &[&[u8]],
    delta: i64,
) -> Result<()> {
    match fetch_plugin::<BaseCollectionV1, Attributes>(collection, PluginType::Attributes) {
        // First stake ever in this collection: create the Attributes plugin on it
        Err(_) => {
            let total = delta.max(0);
            msg!("total_staked = {}", total);
            AddCollectionPluginV1CpiBuilder::new(mpl_core_program)
                .collection(collection)
                .payer(payer)
                .authority(Some(update_authority))
                .system_program(system_program)
                .plugin(Plugin::Attributes(Attributes {
                    attribute_list: vec![Attribute { key: "total_staked".to_string(), value: total.to_string() }],
                }))
                .init_authority(PluginAuthority::UpdateAuthority)
                .invoke_signed(&[signer_seeds])?;
        }
        // Plugin exists: read the old count, apply delta, keep any other attributes
        Ok((_, fetched, _)) => {
            let mut current: i64 = 0;
            let mut attribute_list: Vec<Attribute> = Vec::new();
            for attribute in fetched.attribute_list {
                if attribute.key == "total_staked" {
                    current = attribute.value.parse::<i64>().map_err(|_| StakingError::Overflow)?;
                } else {
                    attribute_list.push(attribute);
                }
            }
            let total = current.checked_add(delta).ok_or(StakingError::Overflow)?.max(0);
            msg!("total_staked = {}", total);
            attribute_list.push(Attribute { key: "total_staked".to_string(), value: total.to_string() });

            UpdateCollectionPluginV1CpiBuilder::new(mpl_core_program)
                .collection(collection)
                .payer(payer)
                .authority(Some(update_authority))
                .system_program(system_program)
                .plugin(Plugin::Attributes(Attributes { attribute_list }))
                .invoke_signed(&[signer_seeds])?;
        }
    }
    Ok(())
}