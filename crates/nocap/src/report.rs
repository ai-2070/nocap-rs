//! What a run says about one law, and its form on disk between the test
//! process and `cargo nocap`.

/// What is known of a law after running it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It returned `true` on every case tried. Evidence, not a proof.
    Tested,
    /// It returned `false`, or panicked, on the values given.
    Refuted,
    /// No case met its `when` condition, or the run did not finish.
    Untested,
}

impl Verdict {
    /// The verdict as it is printed.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tested => "tested",
            Self::Refuted => "refuted",
            Self::Untested => "untested",
        }
    }
}

/// The result of running one law.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The law's path, the crate included.
    pub law: String,
    /// Where it is.
    pub file: String,
    /// The line of its attribute.
    pub line: u32,
    /// The verdict.
    pub verdict: Verdict,
    /// Cases on which the law was run.
    pub cases: u64,
    /// Cases left out because its `when` condition was false.
    pub skipped: u64,
    /// The counterexample, or why there is no verdict. Empty if tested.
    pub detail: String,
}

impl Report {
    /// One line per field.
    pub fn encode(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
            self.verdict.name(),
            escape(&self.law),
            escape(&self.file),
            self.line,
            self.cases,
            self.skipped,
            escape(&self.detail),
        )
    }

    /// The inverse of [`Self::encode`]; `None` for anything else.
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        let report = Self {
            verdict: match lines.next()? {
                "tested" => Verdict::Tested,
                "refuted" => Verdict::Refuted,
                "untested" => Verdict::Untested,
                _ => return None,
            },
            law: unescape(lines.next()?),
            file: unescape(lines.next()?),
            line: lines.next()?.parse().ok()?,
            cases: lines.next()?.parse().ok()?,
            skipped: lines.next()?.parse().ok()?,
            detail: unescape(lines.next()?),
        };
        lines.next().is_none().then_some(report)
    }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(if chars.next() == Some('n') {
                '\n'
            } else {
                '\\'
            }),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_survives_encoding() {
        let report = Report {
            law: "a::b".into(),
            file: "src\\new\\lib.rs".into(),
            line: 3,
            verdict: Verdict::Refuted,
            cases: 7,
            skipped: 2,
            detail: "a = \"\\n\"\n\\\\ \n".into(),
        };
        let text = report.encode();
        assert_eq!(Report::decode(&text), Some(report));
        assert_eq!(Report::decode(&text[..text.len() - 1]), None);
        assert_eq!(Report::decode(&format!("{text}more\n")), None);
    }
}
