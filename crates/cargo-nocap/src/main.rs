//! The command line. All the IO is here.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output, Stdio};

use cargo_nocap::check::{self, CANARY_CFG, Run};
use cargo_nocap::{TEST_PREFIX, json, listed, passed, settle, source, text};
use nocap::Report;
use nocap::run::REPORT_DIR;

const USAGE: &str = "\
Say what must always be true of a Rust crate, and check it.

    cargo nocap test [--json] [options of cargo test]

Run every #[law] on generated values. NOCAP_CASES sets the number of cases for
each (1000).

    cargo nocap check [--json] [--manifest-path PATH] [options of cargo] [-- options of Verus]

Prove every function whose doc comment starts with THEOREM, with Verus, and list
what the proofs take for granted. cargo-verus is looked for in NOCAP_VERUS_DIR,
or in PATH if that is not set.

Exit status is 0 only if every law is tested, or every theorem proved, and there
is at least one; 1 if not; 2 if it could not be found out.
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Cargo runs `cargo-nocap nocap ...`.
    if args.first().is_some_and(|arg| arg == "nocap") {
        args.remove(0);
    }
    let or_error = |result: Result<ExitCode, String>| {
        result.unwrap_or_else(|message| {
            eprintln!("error: {message}");
            ExitCode::from(2)
        })
    };
    match args.first().map(String::as_str) {
        Some("test") => or_error(test(args.split_off(1))),
        Some("check") => or_error(check(args.split_off(1))),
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

fn check(mut args: Vec<String>) -> Result<ExitCode, String> {
    let options = match args.iter().position(|arg| arg == "--") {
        Some(at) => args.split_off(at).split_off(1),
        None => Vec::new(),
    };
    check::allowed(&options)?;
    let as_json = args.iter().any(|arg| arg == "--json");
    args.retain(|arg| arg != "--json");

    let package = package(&args)?;
    let source = source::read("src/lib.rs", &sources(&package)?, &|file| {
        let path = package.join(file);
        let text = std::fs::read_to_string(&path).ok()?;
        // A file of the package may be reached from outside, by way of `..`.
        let inside = (path.canonicalize().ok())
            .zip(here(&package).canonicalize().ok())
            .and_then(|(path, package)| Some(slashes(path.strip_prefix(package).ok()?)));
        Some((inside.unwrap_or_else(|| file.to_string()), text))
    })?;
    if source.theorems.is_empty() {
        return Err("no theorems found: start the doc comment of one with THEOREM".into());
    }

    let output = verus(&args, &options, &[])?;
    let errors = String::from_utf8_lossy(&output.stderr);
    let run = Run::read(
        &String::from_utf8_lossy(&output.stdout),
        output.status.success(),
    );
    if !run.as_ref().is_some_and(|run| run.clean) {
        eprint!("{errors}");
    }
    // Without a clean run the canary changes nothing.
    let canary = if run.as_ref().is_some_and(|run| run.clean) {
        canaries(&source.canaries, &args, &options)?
    } else {
        Ok(())
    };

    let findings = check::settle(&source, run.as_ref(), &canary);
    let version = run.map_or_else(String::new, |run| run.version);
    print!(
        "{}",
        if as_json {
            check::json(&findings, &source, &version)
        } else {
            check::text(&findings, &source, &version)
        }
    );
    Ok(if check::passed(&findings) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Whether there is a canary and every one fails. The outer error is for what
/// could not be run.
fn canaries(
    modules: &[String],
    args: &[String],
    options: &[String],
) -> Result<Result<(), String>, String> {
    if modules.is_empty() {
        return Ok(Err(format!(
            "there is no canary: add `#[cfg({CANARY_CFG})] proof fn canary() ensures false {{}}` \
             where the assumptions are in use"
        )));
    }
    for module in modules {
        let mut only = vec!["--cfg", CANARY_CFG, "--verify-function", "canary"];
        if module.is_empty() {
            only.push("--verify-root");
        } else {
            only.extend(["--verify-only-module", module]);
        }
        let output = verus(args, options, &only)?;
        let errors = String::from_utf8_lossy(&output.stderr);
        let run = Run::read(&String::from_utf8_lossy(&output.stdout), false);
        if !run.is_some_and(|run| run.canary_failed(&errors)) {
            eprint!("{errors}");
            return Ok(Err(format!(
                "the canary in `{module}` did not fail as it has to: the assumptions may \
                 contradict each other"
            )));
        }
    }
    Ok(Ok(()))
}

fn verus(args: &[String], options: &[String], more: &[&str]) -> Result<Output, String> {
    let program = cargo_verus()?;
    let solver = program.with_file_name(format!("z3{}", std::env::consts::EXE_SUFFIX));
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    let mut command = Command::new(&program);
    // Verus sets this for itself, and cargo takes that for a change and builds
    // Verus's library again.
    if std::env::var_os("VERUS_Z3_PATH").is_none() && solver.is_file() {
        command.env("VERUS_Z3_PATH", solver);
    }
    // `focus` leaves the proofs of dependencies alone.
    command
        .arg("focus")
        .args(args)
        .args(["--", "--output-json", "--time-expanded"])
        // Never the same twice, or cargo would not run Verus on the crate again.
        .arg("--cfg")
        .arg(format!("nocap_run=\"{}\"", now.as_nanos()))
        .args(options)
        .args(more)
        .output()
        .map_err(|e| format!("{} did not start: {e}", program.display()))
}

fn cargo_verus() -> Result<PathBuf, String> {
    let name = format!("cargo-verus{}", std::env::consts::EXE_SUFFIX);
    let dirs: Vec<PathBuf> = match std::env::var_os("NOCAP_VERUS_DIR") {
        Some(dir) => vec![dir.into()],
        None => std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default(),
    };
    let found = dirs
        .iter()
        .map(|dir| dir.join(&name))
        .find(|p| p.is_file())
        .ok_or("cargo-verus was not found: set NOCAP_VERUS_DIR to the directory of Verus")?;
    std::path::absolute(&found).map_err(|e| format!("{}: {e}", found.display()))
}

/// The directory of the package to check.
fn package(args: &[String]) -> Result<PathBuf, String> {
    let mut manifest = PathBuf::from("Cargo.toml");
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if let Some(path) = arg.strip_prefix("--manifest-path=") {
            manifest = path.into();
        } else if arg == "--manifest-path" {
            manifest = args.next().ok_or("--manifest-path needs a value")?.into();
        } else if matches!(arg.as_str(), "-p" | "--package" | "--workspace" | "--all")
            || arg.starts_with("--package=")
        {
            return Err(format!("{arg} is not supported: use --manifest-path"));
        }
    }
    if !manifest.is_file() {
        return Err(format!("{} does not exist", manifest.display()));
    }
    Ok(manifest.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// The Rust files of a package that can be part of its library, sorted.
fn sources(package: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let mut dirs = vec![package.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let here = here(&dir);
        let error = |e: std::io::Error| format!("{}: {e}", here.display());
        for entry in std::fs::read_dir(here).map_err(error)? {
            let path = entry.map_err(error)?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                let other =
                    dir == package && matches!(&*name, "target" | "tests" | "benches" | "examples");
                if !other && !name.starts_with('.') && !path.join("Cargo.toml").is_file() {
                    dirs.push(path);
                }
            } else if name.ends_with(".rs") {
                let below = path
                    .strip_prefix(package)
                    .or_else(|_| path.strip_prefix("."));
                files.push(slashes(below.unwrap_or(&path)));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The empty path is the current directory.
fn here(dir: &Path) -> &Path {
    if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
