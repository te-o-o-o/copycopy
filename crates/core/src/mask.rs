//! Masks email addresses and secrets in what copycopy copies back. Each value
//! becomes a placeholder naming what was there, so the reader still knows the
//! shape of the text.
//!
//! Hand-written scanners rather than the regex crate: a handful of shapes, each
//! a few lines, and every boundary is an ASCII byte, so slicing stays on UTF-8
//! character boundaries.
//!
//! What counts as a secret:
//! - a PEM private key block;
//! - a token with a well-known prefix (OpenAI/Anthropic, Stripe, GitHub,
//!   GitLab, Slack, AWS, Google, Hugging Face, npm);
//! - a JWT;
//! - the value after `Bearer `;
//! - the password in `scheme://user:password@host`;
//! - the value of a `password`, `secret`, `token`, `api_key`… key.
//!
//! An identifier or an expression is not a secret: every ordinary copy goes
//! through here, and `token = next_token()` must survive a copy and paste.
//!
//! ponytail: shapes, not entropy — a random string with no prefix and no key
//! name in front of it goes through. Add an entropy check if that bites.

use std::ops::Range;
use std::time::{Duration, Instant};

pub const EMAIL: &str = "[email]";
pub const SECRET: &str = "[secret]";

/// What a masked range held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Found {
    Email,
    Secret,
}

impl Found {
    pub fn placeholder(self) -> &'static str {
        match self {
            Found::Email => EMAIL,
            Found::Secret => SECRET,
        }
    }
}

/// What masking replaces in `text`, for the chosen kinds: byte ranges, sorted
/// and apart. Ranges of one kind that overlap or touch make one; the preview
/// highlights exactly these, and `mask` replaces exactly these.
pub fn find(text: &str, emails: bool, secrets: bool) -> Vec<(Range<usize>, Found)> {
    let mut found: Vec<(Range<usize>, Found)> = Vec::new();
    if secrets {
        found.extend(
            merged(secret_ranges(text))
                .into_iter()
                // Already masked: masking it again would lose the value.
                .filter(|r| !is_placeholder(&text[r.clone()]))
                .map(|r| (r, Found::Secret)),
        );
    }
    if emails {
        // A secret wins over an address it overlaps: `user:password@host.com`
        // would otherwise read as an address and leave the user name visible.
        let taken = found.clone();
        found.extend(
            merged(email_ranges(text))
                .into_iter()
                .filter(|r| {
                    !taken
                        .iter()
                        .any(|(t, _)| t.start < r.end && r.start < t.end)
                })
                .map(|r| (r, Found::Email)),
        );
    }
    found.sort_unstable_by_key(|(r, _)| r.start);
    found
}

