use std::collections::{BTreeMap, HashMap};

use soulkit_api::record;
use soulkit_api::tools::Tool;
use soulkit_server::sdk::{BlockPos, BlockState, World};
use soulmcp_core::gate::Call;
use soulmcp_core::told::{Question, Stop};

use super::super::places::{find, plain};
use super::super::{Own, Reply};
use super::area::Area;

/// Blocks that are counted in one call.
const MOST_COUNTED: u64 = 1 << 24;
/// Blocks that are told one by one.
const MOST_SHOWN: u64 = 1 << 21;
/// Columns of a box, so that not too many chunks are read.
const MOST_COLUMNS: u64 = 1 << 18;
/// What stands for a block. No digits, which count in the packed form, and nothing JSON would
/// write with a second letter.
const LETTERS: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#%&*+=$!:;,/<>()[]{}^|_-@";

record! {
    /// Which blocks, and how to tell them.
    pub struct Input {
        /// The world; without it the main world.
        world: Option<String>,
        /// One corner.
        from: BlockPos,
        /// The opposite corner. Both belong to the box.
        to: BlockPos,
        /// `counts`: how many of each kind. `layers`: a letter for each block, layer by layer from
        /// below. `packed`: the same with a number before letters that repeat.
        r#as: String = "counts".to_owned(),
        /// Whether to tell states apart, such as the way stairs face.
        states: bool = false,
    }
}

record! {
    /// One or several layers that are the same.
    pub struct Layer {
        /// Its height.
        y: i32,
        /// If those above are the same: up to which height.
        up_to: Option<i32>,
        /// Rows from north to south, letters from west to east.
        rows: Vec<String>,
    }
}

record! {
    /// The blocks.
    pub struct Answer {
        /// The world.
        world: String,
        /// The lowest northwestern corner.
        from: BlockPos,
        /// The highest southeastern corner.
        to: BlockPos,
        /// How many blocks the box has.
        blocks: u64,
        /// How many of each kind.
        counts: Option<BTreeMap<String, u64>>,
        /// What the letters mean. `?` is in a chunk nobody has been to yet.
        legend: Option<BTreeMap<String, String>>,
        /// The layers from below.
        layers: Option<Vec<Layer>>,
        /// If not all layers fit: the `y` of the next one. Ask again from there.
        next_y: Option<i32>,
        /// Chunks nobody has been to yet: their blocks are not counted, and looking does not make
        /// them.
        missing_chunks: u32,
    }
}

pub struct Blocks;

/// The names of states, asked once for each.
struct Names {
    known: HashMap<u32, String>,
    has_states: bool,
}

impl Names {
    fn of(&mut self, state: BlockState) -> &str {
        self.known.entry(state.0).or_insert_with(|| {
            let text = state.text().unwrap_or_default();
            let kind = text.split('[').next().unwrap_or_default();
            plain(if self.has_states { &text } else { kind })
        })
    }
}

impl Own for Blocks {
    type Input = Input;
    type Output = Answer;

    fn tool() -> Tool {
        let text = "The blocks of a box: how many of each kind, or each block layer by layer. \
            world.map shows a place faster, world.heights finds one to build.";
        Tool::read("world.blocks", text)
            .title("Blocks of a box")
            .long()
    }

