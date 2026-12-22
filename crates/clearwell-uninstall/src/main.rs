//! Clearwell console front end. Parsing, reviewed lists and the JSON protocol also run on Linux.
use clearwell_uninstall::scan::Target;
use serde_json::{Value, json};
use std::process::ExitCode;

#[cfg(any(test, windows))]
mod cli;

const USAGE: &str = "clearwell-uninstall
  list [--json | --csv]             installed programs
  scan <name>                       preview local leftovers
  uninstall <name> [--quiet] [--no-clean] [--all | --only <file>]
  force-remove <name> [--all | --only <file>]
  remove-entry <name>               quarantine just the uninstall registration
  history                           restorable batches
  startup                           startup items
  update [--all]                    query package sources, optionally install all
  trace \"<command line>\" [--msi]    record ETW events as administrator
  context-menu on|off               Explorer integration with the adjacent Clearwell GUI
  restore <batch>                   restore a quarantine batch
  purge <batch>                     permanently discard a batch

Use an exact name or unique substring. --json writes one document to stdout.
For changes use --dry-run to preview or --yes to confirm unattended.
--quiet requires silent uninstall support. --no-clean skips residual cleanup.
--all includes uncertain matches. --only restricts a fresh scan to a reviewed
copy of scan --json. Omit unwanted rows. Protected locations remain protected.
Exit: 0 completed, 1 failed, 2 invalid usage, 3 declined, 4 no unique match, 5 partial.";

#[derive(Debug)]
struct Failure {
    code: u8,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { code: 1, message }
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        e.to_string().into()
    }
}

fn usage() -> Failure {
    Failure {
        code: 2,
        message: USAGE.into(),
    }
}

#[derive(Default, Debug)]
struct Options {
    command: String,
    arg: String,
    json: bool,
    csv: bool,
    quiet: bool,
    no_clean: bool,
    all: bool,
    dry_run: bool,
    yes: bool,
    msi: bool,
    only: Option<Vec<Target>>,
}

fn reviewed(bytes: &[u8]) -> Result<Vec<Target>, Failure> {
    #[derive(serde::Deserialize)]
    struct Item {
        target: Target,
    }
    // Windows PowerShell redirects console output as UTF-16LE with a BOM.
    let text = if let Some(wide) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (units, tail) = wide.as_chunks::<2>();
        if !tail.is_empty() {
            return Err("truncated UTF-16".to_string().into());
        }
        String::from_utf16(
            &units
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>(),
        )
        .map_err(|e| e.to_string())?
    } else {
        std::str::from_utf8(bytes)
            .map_err(|e| e.to_string())?
            .to_owned()
    };
    let rows: Vec<Item> = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("--only requires a list from scan --json: {e}"))?;
    Ok(rows.into_iter().map(|r| r.target).collect())
}

fn parse(args: &[&str]) -> Result<Options, Failure> {
    let mut opts = Options::default();
    let mut words = Vec::new();
    let mut only = None;
    let mut args = args.iter().copied();
    while let Some(arg) = args.next() {
        match arg {
            "--only" if only.is_none() => {
                only = Some(
                    args.next()
                        .filter(|a| !a.starts_with('-') && !a.is_empty())
                        .ok_or_else(usage)?,
                );
            }
            "--csv" => opts.csv = true,
            "--json" => opts.json = true,
            "--all" => opts.all = true,
            "--yes" => opts.yes = true,
            "--quiet" => opts.quiet = true,
            "--no-clean" => opts.no_clean = true,
            "--dry-run" => opts.dry_run = true,
            "--msi" => opts.msi = true,
            word if !word.starts_with('-') && !word.trim().is_empty() => words.push(word),
            _ => return Err(usage()),
        }
    }
    let (cmd, arg) = match words.as_slice() {
        [cmd @ ("list" | "history" | "startup" | "update")] => (*cmd, ""),
        [
            cmd @ ("scan" | "uninstall" | "force-remove" | "remove-entry" | "trace" | "restore"
            | "purge"),
            arg,
        ] => (*cmd, *arg),
        ["context-menu", switch @ ("on" | "off")] => ("context-menu", *switch),
        _ => return Err(usage()),
    };
    let cleaning = matches!(cmd, "force-remove" | "uninstall") && !opts.no_clean;
    if (opts.csv && (opts.json || cmd != "list"))
        || (opts.msi && cmd != "trace")
        || ((opts.quiet || opts.no_clean) && cmd != "uninstall")
        || (opts.all && !cleaning && cmd != "update")
        || (only.is_some() && (opts.all || !cleaning))
    {
        return Err(usage());
    }
    if let Some(path) = only {
        opts.only = Some(reviewed(&std::fs::read(path)?)?);
    }
    opts.command = cmd.into();
    opts.arg = arg.into();
    Ok(opts)
}

#[cfg(not(windows))]
fn run(_: &Options, _: &mut Value) -> Result<(), Failure> {
    Err(clearwell_uninstall::UNSUPPORTED.to_owned().into())
}

#[cfg(windows)]
use cli::windows::run;

fn report_error(out: &mut Value, failure: &Failure) {
    if !out.is_object() {
        *out = json!({"result": out});
    }
    out["error"] = json!(failure.message);
    out["code"] = json!(failure.code);
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), ["-h" | "--help" | "help"]) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut out = json!({});
    let result = parse(&args).and_then(|opts| run(&opts, &mut out));
    if let Err(e) = &result {
        eprintln!("{}", e.message);
        report_error(&mut out, e);
    }
    if args.contains(&"--json") {
        println!("{out}");
    }
    ExitCode::from(result.err().map_or(0, |e| e.code))
}
