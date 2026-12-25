package soulmcp.example;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.plugin.java.JavaPlugin;
import org.openbukkit.apis.ApiOffer;
import org.openbukkit.apis.Data;
import org.openbukkit.apis.PluginApis;

/**
 * The example of SoulMCP in Java: offers functions to AI agents. The fields are those of the agreement
 * {@code <plugin>:tools}, docs/tools.md of SoulKit.
 */
public final class Shop extends JavaPlugin {
    private Map<String, Double> prices;

    @Override
    public void onEnable() {
        prices = new HashMap<>(Map.of("minecraft:diamond", 12.5));
        Data item = new Data().with("type", "string").with("description", "The item, for example minecraft:diamond.");
        Data coins = new Data().with("type", "number").with("description", "Coins for one piece.");
        Data before = new Data().with("type", "number").with("description", "Coins before.");
        Data price = new Data()
                .with("name", "price")
                .with("text", "What an item costs in the shop.")
                .with("class", "read")
                .with("input", object(new Data().with("item", item), "item"))
                .with("output", object(new Data().with("coins", coins)));
        Data setPrice = new Data()
                .with("name", "set-price")
                .with("text", "Changes what an item costs in the shop.")
                .with("class", "change")
                .with("preview", true)
                .with("input", object(new Data().with("item", item).with("coins", coins), "item", "coins"))
                .with("output", object(new Data().with("before", before).with("coins", coins), "coins"));
        Data tools = new Data()
                .with("guide", "Ask for the price before you change it.")
                .with("tools", List.of(price, setPrice));
        PluginApis.of(this)
                .offer("shop:tools", 1, 0)
                .open("describe", call -> tools)
                .open("price", call -> coins(prices.get(call.request().text("item"))))
                .restricted("set-price", this::setPrice)
                .register();
    }

    private Data setPrice(ApiOffer.Call call) {
        String item = call.request().text("item");
        double coins = call.request().number("coins");
        // Only native and Java plugins, and those the operator allows, get here, so this can be believed.
        Data by = call.request().data("_by");
        if (coins < 0) {
            return new Data().with("refused", "negative").with("text", "A price is 0 or more.");
        }
        if (by.get("preview") == Boolean.TRUE) {
            return changed(prices.get(item), coins);
        }
        if (coins > 1000 && by.get("confirmed") != Boolean.TRUE) {
            return new Data().with("ask", "confirm").with("text", item + " for " + coins + " coins");
        }
        return changed(prices.put(item, coins), coins);
    }

    private static Data changed(Double before, double coins) {
        Data changed = new Data().with("coins", coins);
        return before == null ? changed : changed.with("before", before);
    }

    private static Data coins(Double coins) {
        return coins == null ? new Data() : new Data().with("coins", coins);
    }

    /** A JSON Schema of fields, with those that must be there. */
    private static Data object(Data properties, String... required) {
        return new Data()
                .with("type", "object")
                .with("properties", properties)
                .with("required", List.of(required));
    }
}
