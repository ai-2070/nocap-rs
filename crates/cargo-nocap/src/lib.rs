//! What `cargo nocap` decides and prints, without doing any of the IO.

#![forbid(unsafe_code)]

pub mod check;
pub mod source;

use nocap::{Report, Verdict};

/// The prefix `#[law]` gives to the name of the test it adds.
pub const TEST_PREFIX: &str = "__nocap_law_";

/// The laws named by `cargo test -- --list`, each as its path without the
/// crate, one per test binary it is in.
pub fn listed(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_suffix(": test"))
        .filter_map(|test| {
            let (module, name) = test.rsplit_once("::").unwrap_or(("", test));
            let law = name.strip_prefix(TEST_PREFIX)?;
            Some(if module.is_empty() {
                law.to_string()
            } else {
                format!("{module}::{law}")
            })
        })
        .collect()
}

/// Every listed law with its report. A law without one did not finish, which
/// must not look like a pass. Sorted, so that the order of threads is not seen.
pub fn settle(listed: &[String], mut reports: Vec<Report>) -> Vec<Report> {
    let mut missing: Vec<&String> = listed.iter().collect();
    for report in &reports {
        let path = report
            .law
            .split_once("::")
            .map_or(report.law.as_str(), |(_, path)| path);
        if let Some(at) = missing.iter().position(|law| *law == path) {
            missing.remove(at);
        }
    }
    reports.extend(missing.into_iter().map(|law| Report {
        law: law.clone(),
        file: String::new(),
        line: 0,
        verdict: Verdict::Untested,
        cases: 0,
        skipped: 0,
        detail: "the test process ended before this law did".to_string(),
    }));
    reports.sort_by(|a, b| (&a.law, &a.file).cmp(&(&b.law, &b.file)));
    reports
}

/// Whether every law is tested, and there is at least one.
pub fn passed(reports: &[Report]) -> bool {
    !reports.is_empty() && reports.iter().all(|r| r.verdict == Verdict::Tested)
}

/// The reports for a person.
pub fn text(reports: &[Report]) -> String {
    let mut out = String::new();
    for r in reports {
        out += &format!("{:<9} {}", r.verdict.name(), r.law);
        if r.cases > 0 {
            out += &format!("  {} cases", r.cases);
        }
        if r.skipped > 0 {
            out += &format!(", {} skipped", r.skipped);
        }
        out.push('\n');
        if r.verdict != Verdict::Tested {
            if !r.file.is_empty() {
                out += &format!("    at {}:{}\n", r.file, r.line);
            }
            for line in r.detail.lines() {
                out += &format!("    {line}\n");
            }
        }
    }
    let count = |verdict| reports.iter().filter(|r| r.verdict == verdict).count();
    out += &format!(
        "\n{}: {} tested, {} refuted, {} untested\n",
        if passed(reports) { "ok" } else { "failed" },
        count(Verdict::Tested),
        count(Verdict::Refuted),
        count(Verdict::Untested),
    );
    out
}

/// The reports for a program.
pub fn json(reports: &[Report]) -> String {
    let laws: Vec<String> = reports
        .iter()
        .map(|r| {
            format!(
                r#"{{"law":{},"verdict":"{}","file":{},"line":{},"cases":{},"skipped":{},"detail":{}}}"#,
                quote(&r.law),
                r.verdict.name(),
                quote(&r.file),
                r.line,
                r.cases,
                r.skipped,
                quote(&r.detail),
            )
        })
        .collect();
    format!(
        "{{\"tool\":\"cargo nocap test\",\"ok\":{},\"laws\":[{}]}}\n",
        passed(reports),
        laws.join(",")
    )
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(law: &str, verdict: Verdict) -> Report {
        Report {
            law: law.into(),
            file: "a\\b.rs".into(),
            line: 1,
            verdict,
            cases: 1,
            skipped: 0,
            detail: "x = \"\n".into(),
        }
    }

    #[test]
    fn only_laws_are_listed() {
        let output = "a::__nocap_law_x: test\n__nocap_law_top: test\na::other: test\n\n3 tests, 0 benchmarks\n";
        assert_eq!(listed(output), ["a::x", "top"]);
    }

    #[test]
    fn a_law_that_did_not_report_fails_the_run() {
        let listed = ["a::x".to_string(), "a::x".to_string()];
        let reports = settle(&listed, vec![report("one::a::x", Verdict::Tested)]);
        assert_eq!(reports.len(), 2);
        assert!(!passed(&reports));
        assert!(!passed(&[]));
    }

    #[test]
    fn json_is_escaped() {
        let out = json(&[report("c::l", Verdict::Refuted)]);
        assert!(out.contains(r#""file":"a\\b.rs""#), "{out}");
        assert!(out.contains(r#""detail":"x = \"\u000a""#), "{out}");
    }
}
