//! Lists of texts, where each text is known by its number.

use foldhash::HashMap;

/// All the texts behind each other in one long one. That's a lot faster to make than
/// a `Vec<String>`, which has to find a place in memory for each text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Texts {
    all: String,
    /// Where each text ends. The next one starts there.
    ends: Vec<usize>,
}

impl Texts {
    /// Returns `None` if the lengths don't fit the text.
    pub fn new(all: String, lengths: &[i64]) -> Option<Texts> {
        let mut ends = Vec::with_capacity(lengths.len());
        let mut end: usize = 0;
        for length in lengths {
            end = end.checked_add(usize::try_from(*length).ok()?)?;
            // Also refuses to cut a letter in two.
            if !all.is_char_boundary(end) {
                return None;
            }
            ends.push(end);
        }
        (end == all.len()).then_some(Texts { all, ends })
    }

    pub fn push(&mut self, text: &str) {
        self.all.push_str(text);
        self.ends.push(self.all.len());
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn get(&self, number: i64) -> &str {
        let number = number as usize;
        let start = if number == 0 {
            0
        } else {
            self.ends[number - 1]
        };
        &self.all[start..self.ends[number]]
    }

    pub fn all(&self) -> &str {
        &self.all
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|number| self.get(number as i64))
    }
}

/// Gives every different text a number: 0 for the first one, then 1, 2 and so on.
#[derive(Default)]
pub struct Numbering {
    numbers: HashMap<String, i64>,
    texts: Texts,
}

impl Numbering {
    pub fn number(&mut self, text: &str) -> i64 {
        if let Some(number) = self.numbers.get(text) {
            return *number;
        }
        let number = self.texts.len() as i64;
        self.numbers.insert(text.to_string(), number);
        self.texts.push(text);
        number
    }

    pub fn into_texts(self) -> Texts {
        self.texts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_gets_the_same_number() {
        let mut numbering = Numbering::default();
        let numbers = ["日本", "", "pear", "日本", ""].map(|text| numbering.number(text));
        assert_eq!(numbers, [0, 1, 2, 0, 1]);
        let texts = numbering.into_texts();
        assert_eq!(texts.iter().collect::<Vec<_>>(), ["日本", "", "pear"]);
    }

    #[test]
    fn refuses_lengths_that_do_not_fit() {
        let texts = |lengths: &[i64]| Texts::new("日本".to_string(), lengths);
        assert!(texts(&[3, 3]).is_some());
        assert!(texts(&[6, 0]).is_some());
        for wrong in [&[3][..], &[2, 4], &[3, 4], &[7, -1], &[i64::MAX, i64::MAX]] {
            assert_eq!(texts(wrong), None, "{wrong:?}");
        }
    }
}
