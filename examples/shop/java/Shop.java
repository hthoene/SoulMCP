package soulmcp.example;

import java.util.ArrayDeque;
import java.util.Deque;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.plugin.java.JavaPlugin;
import org.openbukkit.apis.ApiOffer;
import org.openbukkit.apis.Data;
import org.openbukkit.apis.PluginApis;

/**
 * The example of SoulMCP in Java: offers functions to AI agents, and something to read, a task and an
 * event beside them. The fields are those of the agreement
 * {@code <plugin>:tools}, docs/tools.md of SoulKit.
 */
public final class Shop extends JavaPlugin {
    /** What is on its way, and since when. */
    private record Delivery(String item, long count, long since) {
        /** From 0 to 1: ten pieces take a second. */
        double share() {
            return (System.nanoTime() - since) / (count * 1e8);
        }
    }

    private Map<String, Double> prices;
    /** The last events, only while somebody asks for them. */
    private final Deque<Data> events = new ArrayDeque<>();
    /** The number of the last event. It goes on behind those from before a restart. */
    private long last = System.currentTimeMillis();
    /** Up to this number some are gone. */
    private long gone = last;
    private long asked;

    private final Map<String, Delivery> deliveries = new ConcurrentHashMap<>();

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
        Data one = object(new Data().with("item", item).with("coins", coins), "item", "coins");
        Data items = new Data().with("type", "array").with("items", one);
        Data all = new Data()
                .with("name", "prices")
                .with("text", "Everything the shop sells, with its price.")
                .with("class", "read")
                .with("output", object(new Data().with("items", items), "items"));
        Data setPrice = new Data()
                .with("name", "set-price")
                .with("text", "Changes what an item costs in the shop.")
                .with("class", "change")
                .with("preview", true)
                .with("input", object(new Data().with("item", item).with("coins", coins), "item", "coins"))
                .with("output", object(new Data().with("before", before).with("coins", coins), "coins"));
        Data count = new Data().with("type", "integer").with("minimum", 0).with("maximum", 10000)
                .with("description", "How many pieces.");
        Data delivery = object(new Data().with("item", item).with("count", count), "item", "count");
        Data restock = new Data()
                .with("name", "restock")
                .with("text", "Orders pieces of an item for the shop. Ten pieces take a second to come.")
                .with("class", "change")
                .with("long", true)
                .with("input", delivery)
                .with("output", delivery);
        Data tools = new Data()
                .with("guide", "Ask for the price before you change it.")
                .with("tools", List.of(price, all, setPrice, restock))
                .with("resources", List.of(new Data()
                        .with("name", "prices")
                        .with("title", "Price list")
                        .with("text", "Everything the shop sells.")
                        .with("function", "prices")))
                .with("prompts", List.of(new Data()
                        .with("name", "sale")
                        .with("title", "Sale")
                        .with("text", "Makes something cheaper.")
                        .with("says", "Make {item} a tenth cheaper in the shop.\nNot below {least} coins.")
                        .with("needs", List.of("price", "set-price"))
                        .with("blanks", List.of(
                                new Data().with("name", "item").with("text", "The item.").with("needed", true),
                                new Data().with("name", "least").with("text", "The lowest price.")))))
                .with("events", List.of(new Data()
                        .with("name", "repriced")
                        .with("text", "An item costs something else.")
                        .with("function", "price")
                        .with("fields", one)));
        PluginApis.of(this)
                .offer("shop:tools", 1, 3)
                .open("describe", call -> tools)
                .open("price", call -> coins(prices.get(call.request().text("item"))))
                .open("prices", call -> prices())
                .restricted("happened", this::happened)
                .restricted("set-price", this::setPrice)
                .restricted("restock", this::restock)
                .restricted("order", this::order)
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
        Double before = prices.put(item, coins);
        repriced(item, coins);
        return changed(before, coins);
    }

    private Data prices() {
        return new Data().with("items", prices.entrySet().stream()
                .map(price -> new Data().with("item", price.getKey()).with("coins", price.getValue()))
                .toList());
    }

    /** Tells an event, if somebody has asked for some within the last minute. */
    private synchronized void repriced(String item, double coins) {
        long now = System.currentTimeMillis();
        if (now - asked > 60_000) {
            return;
        }
        last++;
        events.add(new Data()
                .with("number", last)
                .with("at", now / 1000)
                .with("name", "repriced")
                .with("fields", new Data().with("item", item).with("coins", coins)));
        if (events.size() > 256) {
            gone = (Long) events.remove().get("number");
        }
    }

    /** Says what has happened behind a number. */
    private synchronized Data happened(ApiOffer.Call call) {
        long now = System.currentTimeMillis();
        if (now - asked > 60_000) {
            // What was meanwhile nobody has kept.
            events.clear();
            gone = ++last;
        }
        asked = now;
        Object after = call.request().get("after");
        if (!(after instanceof Number number)) {
            return new Data().with("last", last);
        }
        List<Data> behind = events.stream()
                .filter(event -> (Long) event.get("number") > number.longValue())
                .toList();
        return new Data().with("events", behind).with("last", last).with("missed", number.longValue() < gone);
    }

    /** Takes an order for what comes later. */
    private Data restock(ApiOffer.Call call) {
        // What has ended ten minutes ago nobody asks for any more.
        deliveries.values().removeIf(old -> System.nanoTime() - old.since() > old.count() * 1e8 + 600e9);
        String id = UUID.randomUUID().toString();
        Data wanted = call.request();
        deliveries.put(id, new Delivery(wanted.text("item"), wanted.integer("count"), System.nanoTime()));
        return new Data().with("order", id);
    }

    /** Says how far a delivery is, or sends it back. */
    private Data order(ApiOffer.Call call) {
        String id = call.request().text("order");
        Delivery delivery = deliveries.get(id);
        if (delivery == null) {
            return new Data().with("refused", "not-found").with("text", "there is no delivery");
        }
        if (delivery.share() >= 1) {
            Data answer = new Data().with("item", delivery.item()).with("count", delivery.count());
            return new Data().with("end", "done").with("answer", answer);
        }
        if (call.request().get("cancel") == Boolean.TRUE) {
            deliveries.remove(id);
            return new Data().with("end", "failed").with("text", "The delivery was sent back");
        }
        return new Data()
                .with("share", delivery.share())
                .with("text", delivery.count() + " pieces of " + delivery.item() + " on their way");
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
