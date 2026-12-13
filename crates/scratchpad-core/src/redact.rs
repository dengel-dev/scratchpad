//! Secret detection, run before every write.
//!
//! A scratchpad accumulates the debris of real work: failing commands, config
//! that turned out wrong, connection strings that did not connect. It is
//! committed to a repository and read by later runs. A credential that lands in
//! one is not just leaked, it is leaked into an append-only file that is
//! explicitly never edited — and, if the repo is public, into git history that
//! outlives any subsequent deletion.
//!
//! So detection runs at write time, not audit time. Hits become typed
//! `[REDACTED:<kind>]` placeholders: the shape of the record survives, the
//! value does not, and a later reader can see that something was removed rather
//! than wondering why a command looks truncated.
//!
//! This is pattern matching, and pattern matching misses things. It is a
//! backstop against the routine case — a token pasted into a command line —
//! not a guarantee. The complementary rule is that credential values are never
//! deliberately written in the first place.

/// A redaction that was applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub kind: &'static str,
    /// Byte offset in the original text.
    pub at: usize,
}

struct Rule {
    kind: &'static str,
    /// Returns the length of a match starting at `s[0..]`, if any.
    match_at: fn(&str) -> Option<usize>,
}

/// Length of the run of characters satisfying `pred` at the start of `s`.
fn run(s: &str, pred: impl Fn(char) -> bool) -> usize {
    s.chars().take_while(|&c| pred(c)).map(char::len_utf8).sum()
}

fn tok(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn b64(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=' || c == '_' || c == '-'
}

/// `prefix` followed by at least `min` token characters.
fn prefixed(s: &str, prefix: &str, min: usize) -> Option<usize> {
    let rest = s.strip_prefix(prefix)?;
    let n = run(rest, tok);
    (n >= min).then_some(prefix.len() + n)
}

fn aws_access_key(s: &str) -> Option<usize> {
    for p in ["AKIA", "ASIA", "AGPA", "AIDA", "AROA", "ANPA"] {
        if let Some(rest) = s.strip_prefix(p) {
            let n = run(rest, |c| c.is_ascii_uppercase() || c.is_ascii_digit());
            if n >= 16 {
                return Some(p.len() + n);
            }
        }
    }
    None
}

fn github_token(s: &str) -> Option<usize> {
    for p in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"] {
        if let Some(n) = prefixed(s, p, 20) {
            return Some(n);
        }
    }
    None
}

fn slack_token(s: &str) -> Option<usize> {
    prefixed(s, "xox", 20)
}

fn stripe_key(s: &str) -> Option<usize> {
    for p in ["sk_live_", "rk_live_", "sk_test_"] {
        if let Some(n) = prefixed(s, p, 16) {
            return Some(n);
        }
    }
    None
}

fn openai_key(s: &str) -> Option<usize> {
    prefixed(s, "sk-", 32)
}

fn private_key_header(s: &str) -> Option<usize> {
    // Match the whole PEM body when the footer is present, so a key is not
    // reduced to a header with its material still below.
    let starts = ["-----BEGIN ", "-----begin "];
    let p = starts.iter().find(|p| s.starts_with(**p))?;
    let line_end = s.find('\n').unwrap_or(s.len());
    let header = &s[..line_end];
    if !header.contains("PRIVATE KEY") {
        return None;
    }
    let _ = p;
    match s.find("-----END ") {
        Some(end) => {
            let tail = s[end..].find('\n').map(|n| end + n).unwrap_or(s.len());
            Some(tail)
        }
        None => Some(line_end),
    }
}

fn jwt(s: &str) -> Option<usize> {
    if !s.starts_with("eyJ") {
        return None;
    }
    // header.payload.signature, base64url, all three segments non-trivial.
    let a = run(s, b64);
    if a < 8 || !s[a..].starts_with('.') {
        return None;
    }
    let b = run(&s[a + 1..], b64);
    if b < 8 || !s[a + 1 + b..].starts_with('.') {
        return None;
    }
    let c = run(&s[a + b + 2..], b64);
    if c < 8 {
        return None;
    }
    // Must look like a JWT header: base64 of `{"alg"...`
    Some(a + b + c + 2)
}

fn url_password(s: &str) -> Option<usize> {
    // scheme://user:password@host — redacts the credential pair only.
    let scheme_end = s
        .chars()
        .take(64)
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '+')
        .count();
    if scheme_end == 0 || !s[scheme_end..].starts_with("://") {
        return None;
    }
    let after = scheme_end + 3;
    let at = s[after..].find(['@', '/'])? + after;
    if s.as_bytes()[at] != b'@' {
        return None;
    }
    let authority = &s[after..at];
    if !authority.contains(':') || authority.contains('/') {
        return None;
    }
    Some(at)
}

