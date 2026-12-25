//! The example of SoulMCP: a plugin that offers functions to AI agents, with something to read by an
//! address, a ready-made task and an event. It knows nothing of SoulMCP
//! and runs without it. The same source makes the native and the WASM build, and `java/Shop.java`
//! is the same plugin in Java.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use soulkit_api::orders::new_id;
use soulkit_api::tools::{Feed, Follow, Instead, Kind, Progress, Prompt, Resource, Tool, Tools};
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
    /// An item for sale.
    pub struct Item {
        /// Which one.
        item: String,
        /// Coins for one piece.
        coins: f64,
    }
}

record! {
    /// All there is.
    pub struct Prices {
        /// What is for sale.
        items: Vec<Item>,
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

record! {
    /// What is delivered.
    pub struct Delivery {
        /// The item, for example `minecraft:diamond`.
        item: String,
        /// How many pieces, at most 10000.
        count: u32,
    }
}

/// How long one piece takes to come.
const PIECE: Duration = Duration::from_millis(100);
/// How long is said how a delivery has ended.
const KEPT: Duration = Duration::from_secs(600);

struct Shop {
    prices: BTreeMap<String, f64>,
    /// What is on its way, by the id of the order, and since when.
    deliveries: BTreeMap<String, (Delivery, Instant)>,
    /// What agents can wait for. It keeps nothing while none does.
    feed: Feed,
}

impl Shop {
    /// Takes an order for what comes later.
    fn order(&mut self, wanted: Delivery) -> Instead {
        if wanted.count > 10_000 {
            return Refused::new("too-many".into(), "At most 10000 pieces.").into();
        }
        self.deliveries
            .retain(|_, (delivery, since)| since.elapsed() < PIECE * delivery.count + KEPT);
        let id = format!("{:032x}", new_id().to_u128());
        self.deliveries.insert(id.clone(), (wanted, Instant::now()));
        Instead::Order(id)
    }

    /// Says how far a delivery is, or sends it back.
    fn delivery(&mut self, follow: &Follow) -> Result<Progress, Instead> {
        let Some((delivery, since)) = self.deliveries.get(&follow.order) else {
            return Err(Refused::not_found("delivery").into());
        };
        let share = since.elapsed().as_secs_f64() / (PIECE * delivery.count).as_secs_f64();
        if share >= 1.0 {
            return Ok(Progress::done(delivery.clone()));
        }
        if follow.cancel {
            self.deliveries.remove(&follow.order);
            return Ok(Progress::failed("The delivery was sent back"));
        }
        let text = format!(
            "{} pieces of {} on their way",
            delivery.count, delivery.item
        );
        Ok(Progress::at(Some(share)).doing(text))
    }
}

impl Plugin for Shop {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        let feed = Feed::new();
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
            .add(
                Tool::read("prices", "Everything the shop sells, with its price."),
                |shop, _, ()| {
                    let items = shop.prices.iter();
                    let items = items.map(|(item, coins)| Item {
                        item: item.clone(),
                        coins: *coins,
                    });
                    Ok(Prices {
                        items: items.collect(),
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
                    let NewPrice { item, .. } = new;
                    shop.prices.insert(item.clone(), coins);
                    shop.feed.tell("repriced", || Item { item, coins });
                    Ok(Changed { before, coins })
                },
            )
            .add(
                Tool::change(
                    "restock",
                    "Orders pieces of an item for the shop. Ten pieces take a second to come.",
                )
                .long(),
                |shop, _, wanted: Delivery| Err::<Delivery, _>(shop.order(wanted)),
            )
            .orders(|shop, _, _, follow| shop.delivery(&follow))
            .resource(
                Resource::new("prices", "Everything the shop sells.", "prices").title("Price list"),
            )
            .prompt(
                Prompt::new(
                    "sale",
                    "Makes something cheaper.",
                    "Make {item} a tenth cheaper in the shop.\nNot below {least} coins.",
                )
                .title("Sale")
                .blank("item", "The item, for example minecraft:diamond.")
                .may_blank("least", "The lowest price.")
                .needs("price")
                .needs("set-price"),
            )
            .events(
                [Kind::new("repriced", "An item costs something else.", "price").of::<Item>()],
                &feed,
            )
            .register()?;
        let prices = [("minecraft:diamond".to_owned(), 12.5)].into();
        let deliveries = BTreeMap::new();
        Ok(Self {
            prices,
            deliveries,
            feed,
        })
    }
}

sdk::export_plugin!(Shop);
