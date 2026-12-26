//! What `cargo nocap check` decides and prints, without doing any of the IO.

use serde_json::{Value, json};

use crate::source::{Kind, Source, Theorem};

/// The `--cfg` under which the canary exists.
pub const CANARY_CFG: &str = "nocap_canary";

/// Options of Verus that may follow `--`, and whether each takes a value. They
/// change how hard it tries or how much code it reads, not what it accepts.
const OPTIONS: [(&str, bool); 5] = [
    ("--no-external-by-default", false),
    ("--expand-errors", false),
    ("--multiple-errors", true),
    ("--rlimit", true),
    ("--smt-option", true),
];

/// Refuse any option that could make a proof pass that should not.
pub fn allowed(options: &[String]) -> Result<(), String> {
    let mut options = options.iter();
    while let Some(option) = options.next() {
        match OPTIONS.iter().find(|(name, _)| name == option) {
            Some((_, false)) => {}
            Some((_, true)) if options.next().is_some() => {}
            Some(_) => return Err(format!("{option} needs a value")),
            None => {
                let names: Vec<&str> = OPTIONS.iter().map(|(name, _)| *name).collect();
                return Err(format!(
                    "{option} may not be passed to Verus here, only {}",
                    names.join(", ")
                ));
            }
        }
    }
    Ok(())
}

/// What one run of Verus says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Every function it checked, and whether that passed.
    pub functions: Vec<(String, bool)>,
    /// It ended without an error of any kind, of the Rust compiler included.
    pub clean: bool,
    /// It looked at the whole crate.
    pub whole: bool,
    /// Its version.
    pub version: String,
}

impl Run {
    /// From the output of `verus --output-json --time-expanded`. `None` if
    /// Verus did not get as far as checking functions.
    pub fn read(output: &str, exit_ok: bool) -> Option<Self> {
        let value: Value = serde_json::from_str(output.get(output.find('{')?..)?).ok()?;
        let results = &value["verification-results"];
        if results["encountered-vir-error"] != false {
            return None;
        }
        let mut functions = Vec::new();
        for module in value["times-ms"]["smt"]["smt-run-module-times"].as_array()? {
            for function in module["function-breakdown"].as_array()? {
                functions.push((
                    function["function"].as_str()?.to_string(),
                    function["success"].as_bool()?,
                ));
            }
        }
        Some(Self {
            functions,
            clean: exit_ok && results["success"] == true && results["errors"] == 0,
            whole: results["is-verifying-entire-crate"] == true,
            version: value["verus"]["version"].as_str()?.to_string(),
        })
    }

    /// Whether the canary failed, and because its statement does not follow.
    pub fn canary_failed(&self, errors: &str) -> bool {
        let failed: Vec<&str> = self
            .functions
            .iter()
            .filter(|(_, passed)| !passed)
            .map(|(name, _)| name.as_str())
            .collect();
        matches!(failed[..], [name] if name.ends_with("::canary"))
            && errors.contains("postcondition not satisfied")
    }
}

/// What is known of a theorem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Verus proved it, and everything of the crate it can rest on.
    Proved,
    /// It has no proof that can be relied on.
    NotProved,
    /// Verus did not check it.
    NotRead,
}

impl Verdict {
    /// The verdict as it is printed.
    pub fn name(self) -> &'static str {
        match self {
            Self::Proved => "proved",
            Self::NotProved => "not proved",
            Self::NotRead => "not read",
        }
    }
}

/// The verdict on one theorem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The theorem.
    pub theorem: Theorem,
    /// The verdict.
    pub verdict: Verdict,
    /// Why, unless it is proved.
    pub why: String,
}

/// Give every theorem its verdict. `run` is the run of the whole crate, and
/// `canary` whether every canary failed, or why that is not known.
///
/// Verus checks a function against the contracts of those it calls, so a proof
/// that passes is worth nothing while one it uses fails. Which ones it uses is
/// not looked at: one failure anywhere and nothing is `proved`.
pub fn settle(source: &Source, run: Option<&Run>, canary: &Result<(), String>) -> Vec<Finding> {
    let finding = |theorem: &Theorem| {
        let (verdict, why) = verdict(theorem, source, run, canary);
        Finding {
            theorem: theorem.clone(),
            verdict,
            why,
        }
    };
    source.theorems.iter().map(finding).collect()
}

