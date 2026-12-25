//! What players have written on and into blocks: signs, names, and books, also in what a chest holds.

use soulkit_server::sdk::nbt::{Compound, Nbt};

/// How deep items lie in items: a bundle in a shulker box in a chest.
const DEEPEST: u32 = 8;
/// Letters of one text that are read. A book has up to 100 pages of 1,024.
const LONGEST: usize = 110_000;

/// A text and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// Such as `front of a sign`.
    pub on: &'static str,
    /// The letters without colours.
    pub text: String,
}

/// The letters of a text of the game.
pub fn letters(text: &Nbt) -> String {
    fn read(part: &Nbt, to: &mut String, deep: u32) {
        if deep > 32 || to.len() > LONGEST {
            return;
        }
        match part {
            Nbt::String(own) => to.push_str(own),
            Nbt::List(parts) => parts.iter().for_each(|part| read(part, to, deep + 1)),
            Nbt::Compound(fields) => {
                let own = ["text", "fallback", "translate", ""];
                let own = own.iter().find_map(|name| fields.get(name));
                for part in own.into_iter().chain(fields.get("extra")) {
                    read(part, to, deep + 1);
                }
            }
            _ => {}
        }
    }
    let mut letters = String::new();
    read(text, &mut letters, 0);
    letters
}

/// Texts one below the other.
fn lines(texts: Option<&Nbt>) -> String {
    let lines = texts.and_then(Nbt::as_list).unwrap_or_default().iter();
    // Pages keep what was typed beside what is shown.
    let shown = |line: &Nbt| match line.as_compound().and_then(|page| page.get("raw")) {
        Some(raw) => letters(raw),
        None => letters(line),
    };
    let lines = lines.map(shown).filter(|line| !line.trim().is_empty());
    let mut all = lines.collect::<Vec<_>>().join("\n");
    all.truncate(all.floor_char_boundary(LONGEST));
    all
}

/// The items a block holds.
pub fn items(block: &Compound) -> Vec<&Compound> {
    let many = block.get("Items").and_then(Nbt::as_list);
    let many = many.unwrap_or_default().iter();
    let single = ["Book", "RecordItem", "item"];
    let single = single.iter().filter_map(|name| block.get(name));
    many.chain(single).filter_map(Nbt::as_compound).collect()
}

/// Everything players have written on a block and in what it holds.
pub fn all(block: &Compound) -> Vec<Written> {
    let mut found = Vec::new();
    let mut put = |on, text: String| {
        if !text.trim().is_empty() {
            found.push(Written { on, text });
        }
    };
    for (side, on) in [
        ("front_text", "front of a sign"),
        ("back_text", "back of a sign"),
    ] {
        let side = block.get(side).and_then(Nbt::as_compound);
        put(on, lines(side.and_then(|side| side.get("messages"))));
    }
    if let Some(name) = block.get("CustomName") {
        put("name of a block", letters(name));
    }
    for item in items(block) {
        on_item(item, &mut put, 0);
    }
    found
}

/// The name somebody has given an item.
pub fn name(item: &Compound) -> Option<String> {
    let parts = item.get("components").and_then(Nbt::as_compound)?;
    parts.get("minecraft:custom_name").map(letters)
}