/// `key = value` where the key names a secret. Catches the common shape that
/// prefix rules miss: `SURREAL_PASS=hunter2`, `api_key: "abc123"`.
fn assigned_secret(s: &str) -> Option<usize> {
    const NAMES: [&str; 10] = [
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "token",
        "access_key",
        "private_key",
        "client_secret",
        "pass",
    ];
    let key_len = run(s, tok);
    if key_len == 0 {
        return None;
    }
    let key = s[..key_len].to_ascii_lowercase();
    if !NAMES
        .iter()
        .any(|n| key == *n || key.ends_with(&format!("_{n}")))
    {
        return None;
    }
    let mut i = key_len;
    i += run(&s[i..], |c| c == ' ' || c == '\t');
    let sep = s[i..].chars().next()?;
    if sep != '=' && sep != ':' {
        return None;
    }
    i += 1;
    i += run(&s[i..], |c| c == ' ' || c == '\t');
    let quote = s[i..].chars().next();
    let (open, value_start) = match quote {
        Some(q @ ('"' | '\'')) => (Some(q), i + 1),
        _ => (None, i),
    };
    let value_len = match open {
        Some(q) => run(&s[value_start..], |c| c != q && c != '\n'),
        None => run(&s[value_start..], |c| {
            !c.is_whitespace() && c != ',' && c != ';'
        }),
    };
    if value_len < 6 {
        return None; // too short to be a real credential; avoids `pass: no`
    }
    // Placeholders are not secrets, and redacting them destroys useful context.
    let value = &s[value_start..value_start + value_len];
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("[redacted")
        || lower.starts_with("$")
        || lower.starts_with("<")
        || lower.contains("example")
        || lower.contains("changeme")
        || lower.contains("xxxx")
    {
        return None;
    }
    Some(value_start + value_len + usize::from(open.is_some() && value_start + value_len < s.len()))
}

fn scratchpad_key(s: &str) -> Option<usize> {
    let bytes = s.as_bytes().get(..66)?;
    (matches!(bytes[0], b'r' | b'w' | b'o')
        && bytes[1] == b'.'
        && bytes[2..].iter().all(u8::is_ascii_hexdigit))
    .then_some(66)
}

const RULES: &[Rule] = &[
    Rule {
        kind: "scratchpad-key",
        match_at: scratchpad_key,
    },
    Rule {
        kind: "private-key",
        match_at: private_key_header,
    },
    Rule {
        kind: "aws-access-key",
        match_at: aws_access_key,
    },
    Rule {
        kind: "github-token",
        match_at: github_token,
    },
    Rule {
        kind: "slack-token",
        match_at: slack_token,
    },
    Rule {
        kind: "stripe-key",
        match_at: stripe_key,
    },
    Rule {
        kind: "openai-key",
        match_at: openai_key,
    },
    Rule {
        kind: "jwt",
        match_at: jwt,
    },
    Rule {
        kind: "url-credentials",
        match_at: url_password,
    },
    Rule {
        kind: "assigned-secret",
        match_at: assigned_secret,
    },
];

/// Scan `text`, replacing anything credential-shaped with a typed placeholder.
///
/// Returns the redacted text and what was hit. An empty hit list means the
/// text is unchanged.
pub fn redact(text: &str) -> (String, Vec<Hit>) {
    let mut out = String::with_capacity(text.len());
    let mut hits = Vec::new();
    let mut i = 0;

    while i < text.len() {
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &text[i..];

        // Only start a match at a token boundary, so `mypassword` inside a word
        // does not trigger the `password` rule.
        let at_boundary = i == 0
            || !text[..i]
                .chars()
                .next_back()
                .map(|c| tok(c) || c == '.')
                .unwrap_or(false);

        let matched = at_boundary
            .then(|| {
                RULES
                    .iter()
                    .find_map(|r| (r.match_at)(rest).map(|len| (r.kind, len)))
            })
            .flatten();

        match matched {
            Some((kind, len)) if len > 0 => {
                out.push_str(&format!("[REDACTED:{kind}]"));
                hits.push(Hit { kind, at: i });
                i += len;
            }
            _ => {
                let ch = rest.chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }

    (out, hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> String {
        redact(s).0
    }

    #[test]
    fn catches_the_routine_shapes() {
        assert_eq!(
            r("export AWS_KEY=AKIAIOSFODNN7EXAMPLE1"),
            "export AWS_KEY=[REDACTED:aws-access-key]"
        );
        assert!(r("ghp_abcdefghijklmnopqrstuvwxyz0123456789").contains("[REDACTED:github-token]"));
        assert!(r("SURREAL_PASS=s3cr3tvalue").contains("[REDACTED:assigned-secret]"));
        assert!(r("ws://root:hunter22@10.0.0.1:8000").contains("[REDACTED:url-credentials]"));
    }

    #[test]
    fn leaves_ordinary_prose_alone() {
        let prose = "The deploy failed because the password rotation had not reached \
                     the app node. See DEC-r01-0004.";
        assert_eq!(
            r(prose),
            prose,
            "narrative mention of a secret is not a secret"
        );
        assert_eq!(r("pass: no"), "pass: no", "too short to be a credential");
        assert_eq!(
            r("api_key: <your-key-here>"),
            "api_key: <your-key-here>",
            "placeholders carry context and are not secrets"
        );
    }

    #[test]
    fn redaction_is_idempotent() {
        let once = r("token=abcdef123456789");
        assert_eq!(r(&once), once, "re-running must not redact the placeholder");
    }

    #[test]
    fn a_word_ending_in_pass_is_not_an_assignment() {
        assert_eq!(r("bypass: something"), "bypass: something");
    }

    #[test]
    fn pem_body_is_taken_whole() {
        let pem =
            "-----BEGIN RSA PRIVATE KEY-----\nMIIabc\ndefghi\n-----END RSA PRIVATE KEY-----\n";
        let out = r(pem);
        assert!(out.starts_with("[REDACTED:private-key]"));
        assert!(!out.contains("MIIabc"), "key material must not survive");
    }
}
