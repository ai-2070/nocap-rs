//! Runs the built command on a crate whose verdicts are known.

use std::process::{Command, Output};

fn nocap(args: &[&str]) -> Output {
    let target = concat!(env!("CARGO_TARGET_TMPDIR"), "/fixture");
    Command::new(env!("CARGO_BIN_EXE_cargo-nocap"))
        .args(["nocap", "test"])
        .args([
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixture/Cargo.toml"),
        ])
        .args(args)
        .env("CARGO_TARGET_DIR", target)
        .env_remove("NOCAP_CASES")
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .replace('\\', "/")
}

#[test]
fn true_laws_are_tested() {
    let output = nocap(&["--features", "good"]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(
        text.contains("tested    fixture::good::max_is_an_upper_bound  1000 cases\n"),
        "{text}"
    );
    assert!(
        text.ends_with("\nok: 3 tested, 0 refuted, 0 untested\n"),
        "{text}"
    );
}

#[test]
fn false_laws_are_refuted_with_the_smallest_case_and_the_same_way_twice() {
    let output = nocap(&["--features", "bad"]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(
        text.contains("    list = [1000]\n    it returned false\n"),
        "{text}"
    );
    assert!(
        text.contains("    it panicked: attempt to add with overflow\n"),
        "{text}"
    );
    assert!(
        text.contains("    making the values for it panicked: too high\n"),
        "{text}"
    );
    assert!(
        text.contains("untested  fixture::bad::never_applies"),
        "{text}"
    );
    assert!(
        text.ends_with("\nfailed: 0 tested, 2 refuted, 2 untested\n"),
        "{text}"
    );
    assert_eq!(text, stdout(&nocap(&["--features", "bad"])));
}

#[test]
fn a_law_that_ends_the_process_is_untested() {
    let output = nocap(&["--features", "abort", "--json"]);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{text}");
    assert!(
        text.contains(
            r#""ok":false,"laws":[{"law":"abort::ends_the_process","verdict":"untested""#
        ),
        "{text}"
    );
}

#[test]
fn no_laws_is_an_error() {
    let output = nocap(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("no laws found"));
}
