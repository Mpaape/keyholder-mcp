//! Replaces what changes between two runs (timestamps, durations, ids) by a
//! name for its shape, so a transcript can be compared with the recorded one.

use std::sync::LazyLock;

use regex::Regex;

/// (pattern, replacement), applied in this order to every line.
const RULES: &[(&str, &str)] = &[
    (
        r"[0-9]{4}/[0-9]{2}/[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}",
        "<timestamp>",
    ),
    (r"dur=[0-9.]+(ms|s|µs)", "dur=<duration>"),
    (
        r#""token_ttl_seconds": [1-9][0-9]*"#,
        r#""token_ttl_seconds": <ttl>"#,
    ),
    (
        r"Date: [A-Z][a-z]{2}, [0-9]{2} [A-Z][a-z]{2} [0-9]{4} [0-9:]{8} GMT",
        "Date: <date>",
    ),
    (r"curl/[0-9.]+", "curl/<version>"),
    (
        r#""token_expire_time": "[^"]*""#,
        r#""token_expire_time": "<time>""#,
    ),
    (
        r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+(Z|[+-][0-9:]+)",
        "<time>",
    ),
    (
        r"vault-token-([A-Za-z0-9_-]+)-[0-9]{9,}-[A-Za-z0-9]+",
        "vault-token-${1}-<id>",
    ),
    (r#""UserId": "[A-Za-z0-9]+""#, r#""UserId": "<id>""#),
    (r"(pki/issue/[A-Za-z0-9_-]+/)[A-Za-z0-9]+", "${1}<id>"),
    (r"kh://[a-z0-9]{8}", "kh://<id>"),
    (r"[^\s]*/kh-tutorial-[A-Za-z0-9]+", "<work>"),
    (
        r#""expires_in_seconds": [0-9]+"#,
        r#""expires_in_seconds": <seconds>"#,
    ),
];

static COMPILED: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    RULES
        .iter()
        .filter_map(|(pattern, replacement)| Some((Regex::new(pattern).ok()?, *replacement)))
        .collect()
});

/// The text with every volatile part replaced. Line ends are kept as they
/// are, including a missing one at the end.
pub fn normalize(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            COMPILED
                .iter()
                .fold(line.to_owned(), |line, (re, replacement)| {
                    re.replace_all(&line, *replacement).into_owned()
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_compiles() {
        assert_eq!(COMPILED.len(), RULES.len());
    }

    #[test]
    fn replaces_what_changes_between_runs() {
        let cases = [
            (
                "2026/12/04 01:02:03 audit cmd=\"curl\" dur=12ms status=ok",
                "<timestamp> audit cmd=\"curl\" dur=<duration> status=ok",
            ),
            ("dur=1.5s", "dur=<duration>"),
            (
                "  \"token_ttl_seconds\": 3599,",
                "  \"token_ttl_seconds\": <ttl>,",
            ),
            ("  \"token_ttl_seconds\": 0,", "  \"token_ttl_seconds\": 0,"),
            (
                "  \"token_expire_time\": \"2026-12-04T01:02:03.123456Z\",",
                "  \"token_expire_time\": \"<time>\",",
            ),
            (
                "created_time       2026-12-04T01:02:03.123456789Z",
                "created_time       <time>",
            ),
            ("User-Agent: curl/8.5.0", "User-Agent: curl/<version>"),
            (
                "arn:aws:iam::123456789012:user/vault-token-deploy-1764811111-AbCd12",
                "arn:aws:iam::123456789012:user/vault-token-deploy-<id>",
            ),
            ("pki/issue/agent/AbCdEf0123456789", "pki/issue/agent/<id>"),
            (
                "\"ref\": \"kh://k7f3a9qd\", \"expires_in_seconds\": 3599",
                "\"ref\": \"kh://<id>\", \"expires_in_seconds\": <seconds>",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(normalize(input), want, "{input}");
        }
    }

    #[test]
    fn keeps_line_ends_as_they_are() {
        assert_eq!(normalize("a\nb"), "a\nb");
        assert_eq!(normalize("a\r\nb\n"), "a\r\nb\n");
        assert_eq!(normalize(""), "");
    }
}