/// `text` with the chosen kinds of values replaced by their placeholder.
pub fn mask(text: &str, emails: bool, secrets: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, kind) in find(text, emails, secrets) {
        out.push_str(&text[at..range.start]);
        out.push_str(kind.placeholder());
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// `[email]`, `[secret]`, or either with a number, and nothing around it.
fn is_placeholder(s: &str) -> bool {
    s == EMAIL || s == SECRET || matches!(numbered(s, 0), Some((_, end)) if end == s.len())
}

/// The number of the placeholder starting at `at`, and where it ends.
fn numbered(s: &str, at: usize) -> Option<(u64, usize)> {
    let rest = &s[at..];
    let digits = (rest.strip_prefix("[email-")).or_else(|| rest.strip_prefix("[secret-"))?;
    let close = digits.find(']')?;
    if !digits[..close].bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = digits[..close].parse().ok()?;
    Some((n, at + rest.len() - digits.len() + close + 1))
}

/// How long a value is remembered after it was last used.
pub const KEEP: Duration = Duration::from_secs(3600);

struct Known {
    n: u64,
    kind: Found,
    value: String,
    used: Instant,
}

/// What each numbered placeholder stands for, so an answer that reuses them can
/// be given its values back. In memory only, and never printed: it has no
/// `Debug` on purpose.
///
/// A number is never given twice, across restarts too (`next` is persisted by
/// the caller): an old answer must come back unchanged, not with the value of
/// someone else.
pub struct Vault {
    known: Vec<Known>,
    next: u64,
}

/// A text on its way to the clipboard.
#[derive(PartialEq, Eq)]
pub struct Outgoing {
    /// Every value hidden, every placeholder left alone.
    pub hidden: String,
    /// The same with the known placeholders given their values back; `None`
    /// when the text holds none.
    pub restored: Option<String>,
}

impl Vault {
    pub fn new(next: u64) -> Self {
        Self {
            known: Vec::new(),
            next: next.max(1),
        }
    }

    /// The number the next new value will get.
    pub fn next(&self) -> u64 {
        self.next
    }

    pub fn outgoing(&mut self, text: &str, emails: bool, secrets: bool, now: Instant) -> Outgoing {
        self.known.retain(|k| now.duration_since(k.used) < KEEP);
        let found = find(text, emails, secrets);
        let mut hidden = String::with_capacity(text.len());
        let mut restored = String::with_capacity(text.len());
        let mut any = false;
        let mut at = 0;
        for (range, kind) in found {
            let plain = &text[at..range.start];
            hidden.push_str(plain);
            any |= self.restore_into(plain, &mut restored, now);
            let placeholder = self.number(&text[range.clone()], kind, now);
            hidden.push_str(&placeholder);
            restored.push_str(&placeholder);
            at = range.end;
        }
        hidden.push_str(&text[at..]);
        any |= self.restore_into(&text[at..], &mut restored, now);
        Outgoing {
            hidden,
            restored: any.then_some(restored),
        }
    }

    /// The placeholder for `value`: the one it already has, or a new one.
    fn number(&mut self, value: &str, kind: Found, now: Instant) -> String {
        let known = (self.known.iter_mut()).find(|k| k.kind == kind && k.value == value);
        let n = match known {
            Some(known) => {
                known.used = now;
                known.n
            }
            None => {
                let n = self.next;
                self.next += 1;
                self.known.push(Known {
                    n,
                    kind,
                    value: value.to_string(),
                    used: now,
                });
                n
            }
        };
        let name = kind.placeholder();
        format!("{}-{n}]", &name[..name.len() - 1])
    }

    /// Appends `text` to `out` with its known placeholders replaced. Whether
    /// there was any.
    fn restore_into(&mut self, text: &str, out: &mut String, now: Instant) -> bool {
        let mut any = false;
        let mut at = 0;
        for (i, _) in text.match_indices('[') {
            let Some((n, end)) = numbered(text, i) else {
                continue;
            };
            let known = (self.known.iter_mut())
                .find(|k| k.n == n && text[i..].starts_with(&k.kind.placeholder()[..6]));
            if let Some(known) = known {
                known.used = now;
                out.push_str(&text[at..i]);
                out.push_str(&known.value);
                at = end;
                any = true;
            }
        }
        out.push_str(&text[at..]);
        any
    }
}

fn merged(mut ranges: Vec<(usize, usize)>) -> Vec<Range<usize>> {
    ranges.sort_unstable();
    let mut out: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.end => last.end = last.end.max(end),
            _ => out.push(start..end),
        }
    }
    out
}

fn token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Where the run of bytes accepted by `ok` starting at `from` ends.
fn run(b: &[u8], from: usize, ok: impl Fn(u8) -> bool) -> usize {
    from + b[from..].iter().take_while(|&&c| ok(c)).count()
}

fn starts_word(b: &[u8], i: usize) -> bool {
    i == 0 || !token_byte(b[i - 1])
}

fn email_ranges(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
    let domain = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'-';
    let mut found = Vec::new();
    for at in s.match_indices('@').map(|(i, _)| i) {
        let start = at - b[..at].iter().rev().take_while(|&&c| local(c)).count();
        let mut end = run(b, at + 1, domain);
        // A sentence ends with a full stop, not the address.
        while end > at + 1 && matches!(b[end - 1], b'.' | b'-') {
            end -= 1;
        }
        let host = &s[at + 1..end];
        let tld = host.rsplit('.').next().unwrap_or("");
        // `git@github.com:owner/repo` is where a clone comes from, not someone.
        let remote = &s[start..at] == "git" && b.get(end) == Some(&b':');
        if start < at
            && !remote
            && host.contains('.')
            && tld.len() >= 2
            && tld.bytes().all(|c| c.is_ascii_alphabetic())
        {
            found.push((start, end));
        }
    }
    found
}

/// Prefixes of tokens issued by well-known services, with the shortest length
/// a real one has. The length keeps `sk-learn` and the like out.
const PREFIXES: &[(&str, usize)] = &[
    ("sk-", 24),
    ("sk_live_", 24),
    ("sk_test_", 24),
    ("rk_live_", 24),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 30),
    ("glpat-", 20),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("xoxa-", 20),
    ("xoxs-", 20),
    ("AKIA", 20),
    ("ASIA", 20),
    ("AIza", 35),
    ("hf_", 30),
    ("npm_", 30),
];

/// Key names whose value is a secret, matched inside the key, lower-cased:
/// `DB_PASSWORD` and `githubToken` both count.
const KEYS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "access_key",
    "private_key",
];

