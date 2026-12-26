//! Where the values that laws are run on come from.
//!
//! A value is built from a sequence of choices, each a number in which 0 is the
//! simplest. The sequence is recorded, so a failing case can be repeated, and
//! made smaller without knowing anything about the types: fewer and lower
//! choices give simpler values.

/// A sequence of choices: replayed first, then random or all zero.
#[derive(Debug)]
pub struct Source {
    replay: Vec<u64>,
    random: Option<u64>,
    taken: Vec<u64>,
}

impl Source {
    /// Random choices, always the same ones for the same `seed`.
    pub fn random(seed: u64) -> Self {
        Self {
            replay: Vec::new(),
            random: Some(seed),
            taken: Vec::new(),
        }
    }

    /// The given choices, then zeros.
    pub fn replay(choices: Vec<u64>) -> Self {
        Self {
            replay: choices,
            random: None,
            taken: Vec::new(),
        }
    }

    /// The choices taken so far, each within its bound.
    pub fn taken(&self) -> &[u64] {
        &self.taken
    }

    /// A number from 0 to `max`, both included.
    pub fn up_to(&mut self, max: u64) -> u64 {
        self.choice(max, |state| below(state, max))
    }

    /// The next choice: replayed, or made by `random`, or 0.
    fn choice(&mut self, max: u64, random: impl FnOnce(&mut u64) -> u64) -> u64 {
        let choice = match (self.replay.get(self.taken.len()), &mut self.random) {
            (Some(&choice), _) => choice.min(max),
            (None, Some(state)) => random(state),
            (None, None) => 0,
        };
        self.taken.push(choice);
        choice
    }

    /// One of `options`, the first being the simplest.
    ///
    /// # Panics
    /// If `options` is empty.
    pub fn pick<T: Copy>(&mut self, options: &[T]) -> T {
        assert!(!options.is_empty(), "nothing to pick from");
        options[self.up_to(options.len() as u64 - 1) as usize]
    }

    /// At most `max` items, each made by `item`, and about half that many on
    /// average.
    pub fn list<T>(&mut self, max: usize, mut item: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let mut items = Vec::new();
        let go_on = (max as u64 / 2).max(3);
        // The choice to go on stands next to the item, so that dropping both
        // from the sequence drops the item.
        while items.len() < max && self.up_to(go_on) != 0 {
            items.push(item(self));
        }
        items
    }

    /// An integer from 0 to `max`: often small, sometimes next to `max`. It is
    /// one choice, the integer itself, so that it can be lowered step by step.
    fn integer(&mut self, max: u64) -> u64 {
        self.choice(max, |state| match below(state, 7) {
            0..=3 => below(state, max.min(15)),
            4 | 5 => below(state, max.min(300)),
            6 => max - below(state, max.min(3)),
            _ => below(state, max),
        })
    }
}

/// A random number from 0 to `max`, both included.
fn below(state: &mut u64, max: u64) -> u64 {
    let raw = split_mix(state);
    if max == u64::MAX {
        raw
    } else {
        raw % (max + 1)
    }
}

/// SplitMix64.
fn split_mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A type that a law can take.
///
/// `draw` must depend on nothing but the source.
pub trait Value: Sized {
    /// Build a value from choices.
    fn draw(source: &mut Source) -> Self;
}

macro_rules! unsigned {
    ($($t:ty)*) => {$(
        impl Value for $t {
            fn draw(source: &mut Source) -> Self {
                source.integer(<$t>::MAX as u64) as $t
            }
        }
    )*};
}
unsigned!(u8 u16 u32 u64 usize);

macro_rules! signed {
    ($($t:ty)*) => {$(
        impl Value for $t {
            fn draw(source: &mut Source) -> Self {
                let size = source.integer(<$t>::MAX as u64) as $t;
                // !size is -size - 1, so that MIN is reached.
                if source.up_to(1) == 0 { size } else { !size }
            }
        }
    )*};
}
signed!(i8 i16 i32 i64 isize);

impl Value for bool {
    fn draw(source: &mut Source) -> Self {
        source.up_to(1) == 1
    }
}

impl Value for char {
    fn draw(source: &mut Source) -> Self {
        source.pick(&[
            'a',
            'b',
            'z',
            'A',
            '0',
            ' ',
            '"',
            '\\',
            '\0',
            '\n',
            'é',
            '→',
            '\u{10ffff}',
        ])
    }
}

impl Value for String {
    fn draw(source: &mut Source) -> Self {
        source.list(12, char::draw).into_iter().collect()
    }
}

impl<T: Value> Value for Option<T> {
    fn draw(source: &mut Source) -> Self {
        (source.up_to(3) != 0).then(|| T::draw(source))
    }
}

impl<T: Value> Value for Vec<T> {
    fn draw(source: &mut Source) -> Self {
        source.list(24, T::draw)
    }
}

impl<T: Value, const N: usize> Value for [T; N] {
    fn draw(source: &mut Source) -> Self {
        core::array::from_fn(|_| T::draw(source))
    }
}

macro_rules! tuple {
    ($($t:ident)+) => {
        impl<$($t: Value),+> Value for ($($t,)+) {
            fn draw(source: &mut Source) -> Self {
                ($($t::draw(source),)+)
            }
        }
    };
}
tuple!(A);
tuple!(A B);
tuple!(A B C);
tuple!(A B C D);
