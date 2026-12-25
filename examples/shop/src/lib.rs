//! The example of SoulMCP: a plugin that offers functions to AI agents. It knows nothing of SoulMCP
//! and runs without it. The same source makes the native and the WASM build, and `java/Shop.java`
//! is the same plugin in Java.

#![deny(unsafe_code)]

use std::collections::BTreeMap;

use soulkit_api::tools::{Instead, Tool, Tools};
use soulkit_api::{Refused, record};
use soulkit_server::sdk::{self, prelude::*};

record! {
    /// What is asked for.
    pub struct Ask {
        /// The item, for example `minecraft:diamond`.
        item: String,
    }
}

record! {
    /// What it costs.
    pub struct Price {
        /// Coins for one piece; missing if it is not for sale.
        coins: Option<f64>,
    }
}

record! {
    /// What it cost and what it costs then.
    pub struct Changed {
        /// Coins before; missing if it was not for sale.
        before: Option<f64>,
        /// Coins from now on.
        coins: f64,
    }
}

record! {
    /// A new price.
    pub struct NewPrice {
        /// The item, for example `minecraft:diamond`.
        item: String,
        /// Coins for one piece. More than 1000 need the yes of a person.
        coins: f64,
    }
}

struct Shop {
    prices: BTreeMap<String, f64>,
}

impl Plugin for Shop {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        Tools::new(load, "shop")
            .guide("Ask for the price before you change it.")
            .add(
                Tool::read("price", "What an item costs in the shop."),
                |shop, _, ask: Ask| {
                    Ok(Price {
                        coins: shop.prices.get(&ask.item).copied(),
                    })
                },
            )
            .add_by(
                Tool::change("set-price", "Changes what an item costs in the shop.").preview(),
                |shop, _, caller, new: NewPrice| {
                    if new.coins < 0.0 {
                        return Err(Refused::new("negative".into(), "A price is 0 or more.").into());
                    }
                    let before = shop.prices.get(&new.item).copied();
                    let coins = new.coins;
                    if caller.preview {
                        return Ok(Changed { before, coins });
                    }
                    if new.coins > 1000.0 && !caller.confirmed {
                        let NewPrice { item, coins } = new;
                        return Err(Instead::Ask(format!("{item} for {coins} coins")));
                    }
                    shop.prices.insert(new.item, coins);
                    Ok(Changed { before, coins })
                },
            )
            .register()?;
        let prices = [("minecraft:diamond".to_owned(), 12.5)].into();
        Ok(Self { prices })
    }
}

sdk::export_plugin!(Shop);