fn verdict(
    theorem: &Theorem,
    source: &Source,
    run: Option<&Run>,
    canary: &Result<(), String>,
) -> (Verdict, String) {
    let Some(run) = run else {
        return (Verdict::NotRead, "Verus did not accept the crate".into());
    };
    let end = format!("::{}", theorem.path);
    let mut names: Vec<&str> = Vec::new();
    let mut passed = true;
    for (name, ok) in run
        .functions
        .iter()
        .filter(|(name, _)| name.ends_with(&end))
    {
        names.push(name);
        passed &= ok;
    }
    names.dedup();
    if names.is_empty() {
        let why = "Verus did not check this function: its body is assumed, or it is outside the proof, or `#[path]` gives its file another name";
        return (Verdict::NotRead, why.into());
    }
    if names.len() > 1 {
        let why = format!("more than one function has this name: {}", names.join(", "));
        return (Verdict::NotRead, why);
    }
    if !passed {
        return (Verdict::NotProved, "its proof fails".into());
    }
    if let Some(gap) = source
        .assumptions
        .iter()
        .find(|a| matches!(a.kind, Kind::Gap | Kind::Unread))
    {
        let why = format!("{} at {}:{}", gap.what, gap.at.file, gap.at.line);
        return (Verdict::NotProved, why);
    }
    let failed: Vec<&str> = run
        .functions
        .iter()
        .filter(|(_, passed)| !passed)
        .map(|(name, _)| name.as_str())
        .collect();
    if !failed.is_empty() {
        let why = format!(
            "its own proof passes, but not that of {}",
            failed.join(", ")
        );
        return (Verdict::NotProved, why);
    }
    if !run.clean || !run.whole {
        return (Verdict::NotProved, "the run did not end well".into());
    }
    match canary {
        Ok(()) => (Verdict::Proved, String::new()),
        Err(why) => (Verdict::NotProved, why.clone()),
    }
}

/// Whether every theorem is proved, and there is at least one.
pub fn passed(findings: &[Finding]) -> bool {
    !findings.is_empty() && findings.iter().all(|f| f.verdict == Verdict::Proved)
}

/// The findings and the assumptions for a person.
pub fn text(findings: &[Finding], source: &Source, version: &str) -> String {
    let mut out = String::new();
    for f in findings {
        let Theorem {
            path,
            statement,
            at,
        } = &f.theorem;
        out += &format!("{:<10} {path}  {}:{}\n", f.verdict.name(), at.file, at.line);
        if !f.why.is_empty() {
            out += &format!("    {}\n", f.why);
        }
        for line in wrap(statement, 88) {
            out += &format!("    {line}\n");
        }
    }
    out += "\nTaken for granted:\n";
    let mut kind = None;
    for a in &source.assumptions {
        if kind != Some(a.kind) {
            out += &format!("  {}\n", a.kind.meaning());
            kind = Some(a.kind);
        }
        out += &format!("    {}  {}:{}\n", a.what, a.at.file, a.at.line);
    }
    out += &format!(
        "  Verus {version} with its solver and its contracts for the standard library, and the\n  \
         Rust compiler\n"
    );
    let count = |verdict| findings.iter().filter(|f| f.verdict == verdict).count();
    out += &format!(
        "\n{}: {} proved, {} not proved, {} not read, {} assumptions\n",
        if passed(findings) { "ok" } else { "failed" },
        count(Verdict::Proved),
        count(Verdict::NotProved),
        count(Verdict::NotRead),
        source.assumptions.len(),
    );
    out
}

