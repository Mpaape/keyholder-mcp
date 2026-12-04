//! Hides known values in output text.
//!
//! Besides the value itself it hides the forms a program commonly prints it
//! in: base64 (alone or inside a longer text, as in an HTTP Basic header),
//! hexadecimal, URL encoding, a JSON string, and each line of a value of
//! several lines (a private key). It is a defense, not a guarantee: a value that is
//! reversed, split or encoded some other way passes through.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

/// The shortest value that gets masked. Shorter values would wreck the output
/// (a secret "a" would mask every letter a) and are weak anyway.
pub const MIN_LEN: usize = 4;

/// The shortest encoded form or line that gets masked on its own: shorter
/// ones would match ordinary text by chance.
const MIN_DERIVED: usize = 8;

/// Replaces secret values with a label that names the reference.
#[derive(Default)]
pub struct Masker {
    /// Longest text first.
    entries: Vec<Entry>,
}

/// One text to hide and what replaces it.
struct Entry {
    text: String,
    label: String,
    /// A base64 form: the character on each side of it, when it is a base64
    /// character too, carries some bits of the value and goes with it.
    base64: bool,
}

impl Masker {
    /// Registers a value and the label that replaces it, such as the
    /// reference. Values shorter than [`MIN_LEN`] are ignored.
    pub fn add(&mut self, value: &str, label: &str) {
        if value.len() < MIN_LEN || self.entries.iter().any(|e| e.text == value) {
            return;
        }
        let label = format!("[hidden:{label}]");
        self.entries.push(Entry {
            text: value.to_owned(),
            label: label.clone(),
            base64: false,
        });
        let forms = base64_forms(value.as_bytes())
            .into_iter()
            .map(|form| (form, true))
            .chain(derived(value).into_iter().map(|form| (form, false)));
        for (text, base64) in forms {
            if text.len() >= MIN_DERIVED && !self.entries.iter().any(|e| e.text == text) {
                self.entries.push(Entry {
                    text,
                    label: label.clone(),
                    base64,
                });
            }
        }
        // Longest first, so a text that contains another is replaced whole.
        // The sort is stable: equal lengths keep their order.
        self.entries
            .sort_by_key(|e| std::cmp::Reverse(e.text.len()));
    }

    /// The length of the longest text this masker looks for.
    pub fn longest(&self) -> usize {
        self.entries.first().map_or(0, |e| e.text.len())
    }

    /// Returns the text with every registered value replaced.
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for entry in &self.entries {
            if out.contains(entry.text.as_str()) {
                out = entry.replace_in(&out);
            }
        }
        out
    }
}

impl Entry {
    fn replace_in(&self, text: &str) -> String {
        let is_base64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_');
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(found) = rest.find(self.text.as_str()) {
            let (mut start, mut end) = (found, found + self.text.len());
            if self.base64 {
                // Base64 characters are one byte each.
                if rest[..start].chars().next_back().is_some_and(is_base64) {
                    start -= 1;
                }
                if rest[end..].chars().next().is_some_and(is_base64) {
                    end += 1;
                }
            }
            out.push_str(&rest[..start]);
            out.push_str(&self.label);
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }
}

/// The other forms a value is commonly printed in, besides base64.
fn derived(value: &str) -> Vec<String> {
    let hex: String = value.bytes().map(|byte| format!("{byte:02x}")).collect();
    let mut forms = vec![hex.to_ascii_uppercase(), hex];
    let percent = percent_encoded(value);
    if percent != value {
        forms.push(percent.to_ascii_lowercase());
        forms.push(percent);
    }
    // As the content of a JSON string: quotes, backslashes and control
    // characters escaped.
    if let Ok(json) = serde_json::to_string(value)
        && let Some(inner) = json.strip_prefix('"').and_then(|j| j.strip_suffix('"'))
        && inner != value
    {
        forms.push(inner.to_owned());
    }
    if value.contains('\n') {
        // The lines of a key, without the armour lines every key shares.
        forms.extend(
            value
                .lines()
                .map(str::trim)
                .filter(|line| !line.starts_with("-----"))
                .map(str::to_owned),
        );
    }
    forms
}

/// What base64 text contains when the encoded bytes contain `value`.
///
/// Base64 turns 3 bytes into 4 characters, so the characters depend on where
/// the value starts: at a multiple of 3, or 1 or 2 bytes after one (as the
/// password does in `user:password`). For each of the three positions, the
/// characters that depend only on the value are computed; the first and last
/// ones, shared with the neighbouring bytes, are left out. The standard and
/// the URL-safe alphabets are both covered.
fn base64_forms(value: &[u8]) -> Vec<String> {
    let mut forms = Vec::new();
    for offset in 0..3usize {
        let mut bytes = vec![0u8; offset];
        bytes.extend_from_slice(value);
        let encoded = STANDARD_NO_PAD.encode(&bytes);
        // Characters that also carry bits of the bytes before the value.
        let skip = [0, 2, 3][offset];
        let Some(core) = encoded.get(skip..) else {
            continue;
        };
        // When the value ends the encoded bytes, the last character is
        // whole; when more bytes follow, it carries their bits too.
        forms.push(core.to_owned());
        if bytes.len() % 3 != 0 {
            forms.push(core[..core.len().saturating_sub(1)].to_owned());
        }
    }
    let url_safe: Vec<String> = forms
        .iter()
        .map(|form| form.replace('+', "-").replace('/', "_"))
        .filter(|form| !forms.contains(form))
        .collect();
    forms.extend(url_safe);
    forms
}

/// The value as it appears in a URL: every byte except letters, digits and
/// `-._~` written as `%XX`.
fn percent_encoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

