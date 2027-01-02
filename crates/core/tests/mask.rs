//! Each case is a text and what copycopy pastes of it with both boxes ticked.
//! Tokens are assembled at run time so no scanner mistakes this file for a
//! leak.

use copycopy_core::mask::mask;

#[test]
fn masks_emails_and_secrets() {
    let ghp = format!("ghp_{}", "a1B2".repeat(9));
    let aws = format!("AKIA{}", "Q7".repeat(8));
    let jwt = format!(
        "eyJ{}.eyJ{}.{}",
        "x".repeat(15),
        "y".repeat(15),
        "z".repeat(20)
    );
    let cases = [
        (
            "write to jane.doe+cc@example.co.uk.".to_string(),
            "write to [email].",
        ),
        (
            "no address here: @handle, a@b".to_string(),
            "no address here: @handle, a@b",
        ),
        (
            format!("export GITHUB_TOKEN={ghp}"),
            "export GITHUB_TOKEN=[secret]",
        ),
        (format!("key {aws} done"), "key [secret] done"),
        (
            format!("Authorization: Bearer {jwt}"),
            "Authorization: Bearer [secret]",
        ),
        (
            "DB_PASSWORD=\"hunter2hunter\"".to_string(),
            "DB_PASSWORD=\"[secret]\"",
        ),
        (
            "{\"api_key\": \"abcdef123456\"}".to_string(),
            "{\"api_key\": \"[secret]\"}",
        ),
        (
            "postgres://admin:s3cr3tpw@db.example.com/app".to_string(),
            "postgres://admin:[secret]@db.example.com/app",
        ),
        ("max_tokens: 512".to_string(), "max_tokens: 512"),
        ("pip install sk-learn".to_string(), "pip install sk-learn"),
        (
            "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----\nb"
                .to_string(),
            "a\n[secret]\nb",
        ),
        ("café → ops@exemple.fr".to_string(), "café → [email]"),
    ];
    for (input, want) in &cases {
        assert_eq!(mask(input, true, true), *want, "input: {input}");
    }
}

#[test]
fn each_box_masks_only_its_kind() {
    let text = "ops@example.com password=hunter2hunter";
    assert_eq!(mask(text, true, false), "[email] password=hunter2hunter");
    assert_eq!(mask(text, false, true), "ops@example.com password=[secret]");
    assert_eq!(mask(text, false, false), text);
}

#[test]
fn find_returns_exactly_what_mask_replaces() {
    use copycopy_core::mask::{find, Found};
    let text = "ops@example.com, postgres://admin:s3cr3tpw@db.example.com, api_key=abcdef123456";
    let found = find(text, true, true);
    let kinds: Vec<Found> = found.iter().map(|(_, k)| *k).collect();
    assert_eq!(kinds, [Found::Email, Found::Secret, Found::Secret]);
    assert_eq!(&text[found[1].0.clone()], "s3cr3tpw");
    // Splicing the placeholders into the ranges by hand gives `mask`.
    let mut by_hand = text.to_string();
    for (range, kind) in found.iter().rev() {
        by_hand.replace_range(range.clone(), kind.placeholder());
    }
    assert_eq!(by_hand, mask(text, true, true));
}

#[test]
fn code_and_remotes_survive() {
    for text in [
        "let token = next_token();",
        "pub token: String,",
        "token: &'static str",
        "let secret = self.config.secret;",
        "password=$DB_PASSWORD",
        "if (token === undefined) return",
        "token_count = 1048576",
        "git clone git@github.com:te-o-o-o/copycopy.git",
        "password=[secret-12]",
        "password: [secret]",
    ] {
        assert_eq!(mask(text, true, true), text);
    }
    assert_eq!(
        mask(&format!("DB_PASSWORD={}", "abc".repeat(3)), true, true),
        "DB_PASSWORD=[secret]"
    );
}

mod vault {
    use copycopy_core::mask::{Vault, KEEP};
    use std::time::Instant;

    const KEY: &str = "sk-abcdefghijklmnopqrstuvwxyz0123";

    #[test]
    fn an_answer_gets_its_values_back() {
        let (mut v, now) = (Vault::new(1), Instant::now());
        let sent = v.outgoing(
            &format!("log a@x.io and b@x.io in with {KEY}, a@x.io"),
            true,
            true,
            now,
        );
        assert_eq!(
            sent.hidden,
            "log [email-1] and [email-2] in with [secret-3], [email-1]"
        );
        assert!(sent.restored.is_none());

        let answer = "login(\"[email-2]\", password=\"[secret-3]\") // café [email-9] [email]";
        let back = v.outgoing(answer, true, true, now);
        assert!(back.hidden == answer, "the placeholders are left alone");
        assert_eq!(
            back.restored.unwrap(),
            format!("login(\"b@x.io\", password=\"{KEY}\") // café [email-9] [email]")
        );
    }

    #[test]
    fn a_new_value_in_an_answer_stays_hidden() {
        let (mut v, now) = (Vault::new(1), Instant::now());
        v.outgoing("a@x.io", true, true, now);
        let back = v.outgoing("[email-1], cc new@x.io", true, true, now);
        assert_eq!(back.hidden, "[email-1], cc [email-2]");
        assert_eq!(back.restored.unwrap(), "a@x.io, cc [email-2]");
    }

    #[test]
    fn the_kind_has_to_match_too() {
        let (mut v, now) = (Vault::new(1), Instant::now());
        v.outgoing("a@x.io", true, true, now);
        assert!(v.outgoing("[secret-1]", true, true, now).restored.is_none());
    }

    #[test]
    fn values_are_forgotten_and_numbers_never_reused() {
        let (mut v, now) = (Vault::new(7), Instant::now());
        assert_eq!(v.outgoing("a@x.io", true, true, now).hidden, "[email-7]");
        let later = now + KEEP;
        assert!(v
            .outgoing("[email-7]", true, true, later)
            .restored
            .is_none());
        assert_eq!(v.outgoing("b@x.io", true, true, later).hidden, "[email-8]");
        assert_eq!(v.next(), 9);
    }
}