/// The findings and the assumptions for a program.
pub fn json(findings: &[Finding], source: &Source, version: &str) -> String {
    let theorems: Vec<Value> = findings
        .iter()
        .map(|f| {
            json!({
                "theorem": f.theorem.path,
                "statement": f.theorem.statement,
                "verdict": f.verdict.name(),
                "why": f.why,
                "file": f.theorem.at.file,
                "line": f.theorem.at.line,
            })
        })
        .collect();
    let assumptions: Vec<Value> = source
        .assumptions
        .iter()
        .map(|a| {
            json!({
                "kind": a.kind.name(),
                "what": a.what,
                "file": a.at.file,
                "line": a.at.line,
            })
        })
        .collect();
    let report = json!({
        "tool": "cargo nocap check",
        "ok": passed(findings),
        "verus": version,
        "theorems": theorems,
        "assumptions": assumptions,
    });
    format!("{report}\n")
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is always one");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Assumption, At};

    fn source(path: &str) -> Source {
        Source {
            theorems: vec![Theorem {
                path: path.into(),
                statement: "It holds.".into(),
                at: At::default(),
            }],
            ..Source::default()
        }
    }

    fn run(functions: &[(&str, bool)]) -> Run {
        Run {
            functions: functions
                .iter()
                .map(|(name, passed)| (name.to_string(), *passed))
                .collect(),
            clean: functions.iter().all(|(_, passed)| *passed),
            whole: true,
            version: "1".into(),
        }
    }

    fn one(source: &Source, run: Option<&Run>, canary: Result<(), String>) -> (Verdict, String) {
        let finding = settle(source, run, &canary).remove(0);
        (finding.verdict, finding.why)
    }

    #[test]
    fn a_theorem_is_proved_only_if_nothing_else_fails() {
        let s = source("m::t");
        let all = run(&[("c::m::t", true), ("c::m::lemma", true)]);
        assert_eq!(one(&s, Some(&all), Ok(())), (Verdict::Proved, "".into()));
        let lemma = run(&[("c::m::t", true), ("c::m::lemma", false)]);
        let (verdict, why) = one(&s, Some(&lemma), Ok(()));
        assert_eq!(verdict, Verdict::NotProved);
        assert!(why.contains("c::m::lemma"), "{why}");
        let own = run(&[("c::m::t", true), ("c::m::t", false)]);
        assert_eq!(one(&s, Some(&own), Ok(())).1, "its proof fails");
    }

    #[test]
    fn a_theorem_that_was_not_checked_is_not_read() {
        let s = source("m::t");
        for run in [
            None,
            Some(run(&[])),
            Some(run(&[("c::m::other_t", true), ("c::m::not::t", true)])),
            Some(run(&[("c::a::m::t", true), ("c::b::m::t", true)])),
        ] {
            assert_eq!(one(&s, run.as_ref(), Ok(())).0, Verdict::NotRead);
        }
    }

    #[test]
    fn a_proof_does_not_count_with_a_gap_a_passing_canary_or_a_partial_run() {
        let mut s = source("m::t");
        let good = run(&[("c::m::t", true)]);
        let canary = Err("the canary passed".to_string());
        assert_eq!(one(&s, Some(&good), canary).0, Verdict::NotProved);
        for bad in [
            Run {
                whole: false,
                ..good.clone()
            },
            Run {
                clean: false,
                ..good.clone()
            },
        ] {
            assert_eq!(one(&s, Some(&bad), Ok(())).0, Verdict::NotProved);
        }
        let mut assume = |kind| {
            s.assumptions = vec![Assumption {
                kind,
                what: "x".into(),
                at: At::default(),
            }];
            one(&s, Some(&good), Ok(())).0
        };
        assert_eq!(assume(Kind::Gap), Verdict::NotProved);
        assert_eq!(assume(Kind::Unread), Verdict::NotProved);
        assert_eq!(assume(Kind::Axiom), Verdict::Proved);
        assert!(!passed(&[]));
    }

    const OUTPUT: &str = r#"{"verification-results": {"encountered-error": true,
        "encountered-vir-error": false, "success": false, "verified": 1, "errors": 1,
        "is-verifying-entire-crate": false}, "times-ms": {"smt": {"smt-run-module-times": [
        {"module": "m", "function-breakdown": [
            {"function": "c::m::t", "success": true},
            {"function": "c::m::canary", "success": false}]}]}},
        "verus": {"version": "0.1"}}"#;

    #[test]
    fn the_output_of_verus_is_read() {
        let run = Run::read(OUTPUT, false).unwrap();
        assert_eq!(run.functions.len(), 2);
        assert!(!run.clean && !run.whole);
        assert_eq!(run.version, "0.1");
        assert!(run.canary_failed("error: postcondition not satisfied"));
        assert!(!run.canary_failed("error: resource limit exceeded"));
        assert!(!self::run(&[("c::t", false)]).canary_failed("postcondition not satisfied"));
        let refused = OUTPUT.replace("vir-error\": false", "vir-error\": true");
        assert_eq!(Run::read(&refused, false), None);
        assert_eq!(Run::read("", false), None);
        assert_eq!(Run::read("{}", true), None);
    }

    #[test]
    fn success_without_a_good_exit_is_not_clean() {
        let output = OUTPUT
            .replace("\"success\": false", "\"success\": true")
            .replace("\"errors\": 1", "\"errors\": 0");
        assert!(Run::read(&output, true).unwrap().clean);
        assert!(!Run::read(&output, false).unwrap().clean);
    }

    #[test]
    fn options_that_weaken_the_check_are_refused() {
        let allowed = |options: &[&str]| {
            allowed(&options.iter().map(ToString::to_string).collect::<Vec<_>>()).is_ok()
        };
        assert!(allowed(&["--rlimit", "30", "--no-external-by-default"]));
        for bad in [
            &["--no-verify"][..],
            &["--no-lifetime"],
            &["--cfg", "nocap_canary"],
            &["--verify-module", "m"],
            &["--rlimit"],
            &["--rlimit=30"],
        ] {
            assert!(!allowed(bad), "{bad:?}");
        }
    }

    #[test]
    fn long_statements_are_wrapped() {
        assert_eq!(wrap("aa bb cc", 5), ["aa bb", "cc"]);
    }
}
