//! What is being typed.
#[derive(Default)]
pub struct Field {
    pub text: String,
    /// Where the caret is, and where the selection began. Both are bytes.
    pub at: usize,
    pub from: usize,
    /// What it was before, and what was taken back.
    before: Vec<(String, usize)>,
    after: Vec<(String, usize)>,
    /// The last change was one more letter of a word.
    word: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Letter,
    Word,
    All,
}

impl Field {
    /// One with this in it, for choosing parts of it the same way.
    pub fn of(text: &str) -> Self {
        Self { text: text.to_owned(), ..Self::default() }
    }
    pub fn range(&self) -> (usize, usize) {
        (self.at.min(self.from), self.at.max(self.from))
    }
    pub fn selected(&self) -> &str {
        let (a, b) = self.range();
        &self.text[a..b]
    }
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.range();
        if a == b && s.is_empty() {
            return;
        }
        // A word is taken back in one go.
        let word = a == b && s.chars().count() == 1 && !s.contains(char::is_whitespace);
        if !(word && self.word) {
            self.before.push((self.text.clone(), self.at));
            if self.before.len() > 200 {
                self.before.remove(0);
            }
        }
        self.word = word;
        self.after.clear();
        self.text.replace_range(a..b, s);
        self.at = a + s.len();
        self.from = self.at;
    }
    pub fn take(&mut self) -> String {
        std::mem::take(self).text
    }
    /// Takes back the last change, or with `again` what was taken back.
    pub fn undo(&mut self, again: bool) {
        let (from, to) = if again { (&mut self.after, &mut self.before) } else { (&mut self.before, &mut self.after) };
        if let Some((text, at)) = from.pop() {
            to.push((std::mem::replace(&mut self.text, text), self.at));
            (self.at, self.from, self.word) = (at, at, false);
        }
    }
    /// Selects the word at a place.
    pub fn word(&mut self, at: usize) {
        self.place(at, false);
        let same = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        self.from = self.text[..self.at].rfind(|c: char| !same(c)).map_or(0, |i| i + self.text[i..].chars().next().map_or(1, char::len_utf8));
        self.at += self.text[self.at..].find(|c: char| !same(c)).unwrap_or(self.text.len() - self.at);
    }
    pub fn all(&mut self) {
        (self.from, self.at) = (0, self.text.len());
    }
    /// A place that is not in the middle of a letter.
    pub fn place(&mut self, at: usize, keep: bool) {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.at = at;
        if !keep {
            self.from = at;
        }
    }
    fn next(&self, back: bool, by: Step) -> usize {
        let gap = |c: char| c.is_whitespace();
        if back {
            let before = &self.text[..self.at];
            match by {
                Step::All => before.rfind('\n').map_or(0, |i| if i + 1 == self.at { i } else { i + 1 }),
                Step::Letter => before.char_indices().next_back().map_or(0, |(i, _)| i),
                Step::Word => {
                    let end = before.trim_end_matches(gap);
                    end.rfind(gap).map_or(0, |i| i + end[i..].chars().next().map_or(1, char::len_utf8))
                }
            }
        } else {
            let after = &self.text[self.at..];
            self.at
                + match by {
                    Step::All => after.find('\n').unwrap_or(after.len()),
                    Step::Letter => after.chars().next().map_or(0, char::len_utf8),
                    Step::Word => {
                        let word = after.find(gap).unwrap_or(after.len());
                        word + after[word..].find(|c| !gap(c)).unwrap_or(after.len() - word)
                    }
                }
        }
    }
    pub fn go(&mut self, back: bool, by: Step, keep: bool) {
        let (a, b) = self.range();
        // An arrow key first lets go of the selection.
        let to = if a != b && !keep && by == Step::Letter { if back { a } else { b } } else { self.next(back, by) };
        self.place(to, keep);
    }
    pub fn delete(&mut self, back: bool, by: Step) {
        if self.at == self.from {
            self.from = self.next(back, by);
        }
        self.insert("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_moving_and_deleting() {
        let mut f = Field::default();
        f.insert("open the été folder");
        f.go(true, Step::Word, false);
        assert_eq!(&f.text[f.at..], "folder");
        f.go(true, Step::Letter, false);
        f.delete(true, Step::Letter);
        assert_eq!(f.text, "open the ét folder");
        f.delete(true, Step::Word);
        assert_eq!(f.text, "open the  folder");
        f.go(false, Step::All, true);
        assert_eq!(f.selected(), " folder");
        f.insert("!");
        assert_eq!(f.text, "open the !");
        f.all();
        f.go(true, Step::Letter, false);
        assert_eq!((f.at, f.from), (0, 0));
        f.delete(true, Step::Letter);
        assert_eq!(f.take(), "open the !");
        assert_eq!((f.text.as_str(), f.at), ("", 0));
    }

    #[test]
    fn changes_are_taken_back_word_by_word() {
        let mut f = Field::default();
        for c in "open it".chars() {
            f.insert(c.encode_utf8(&mut [0; 4]));
        }
        f.undo(false);
        assert_eq!(f.text, "open ");
        f.undo(true);
        assert_eq!((f.text.as_str(), f.at), ("open it", 7));
        f.word(2);
        assert_eq!(f.selected(), "open");
        f.insert("");
        assert_eq!(f.text, " it");
        f.undo(false);
        assert_eq!(f.text, "open it");
        f.undo(false);
        f.undo(false);
        f.undo(false);
        f.undo(false);
        assert_eq!(f.text, "");
    }
}
