//! Hides known values in output text.
//!
//! It is a defense, not a guarantee: it only matches the exact value. An
//! encoded (base64, hex, URL-encoded) or split value passes through unmasked.

/// The shortest value that gets masked. Shorter values would wreck the output
/// (a secret "a" would mask every letter a) and are weak anyway.
pub const MIN_LEN: usize = 4;

/// Replaces secret values with a label that names the reference.
#[derive(Default)]
pub struct Masker {
    /// (value, label), longest value first.
    pairs: Vec<(String, String)>,
}

impl Masker {
    /// Registers a value and the label that replaces it, such as the
    /// reference. Values shorter than [`MIN_LEN`] are ignored.
    pub fn add(&mut self, value: &str, label: &str) {
        if value.len() < MIN_LEN || self.pairs.iter().any(|(v, _)| v == value) {
            return;
        }
        self.pairs
            .push((value.to_owned(), format!("[hidden:{label}]")));
        // Longest values first, so a value that contains another is replaced
        // whole. The sort is stable: equal lengths keep their order.
        self.pairs
            .sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
    }

    /// Returns the text with every registered value replaced.
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (value, label) in &self.pairs {
            if out.contains(value.as_str()) {
                out = out.replace(value.as_str(), label);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_longest_first_and_ignores_short_values() {
        let mut m = Masker::default();
        m.add("abcd1234", "vault://p/TOKEN");
        m.add("abcd1234XYZ", "vault://p/LONG");
        m.add("abc", "vault://p/SHORT"); // ignored: shorter than MIN_LEN
        assert_eq!(
            m.mask("t=abcd1234 l=abcd1234XYZ c=abc"),
            "t=[hidden:vault://p/TOKEN] l=[hidden:vault://p/LONG] c=abc"
        );
    }

    #[test]
    fn empty_masker_changes_nothing() {
        assert_eq!(Masker::default().mask("nothing to do"), "nothing to do");
    }
}
