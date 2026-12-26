//! Runs `cargo nocap check` with the real Verus on small crates whose verdicts
//! are known. Needs `NOCAP_VERUS_DIR`; run with `cargo test -- --ignored`.

use std::path::Path;
use std::process::{Command, Output};

const HALF: &str = "
/// THEOREM. Half of a number is not more than the number.
pub fn half(a: u8) -> (r: u8) ensures r <= a { a / 2 }
";
const CANARY: &str = "
#[cfg(nocap_canary)]
proof fn canary() ensures false {}
";

/// Check a crate with this text inside `verus!`. All share one build of Verus's
/// library, so they wait for each other.
fn check(name: &str, body: &str, options: &[&str]) -> (Option<i32>, String, String) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("check");
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let pins = include_str!("../../../pins.toml");
    let vstd = pins
        .lines()
        .find_map(|line| line.strip_prefix("vstd = "))
        .unwrap()
        .trim_matches('"');
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
             [package.metadata.verus]\nverify = true\n[workspace]\n\
             [dependencies]\nvstd = \"={vstd}\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        format!("use vstd::prelude::*;\nverus! {{\n{body}\n}}\n"),
    )
    .unwrap();
    let output: Output = Command::new(env!("CARGO_BIN_EXE_cargo-nocap"))
        .args(["nocap", "check", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .args(options)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

#[test]
#[ignore = "needs Verus"]
fn a_true_theorem_is_proved_and_every_time_again() {
    let body = format!(
        "{HALF}{CANARY}pub uninterp spec fn f(x: int) -> int;\npub axiom fn a() ensures f(1) == 1;"
    );
    for _ in 0..2 {
        let (code, out, err) = check("good", &body, &[]);
        assert_eq!(code, Some(0), "{out}{err}");
        assert!(out.contains("proved     half  src/lib.rs:5\n"), "{out}");
        assert!(
            out.contains("  stated without a proof\n    a  src/lib.rs:"),
            "{out}"
        );
        assert!(
            out.ends_with("\nok: 1 proved, 0 not proved, 0 not read, 1 assumptions\n"),
            "{out}"
        );
    }
    let (code, out, _) = check("good", &body, &["--json"]);
    assert_eq!(code, Some(0));
    assert!(
        out.contains(r#""ok":true"#) && out.contains(r#""verdict":"proved""#),
        "{out}"
    );
}

#[test]
#[ignore = "needs Verus"]
fn a_false_theorem_takes_the_others_with_it() {
    let body = format!(
        "{HALF}{CANARY}
        /// THEOREM. False: zero is its own half.
        pub fn less(a: u8) -> (r: u8) ensures r < a {{ a / 2 }}
        /// THEOREM. Follows from what is false.
        pub fn least(a: u8) -> (r: u8) ensures r < a {{ less(a) }}
        /// THEOREM. Only assumed.
        #[verifier::external_body]
        pub fn taken(a: u8) -> (r: u8) ensures r < a {{ a }}"
    );
    let (code, out, err) = check("bad", &body, &[]);
    assert_eq!(code, Some(1), "{out}{err}");
    let verdict = |name: &str, why: &str| {
        let at = out.find(&format!(" {name}  src/")).unwrap();
        assert!(
            out[at..].lines().nth(1).unwrap().contains(why),
            "{name}: {out}"
        );
    };
    verdict("less", "its proof fails");
    verdict("half", "but not that of bad::less");
    verdict("least", "but not that of bad::less");
    verdict("taken", "did not check this function");
    assert!(
        out.ends_with("\nfailed: 0 proved, 3 not proved, 1 not read, 1 assumptions\n"),
        "{out}"
    );
    assert!(err.contains("postcondition not satisfied"), "{err}");
}

#[test]
#[ignore = "needs Verus"]
fn what_does_not_count_as_a_proof() {
    for (name, more, count, why) in [
        (
            "gap",
            "#[cfg(nocap_canary)] proof fn canary() ensures false {}\nproof fn g() ensures 1 == 2int { assume(false); }",
            "1 not proved",
            "assume(..) at src/lib.rs",
        ),
        (
            "borrow",
            "#[cfg(nocap_canary)] proof fn canary() ensures false {}\npub fn d<'a>() -> &'a u8 { let x = 1u8; &x }",
            "1 not read",
            "Verus did not check",
        ),
        ("no_canary", "", "1 not proved", "there is no canary"),
        (
            "contradiction",
            "pub axiom fn wrong() ensures 1 == 2int;\n#[cfg(nocap_canary)] proof fn canary() ensures false { wrong(); }",
            "1 not proved",
            "did not fail as it has to",
        ),
    ] {
        let (code, out, err) = check(name, &format!("{HALF}{more}"), &[]);
        assert_eq!(code, Some(1), "{name}: {out}{err}");
        assert!(
            out.contains(count) && out.contains(why),
            "{name}: {out}{err}"
        );
    }
}

#[test]
fn what_cannot_be_checked_is_an_error() {
    let (code, _, err) = check("none", "pub fn f() {}", &[]);
    assert_eq!(code, Some(2));
    assert!(err.contains("no theorems found"), "{err}");
    let (code, _, err) = check("weak", HALF, &["--", "--no-verify"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--no-verify may not be passed"), "{err}");
}
