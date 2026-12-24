//! The command line. All the IO is here.

use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use cargo_nocap::{TEST_PREFIX, json, listed, passed, settle, text};
use nocap::Report;
use nocap::run::REPORT_DIR;

const USAGE: &str = "\
Run the laws of a crate on generated values.

    cargo nocap test [--json] [options of cargo test]

Exit status is 0 only if every law is tested and there is at least one, 1 if a
law is refuted or untested, 2 if the laws could not be run.
NOCAP_CASES sets the number of cases for each law (1000).
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Cargo runs `cargo-nocap nocap ...`.
    if args.first().is_some_and(|arg| arg == "nocap") {
        args.remove(0);
    }
    match args.first().map(String::as_str) {
        Some("test") => test(args.split_off(1)).unwrap_or_else(|message| {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }),
        Some("help" | "--help" | "-h") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn test(mut args: Vec<String>) -> Result<ExitCode, String> {
    let as_json = args.iter().any(|arg| arg == "--json");
    args.retain(|arg| arg != "--json");
    if args.iter().any(|arg| arg == "--") {
        return Err("options after `--` are not supported".into());
    }

    let list = cargo(&args)
        .args(["--", "--list", TEST_PREFIX])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo did not start: {e}"))?;
    if !list.status.success() {
        return Err("the tests did not build".into());
    }
    let laws = listed(&String::from_utf8_lossy(&list.stdout));
    if laws.is_empty() {
        return Err("no laws found".into());
    }

    let dir = std::env::temp_dir().join(format!("nocap-{}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let run = cargo(&args)
        .args(["--no-fail-fast", "--", TEST_PREFIX])
        .env(REPORT_DIR, &dir)
        .output();
    let reports = read_reports(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    run.map_err(|e| format!("cargo did not start: {e}"))?;

    let reports = settle(&laws, reports?);
    print!(
        "{}",
        if as_json {
            json(&reports)
        } else {
            text(&reports)
        }
    );
    Ok(if passed(&reports) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn cargo(args: &[String]) -> Command {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.arg("test").args(args);
    command
}

fn read_reports(dir: &Path) -> Result<Vec<Report>, String> {
    let mut reports = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let content = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        // One that was cut short counts as missing.
        reports.extend(Report::decode(&content));
    }
    Ok(reports)
}