    fn check(call: &Call<'_>, input: &Input) -> Result<Option<Question>, Stop> {
        let (world, _) = find(call, input.world.as_deref())?;
        let area = Area::new(input.from, input.to);
        area.is_in(world)?;
        let most = match input.r#as.as_str() {
            "counts" => MOST_COUNTED,
            "layers" | "packed" => MOST_SHOWN,
            other => {
                let why = format!("`as` is counts, layers or packed, not {other}.");
                return Err(Stop::Refused(why));
            }
        };
        let [x, y, z] = area.size();
        let blocks = x.saturating_mul(y).saturating_mul(z);
        if blocks > most || x.saturating_mul(z) > MOST_COLUMNS {
            return Err(Stop::Refused(format!(
                "The box has {x} x {y} x {z} blocks. At most {most} are possible in this form, and \
                 {MOST_COLUMNS} in a layer."
            )));
        }
        Ok(None)
    }

    fn run(call: &Call<'_>, input: Input) -> Result<Reply<Answer>, Stop> {
        let (world, name) = find(call, input.world.as_deref())?;
        let area = Area::new(input.from, input.to);
        let corner = |[x, y, z]: [i32; 3]| BlockPos { x, y, z };
        let mut names = Names {
            known: HashMap::new(),
            has_states: input.states,
        };
        let mut answer = Answer {
            world: name,
            from: corner(area.from),
            to: corner(area.to),
            blocks: area.size().iter().product(),
            counts: None,
            legend: None,
            layers: None,
            next_y: None,
            missing_chunks: 0,
        };
        if input.r#as == "counts" {
            let (counts, missing) = count(call, world, area, &mut names)?;
            answer.counts = Some(counts);
            answer.missing_chunks = missing;
            return Ok(answer.into());
        }
        let (letters, kinds, missing) = letters(call, world, area, &mut names)?;
        answer.missing_chunks = missing;
        // Some room for the other fields.
        let room = call.settings().answers.size_kb * 800;
        let legend = legend(kinds)?;
        let used: usize = legend.values().map(|name| name.len() + 8).sum();
        let room = room.saturating_sub(used);
        let is_packed = input.r#as == "packed";
        let (layers, next) = layers(&letters, area, is_packed, room)?;
        answer.legend = Some(legend.into_iter().collect());
        answer.layers = Some(layers);
        answer.next_y = next;
        Ok(answer.into())
    }
}

fn count(
    call: &Call<'_>,
    world: World,
    area: Area,
    names: &mut Names,
) -> Result<(BTreeMap<String, u64>, u32), Stop> {
    let mut counts = BTreeMap::new();
    let mut some = Vec::new();
    let missing = area.read(call, world, |part, section| {
        let Some(blocks) = section.indices() else {
            return;
        };
        some.clear();
        some.resize(section.palette().len(), 0_u64);
        for (_, place) in part.places() {
            let index = blocks.get(place).copied().unwrap_or_default();
            if let Some(count) = some.get_mut(usize::from(index)) {
                *count += 1;
            }
        }
        for (state, count) in section.palette().iter().zip(&some) {
            if *count > 0 {
                *counts.entry(state.0).or_insert(0) += count;
            }
        }
    })?;
    let mut named = BTreeMap::new();
    for (state, count) in counts {
        let name = names.of(BlockState(state)).to_owned();
        *named.entry(name).or_insert(0) += count;
    }
    Ok((named, missing))
}

/// Which kind each block of the box is, by layers from below, then rows from the north: 0 is
/// unknown, the others are one more than their place in the list of kinds.
type Letters = (Vec<u16>, Vec<String>, u32);

fn letters(call: &Call<'_>, world: World, area: Area, names: &mut Names) -> Result<Letters, Stop> {
    let [width, height, depth] = area.size().map(|size| usize::try_from(size).unwrap_or(0));
    let mut letters = vec![0; width * height * depth];
    let (mut kinds, mut numbers) = (Vec::new(), HashMap::new());
    let missing = area.read(call, world, |part, section| {
        let Some(blocks) = section.indices() else {
            return;
        };
        // Only those that are in the box get a letter.
        let mut palette = vec![0; section.palette().len()];
        for (inside, place) in part.places() {
            let index = usize::from(blocks.get(place).copied().unwrap_or_default());
            let Some(number) = palette.get_mut(index) else {
                continue;
            };
            if *number == 0 {
                let Some(state) = section.palette().get(index) else {
                    continue;
                };
                let name = names.of(*state);
                *number = numbers.get(name).copied().unwrap_or_else(|| {
                    kinds.push(name.to_owned());
                    let number = u16::try_from(kinds.len()).unwrap_or(u16::MAX);
                    numbers.insert(name.to_owned(), number);
                    number
                });
            }
            let mut at = [0; 3];
            for (((at, inside), corner), from) in
                at.iter_mut().zip(inside).zip(part.corner).zip(area.from)
            {
                let inside = i32::try_from(inside).unwrap_or_default();
                *at = usize::try_from(corner + inside - from).unwrap_or_default();
            }
            let [x, y, z] = at;
            if let Some(letter) = letters.get_mut((y * depth + z) * width + x) {
                *letter = *number;
            }
        }
    })?;
    Ok((letters, kinds, missing))
}

/// The letter of a kind, by its number.
fn letter(number: u16) -> Option<char> {
    match number {
        0 => Some('?'),
        1..=u16::MAX => LETTERS.chars().nth(usize::from(number) - 1),
    }
}

