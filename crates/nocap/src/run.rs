//! Running one law on many values. `#[law]` calls [`entry`]; everything it
//! decides is in [`check`], which is a pure function of its arguments.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Once;

use crate::{Report, Source, Verdict};

/// The folder `cargo nocap` collects reports from.
pub const REPORT_DIR: &str = "NOCAP_REPORT_DIR";
/// How many cases to run each law on, [`CASES`] if not set.
pub const CASES_VAR: &str = "NOCAP_CASES";
/// The default number of cases.
pub const CASES: u64 = 1_000;

/// Values drawn per case that is wanted, before giving up on a `when`.
const DRAWS_PER_CASE: u64 = 20;
/// Runs spent on making a counterexample smaller.
const SHRINK_RUNS: u32 = 5_000;

/// What became of a law on one set of values.
#[derive(Debug)]
pub struct Case {
    /// The values, if they were asked for.
    pub values: String,
    /// `None` if `when` was false; the panic message if it panicked.
    pub result: Result<Option<bool>, String>,
    /// Whether the values could be made at all.
    made: bool,
}

impl Case {
    /// Run `law`, turning a panic into a result.
    pub fn of(values: String, law: impl FnOnce() -> Option<bool>) -> Self {
        Self {
            values,
            result: caught(law),
            made: true,
        }
    }

    /// Draw values from `source` and run the law on them. Drawing can panic
    /// too: it may run the code that the law is about.
    fn draw(law: &impl Fn(&mut Source, bool) -> Self, source: &mut Source, show: bool) -> Self {
        caught(|| law(source, show)).unwrap_or_else(|message| Self {
            values: String::new(),
            result: Err(message),
            made: false,
        })
    }

    fn fails(&self) -> bool {
        !matches!(self.result, Ok(None | Some(true)))
    }
}

fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    quietly(|| catch_unwind(AssertUnwindSafe(f))).map_err(|payload| {
        let text = payload.downcast_ref::<&str>().map(|s| (*s).to_string());
        text.or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_string())
    })
}

/// Where a law is.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    /// `module_path!()`.
    pub module: &'static str,
    /// The function's name.
    pub name: &'static str,
    /// `file!()`.
    pub file: &'static str,
    /// `line!()`.
    pub line: u32,
}

/// The body of the test that `#[law]` adds: check, hand the report over, and
/// fail unless the law is `tested`.
///
/// # Panics
/// If the law is refuted or untested, or the report cannot be written.
pub fn entry(place: Place, law: impl Fn(&mut Source, bool) -> Case) {
    let cases = match std::env::var(CASES_VAR) {
        Ok(text) => text
            .parse()
            .unwrap_or_else(|_| panic!("{CASES_VAR} is not a number: {text}")),
        Err(_) => CASES,
    };
    let report = check(place, cases, law);
    if let Some(dir) = std::env::var_os(REPORT_DIR) {
        let file = format!("{:016x}", hash(&report.law));
        std::fs::write(std::path::Path::new(&dir).join(file), report.encode())
            .expect("the report can be written");
    }
    if report.verdict != Verdict::Tested {
        panic!(
            "{} {}\n{}",
            report.verdict.name(),
            report.law,
            report.detail
        );
    }
}

/// Run `law` until `cases` cases have met its `when` condition or one fails.
///
/// The values depend only on the law's path, so a run can be repeated.
pub fn check(place: Place, cases: u64, law: impl Fn(&mut Source, bool) -> Case) -> Report {
    let path = format!("{}::{}", place.module, place.name);
    let seed = hash(&path);
    let mut report = Report {
        law: path,
        file: place.file.to_string(),
        line: place.line,
        verdict: Verdict::Untested,
        cases: 0,
        skipped: 0,
        detail: String::new(),
    };
    for draw in 0..cases.saturating_mul(DRAWS_PER_CASE) {
        if report.cases == cases {
            break;
        }
        let mut source = Source::random(seed ^ hash(&draw.to_string()));
        let case = Case::draw(&law, &mut source, false);
        if case.fails() {
            if case.made {
                report.cases += 1;
                report.verdict = Verdict::Refuted;
            }
            let choices = smallest(&law, case.made, source.taken().to_vec());
            report.detail = explain(&law, choices);
            return report;
        }
        match case.result {
            Ok(None) => report.skipped += 1,
            _ => report.cases += 1,
        }
    }
    if report.cases == 0 {
        report.detail = format!(
            "no case met its `when` condition in {} tries",
            report.skipped
        );
    } else {
        report.verdict = Verdict::Tested;
    }
    report
}

fn explain(law: &impl Fn(&mut Source, bool) -> Case, choices: Vec<u64>) -> String {
    let case = Case::draw(law, &mut Source::replay(choices), true);
    let outcome = match case.result {
        Ok(Some(false)) => "it returned false".to_string(),
        Err(message) if case.made => format!("it panicked: {message}"),
        Err(message) => format!("making the values for it panicked: {message}"),
        Ok(_) => "it failed once and then passed on the same values: it is not a pure function"
            .to_string(),
    };
    format!("{}{outcome}", case.values)
}

/// Look for a shorter, then lower, sequence of choices that still fails in the
/// same place: in the law, or before it in making its values.
fn smallest(law: &impl Fn(&mut Source, bool) -> Case, made: bool, mut best: Vec<u64>) -> Vec<u64> {
    let mut runs = SHRINK_RUNS;
    let mut attempt = |candidate: Vec<u64>, best: &mut Vec<u64>| {
        if runs == 0 {
            return false;
        }
        runs -= 1;
        let mut source = Source::replay(candidate);
        let case = Case::draw(law, &mut source, false);
        if !case.fails() || case.made != made {
            return false;
        }
        let taken = source.taken().to_vec();
        let better = (taken.len(), &taken) < (best.len(), best);
        if better {
            *best = taken;
        }
        better
    };
    loop {
        let before = best.clone();
        for size in [16, 8, 4, 3, 2, 1] {
            let mut at = 0;
            while at + size <= best.len() {
                let mut shorter = best.clone();
                shorter.drain(at..at + size);
                if !attempt(shorter, &mut best) {
                    at += 1;
                }
            }
        }
        for at in 0.. {
            // Bisect towards the lowest choice that fails here.
            let mut low = 0;
            while let Some(&high) = best.get(at).filter(|&&high| low < high) {
                let middle = low + (high - low) / 2;
                let mut lower = best.clone();
                lower[at] = middle;
                if !attempt(lower, &mut best) {
                    low = middle + 1;
                }
            }
            if at >= best.len() {
                break;
            }
        }
        if best == before {
            return best;
        }
    }
}

/// FNV-1a.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` without the messages of its panics: shrinking makes thousands.
fn quietly<T>(f: impl FnOnce() -> T) -> T {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.get() {
                usual(info);
            }
        }));
    });
    let before = QUIET.replace(true);
    let out = f();
    QUIET.set(before);
    out
}