fn secret_ranges(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut found = Vec::new();
    private_keys(s, &mut found);
    for i in 0..b.len() {
        // ASCII patterns only: a byte inside a multi-byte character is
        // never a start, and slicing there would panic.
        if !b[i].is_ascii() || !starts_word(b, i) {
            continue;
        }
        let rest = &s[i..];
        for &(prefix, min) in PREFIXES {
            if rest.starts_with(prefix) {
                let end = run(b, i, token_byte);
                if end - i >= min {
                    found.push((i, end));
                }
            }
        }
        // A JWT: three base64url segments, the first one starting `eyJ`.
        if rest.starts_with("eyJ") {
            let end = run(b, i, |c| token_byte(c) || c == b'.');
            if s[i..end].matches('.').count() == 2 && end - i >= 30 {
                found.push((i, end));
            }
        }
        if rest.len() > 7 && rest.as_bytes()[..7].eq_ignore_ascii_case(b"bearer ") {
            let from = i + 7;
            let end = run(b, from, |c| token_byte(c) || b".~+/=".contains(&c));
            if end - from >= 16 {
                found.push((from, end));
            }
        }
    }
    url_passwords(s, &mut found);
    key_values(s, &mut found);
    found
}

fn private_keys(s: &str, found: &mut Vec<(usize, usize)>) {
    let mut from = 0;
    while let Some(start) = s[from..].find("-----BEGIN ").map(|i| from + i) {
        let Some(head) = s[start..].find("PRIVATE KEY-----").map(|i| start + i) else {
            break;
        };
        // A preview cut short may hold the start of a key and not its end.
        let end = s[head..]
            .find("-----END ")
            .and_then(|e| s[head + e..].find("KEY-----").map(|k| head + e + k + 8))
            .unwrap_or(s.len());
        found.push((start, end));
        from = end;
    }
}

fn url_passwords(s: &str, found: &mut Vec<(usize, usize)>) {
    for (i, _) in s.match_indices("://") {
        let auth = i + 3;
        let end = auth
            + s[auth..]
                .find(|c: char| c == '/' || c.is_whitespace())
                .unwrap_or(s.len() - auth);
        let part = &s[auth..end];
        if let Some(at) = part.rfind('@') {
            if let Some(colon) = part[..at].find(':') {
                if colon + 1 < at {
                    found.push((auth + colon + 1, auth + at));
                }
            }
        }
    }
}

fn key_values(s: &str, found: &mut Vec<(usize, usize)>) {
    let b = s.as_bytes();
    let ident = |c: u8| token_byte(c) || c == b'.';
    let mut i = 0;
    while i < b.len() {
        if !ident(b[i]) {
            i += 1;
            continue;
        }
        let end = run(b, i, ident);
        let key = s[i..end].to_ascii_lowercase();
        i = end;
        if !KEYS.iter().any(|k| key.contains(k)) {
            continue;
        }
        // `key = v`, `"key": "v"`, `key := v`, `key => v`.
        let mut j = run(b, end, |c| {
            c == b'"' || c == b'\'' || c == b' ' || c == b'\t'
        });
        if j < b.len() && b[j] == b':' {
            j += 1;
        }
        if j < b.len() && b[j] == b'=' {
            j += 1;
            if j < b.len() && b[j] == b'>' {
                j += 1;
            }
        } else if j == end || b[j - 1] != b':' {
            continue;
        }
        j = run(b, j, |c| c == b' ' || c == b'\t');
        let quoted = matches!(b.get(j), Some(b'"' | b'\'' | b'`'));
        let (from, to) = match b.get(j) {
            Some(&q @ (b'"' | b'\'' | b'`')) => {
                let to = j
                    + 1
                    + s[j + 1..]
                        .find(|c: char| c as u32 == q as u32 || c == '\n')
                        .unwrap_or(s.len() - j - 1);
                (j + 1, to)
            }
            _ => (
                j,
                j + s[j..]
                    .find(|c: char| c.is_whitespace() || ",;\"'".contains(c))
                    .unwrap_or(s.len() - j),
            ),
        };
        // Short values are counts and flags (`max_tokens: 512`), not secrets.
        let shouted = !s[end - key.len()..end]
            .bytes()
            .any(|c| c.is_ascii_lowercase());
        if to - from >= 6 && (quoted || literal(&s[from..to], shouted)) {
            found.push((from, to));
        }
        i = to.max(end);
    }
}

/// Whether an unquoted value is one, rather than an identifier, a type or an
/// expression: `token: String`, `password = read_password()`. A value made of
/// letters alone could be either; under a shouted key, as in `DB_PASSWORD`,
/// it is an environment file and counts.
fn literal(value: &str, shouted: bool) -> bool {
    !value.contains("::")
        && !value.contains(|c| "(){}[]<>$".contains(c))
        && (shouted
            || (value.bytes().any(|c| c.is_ascii_digit())
                && !value.bytes().all(|c| c.is_ascii_digit() || c == b'.')))
}