fn legend(kinds: Vec<String>) -> Result<HashMap<String, String>, Stop> {
    let many = kinds.len();
    let letters = (1..).map_while(letter).map(String::from);
    let legend: HashMap<_, _> = letters.zip(kinds).collect();
    if legend.len() < many {
        return Err(Stop::Refused(format!(
            "The box has {many} different blocks, and there are {} letters: take a smaller box, \
             leave out `states`, or take counts.",
            LETTERS.len()
        )));
    }
    Ok(legend)
}

/// The layers as text, as many as there is room for, and the height of the next one.
fn layers(
    letters: &[u16],
    area: Area,
    is_packed: bool,
    room: usize,
) -> Result<(Vec<Layer>, Option<i32>), Stop> {
    let [width, _, depth] = area.size().map(|size| usize::try_from(size).unwrap_or(0));
    let (mut layers, mut used) = (Vec::<Layer>::new(), 0);
    for (y, layer) in (area.from[1]..).zip(letters.chunks(width * depth)) {
        let rows = layer.chunks(width);
        let rows: Vec<String> = rows
            .map(|row| {
                let letters = row.iter().map(|number| letter(*number).unwrap_or('?'));
                if is_packed {
                    packed(letters)
                } else {
                    letters.collect()
                }
            })
            .collect();
        if let Some(last) = layers.last_mut().filter(|last| last.rows == rows) {
            last.up_to = Some(y);
            continue;
        }
        used += rows.iter().map(|row| row.len() + 3).sum::<usize>() + 40;
        if used > room {
            if layers.is_empty() {
                let why = "One layer of this box is more than an answer holds: take a smaller box, \
                    or counts.";
                return Err(Stop::refused(why));
            }
            return Ok((layers, Some(y)));
        }
        layers.push(Layer {
            y,
            up_to: None,
            rows,
        });
    }
    Ok((layers, None))
}

/// `AAAAB` as `4AB`.
fn packed(letters: impl Iterator<Item = char>) -> String {
    let (mut text, mut letters) = (String::new(), letters.peekable());
    while let Some(letter) = letters.next() {
        let mut count = 1;
        while letters.next_if_eq(&letter).is_some() {
            count += 1;
        }
        if count > 1 {
            text += &count.to_string();
        }
        text.push(letter);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(to: [i32; 3]) -> Area {
        let from = BlockPos { x: 0, y: 64, z: 0 };
        let [x, y, z] = to;
        Area::new(from, BlockPos { x, y, z })
    }

    #[test]
    fn layers_that_are_the_same_are_told_once() {
        // Two rows of three blocks, four layers.
        let layer = |letter| [1, 1, letter, 1, 1, 1];
        let letters = [layer(1), layer(1), layer(2), layer(0)].concat();
        let (layers, next) = super::layers(&letters, area([2, 67, 1]), false, 1000).unwrap();
        let told = layers
            .iter()
            .map(|layer| (layer.y, layer.up_to, layer.rows.join("/")));
        let told: Vec<_> = told.collect();
        let expected = [
            (64, Some(65), "AAA/AAA"),
            (66, None, "AAB/AAA"),
            (67, None, "AA?/AAA"),
        ];
        assert_eq!(
            told,
            expected.map(|(y, up_to, rows)| (y, up_to, rows.to_owned()))
        );
        assert_eq!(next, None);
        // Without room for all of them it says where to go on.
        let (layers, next) = super::layers(&letters, area([2, 67, 1]), true, 60).unwrap();
        assert_eq!(layers[0].rows, ["3A", "3A"]);
        assert_eq!((layers.len(), next), (1, Some(66)));
        super::layers(&letters, area([2, 67, 1]), true, 20).unwrap_err();
    }

    #[test]
    fn repeated_letters_are_packed() {
        assert_eq!(packed("AAAABCC".chars()), "4AB2C");
        assert_eq!(packed("".chars()), "");
    }

    #[test]
    fn every_letter_means_one_block() {
        assert!(!LETTERS.contains(['"', '\\', '?']));
        assert!(!LETTERS.contains(|letter: char| letter.is_ascii_digit()));
        let kinds: Vec<_> = (0..LETTERS.len()).map(|kind| kind.to_string()).collect();
        assert_eq!(legend(kinds.clone()).unwrap().len(), LETTERS.len());
        legend([kinds, vec!["more".to_owned()]].concat()).unwrap_err();
    }
}