fn on_item(item: &Compound, put: &mut impl FnMut(&'static str, String), deep: u32) {
    let Some(parts) = item.get("components").and_then(Nbt::as_compound) else {
        return;
    };
    if let Some(name) = parts.get("minecraft:custom_name") {
        put("name of an item", letters(name));
    }
    put("text of an item", lines(parts.get("minecraft:lore")));
    for kind in [
        "minecraft:written_book_content",
        "minecraft:writable_book_content",
    ] {
        let Some(book) = parts.get(kind).and_then(Nbt::as_compound) else {
            continue;
        };
        let title = book.get("title").and_then(Nbt::as_compound);
        if let Some(title) = title.and_then(|title| title.get("raw")) {
            put("title of a book", letters(title));
        }
        put("pages of a book", lines(book.get("pages")));
    }
    if deep == DEEPEST {
        return;
    }
    for item in inside(item) {
        on_item(item, put, deep + 1);
    }
}

/// The items in an item, such as a shulker box or a bundle.
pub fn inside(item: &Compound) -> Vec<&Compound> {
    let parts = item.get("components").and_then(Nbt::as_compound);
    let kinds = ["minecraft:container", "minecraft:bundle_contents"];
    let lists = kinds.iter().filter_map(|kind| parts?.get(kind)?.as_list());
    let items = lists.flatten().filter_map(Nbt::as_compound);
    items
        .map(|one| one.get("item").and_then(Nbt::as_compound).unwrap_or(one))
        .collect()
}

/// The part of a long text around the words that were looked for.
pub fn around(text: &str, words: &str) -> String {
    let at = text.to_lowercase().find(words).unwrap_or_default();
    // In small letters a text can be longer.
    let from = text.floor_char_boundary(at.saturating_sub(80));
    match from {
        0 => text.to_owned(),
        from => format!("…{}", text.get(from..).unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(texts: &[&str]) -> Nbt {
        Nbt::List(texts.iter().map(|text| Nbt::from(*text)).collect())
    }

    #[test]
    fn signs_are_read_on_both_sides() {
        let red = Compound::new().with("text", "stuff").with("color", "red");
        let line = Compound::new()
            .with("text", "Kais ")
            .with("extra", vec![Nbt::from(red)]);
        let front = Nbt::List(vec![line.into(), "".into(), "keep out".into()]);
        let sign = Compound::new()
            .with("front_text", Compound::new().with("messages", front))
            .with(
                "back_text",
                Compound::new().with("messages", list(&["", ""])),
            );
        let read = all(&sign);
        assert_eq!(read.len(), 1);
        assert_eq!(
            (read[0].on, read[0].text.as_str()),
            ("front of a sign", "Kais stuff\nkeep out")
        );
    }

    #[test]
    fn books_are_found_in_a_box_in_a_chest() {
        let page = Compound::new().with("raw", Compound::new().with("text", "Obey me"));
        let book = Compound::new()
            .with("title", Compound::new().with("raw", "Orders"))
            .with("pages", vec![Nbt::from(page)]);
        let parts = Compound::new().with("minecraft:written_book_content", book);
        let book = Compound::new()
            .with("id", "minecraft:written_book")
            .with("components", parts);
        let slot = Compound::new().with("slot", 3).with("item", book);
        let parts = Compound::new()
            .with("minecraft:custom_name", "Post")
            .with("minecraft:container", vec![Nbt::from(slot)]);
        let shulker = Compound::new().with("components", parts);
        assert_eq!(name(&shulker).as_deref(), Some("Post"));
        let chest = Compound::new().with("Items", vec![Nbt::from(shulker)]);
        let texts: Vec<_> = all(&chest).into_iter().map(|one| one.text).collect();
        assert_eq!(texts, ["Post", "Orders", "Obey me"]);
    }

    #[test]
    fn items_in_one_another_end_somewhere() {
        let mut item = Compound::new().with(
            "components",
            Compound::new().with("minecraft:custom_name", "x"),
        );
        for _ in 0..100 {
            let parts = Compound::new()
                .with("minecraft:custom_name", "x")
                .with("minecraft:bundle_contents", vec![Nbt::from(item)]);
            item = Compound::new().with("components", parts);
        }
        let chest = Compound::new().with("Items", vec![Nbt::from(item)]);
        assert_eq!(all(&chest).len(), DEEPEST as usize + 1);
    }

    #[test]
    fn a_long_text_is_shown_where_the_words_are() {
        let text = format!("{}ÄÖ Secret door", "a".repeat(200));
        let part = around(&text, "secret");
        assert!(
            part.starts_with("…a") && part.contains("Secret door"),
            "{part}"
        );
        assert_eq!(around("Secret", "secret"), "Secret");
    }
}