    use super::*;

    const HIDDEN: &str = "[hidden:vault://p/TOKEN]";

    fn masker(value: &str) -> Masker {
        let mut m = Masker::default();
        m.add(value, "vault://p/TOKEN");
        m
    }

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
        let m = Masker::default();
        assert_eq!(m.mask("nothing to do"), "nothing to do");
        assert_eq!(m.longest(), 0);
    }

    /// What `curl -v -u user:password` prints: the pair in base64. Whatever
    /// comes before and after the value, no part of its base64 is left.
    #[test]
    fn masks_base64_wherever_the_value_starts() {
        let value = "tok-fake-not-a-real-value";
        let m = masker(value);
        for before in ["", "a", "ab", "abc", "user:", "service-account:"] {
            for after in ["", "\n", "!!", "xyz"] {
                let encoded = STANDARD.encode(format!("{before}{value}{after}"));
                let shown = m.mask(&format!("Authorization: Basic {encoded}"));
                assert!(shown.contains(HIDDEN), "{before:?}{after:?}: {shown}");
                // Every character that carried a bit of the value is gone:
                // what is left is the text before and after it, less at
                // most the one neighbour that goes with the value.
                let left = shown
                    .replace(HIDDEN, "")
                    .replace("Authorization: Basic ", "");
                let (start, end) = (before.len(), before.len() + value.len());
                let (first, last) = (start * 8 / 6, (end * 8 - 1) / 6);
                let (kept_before, kept_after) = (&encoded[..first], &encoded[last + 1..]);
                let as_expected = (0..=1usize).any(|x| {
                    (0..=1usize).any(|y| {
                        let b = kept_before.len().saturating_sub(x);
                        let a = y.min(kept_after.len());
                        left == format!("{}{}", &kept_before[..b], &kept_after[a..])
                    })
                });
                assert!(
                    as_expected,
                    "{before:?}{after:?}: left {left:?}, wanted {kept_before:?} + {kept_after:?} of {encoded}"
                );
            }
        }
    }

    #[test]
    fn masks_url_safe_base64() {
        // Bytes whose base64 has + and / in the standard alphabet.
        let value = "\u{3ff}\u{3fe}>>??~~\u{3ff}";
        let m = masker(value);
        let encoded = URL_SAFE_NO_PAD.encode(value);
        assert!(encoded.contains('-') || encoded.contains('_'), "{encoded}");
        assert_eq!(m.mask(&format!("jwt={encoded}")), format!("jwt={HIDDEN}"));
    }

    #[test]
    fn masks_url_and_json_encodings() {
        let value = "p@ss w/\"quotes\"&more";
        let m = masker(value);
        assert_eq!(
            m.mask("GET /login?pw=p%40ss%20w%2F%22quotes%22%26more HTTP/1.1"),
            format!("GET /login?pw={HIDDEN} HTTP/1.1")
        );
        assert_eq!(
            m.mask("pw=p%40ss%20w%2f%22quotes%22%26more"),
            format!("pw={HIDDEN}")
        );
        assert_eq!(
            m.mask(r#"{"password":"p@ss w/\"quotes\"&more"}"#),
            format!(r#"{{"password":"{HIDDEN}"}}"#)
        );
    }

    #[test]
    fn masks_hexadecimal() {
        let m = masker("tok-fake");
        assert_eq!(
            m.mask("dump: 746f6b2d66616b65 end"),
            format!("dump: {HIDDEN} end")
        );
        assert_eq!(m.mask("746F6B2D66616B65"), HIDDEN);
    }

    #[test]
    fn masks_each_line_of_a_value_of_several_lines() {
        // The shape of a key file: armour lines around lines of base64.
        let armour = |edge: &str| format!("-----{edge} FAKE {} KEY-----", "PRIVATE");
        let key = format!(
            "{}\nAAAAfakefakefakefake0123456789\nBBBBfakefakefakefake9876543210\n{}\n",
            armour("BEGIN"),
            armour("END")
        );
        let m = masker(&key);
        // Echoed whole, and echoed re-indented line by line.
        assert_eq!(m.mask(&key), HIDDEN);
        let indented = "    AAAAfakefakefakefake0123456789\n    BBBBfakefakefakefake9876543210";
        assert_eq!(m.mask(indented), format!("    {HIDDEN}\n    {HIDDEN}"));
    }

    #[test]
    fn short_derived_forms_are_not_registered() {
        // "abc1" is 6 characters in base64: too short to be told apart from
        // ordinary text. Its hexadecimal form is 8, and is hidden.
        let m = masker("abc1");
        assert_eq!(m.mask("YWJjMQ"), "YWJjMQ");
        assert_eq!(m.mask("abc1"), HIDDEN);
        assert_eq!(m.mask("61626331"), HIDDEN);
        assert_eq!(m.longest(), 8);
    }
}
