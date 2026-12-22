use super::*;
use clearwell_uninstall::{inventory::App, scan::Leftover};

#[cfg(windows)]
pub mod windows;

/// A question was not answered with yes.
const DECLINED: u8 = 3;
/// The name given matches no installed program, or several.
const NOT_FOUND: u8 = 4;
/// The command ran, and some of the items it worked through went wrong.
const PARTLY: u8 = 5;

fn partly(message: String) -> Failure {
    Failure {
        code: PARTLY,
        message,
    }
}

/// Whether a found item is to be removed: with a reviewed list, only if the list names it; otherwise if the scan is sure of it.
fn chosen(found: &Leftover, opts: &Options) -> bool {
    match &opts.only {
        Some(list) => list.contains(&found.target),
        None => {
            opts.all
                || found
                    .evidence
                    .select_by_default(found.certain, found.documents)
        }
    }
}

/// The listed items the scan does not offer. They are never removed: a list can drop items from a
/// scan, it cannot add a path of its own choosing to it.
fn not_offered<'a>(found: &[Leftover], opts: &'a Options) -> Vec<&'a Target> {
    opts.only
        .iter()
        .flatten()
        .filter(|listed| !found.iter().any(|f| &f.target == *listed))
        .collect()
}

/// The one program whose name equals `name`, or failing that the one containing it.
fn find<'a>(apps: &'a [App], name: &str) -> Result<&'a App, Failure> {
    let wanted = name.to_lowercase();
    let exact: Vec<&App> = apps
        .iter()
        .filter(|a| a.name.to_lowercase() == wanted)
        .collect();
    let hits = if exact.is_empty() {
        apps.iter()
            .filter(|a| a.name.to_lowercase().contains(&wanted))
            .collect()
    } else {
        exact
    };
    let message = match hits[..] {
        [one] => return Ok(one),
        [] => format!("no installed program matches '{name}'"),
        _ => format!(
            "'{name}' matches {} programs, be more specific:\n{}",
            hits.len(),
            hits.iter()
                .map(|a| format!("  {}", a.name))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    };
    Err(Failure {
        code: NOT_FOUND,
        message,
    })
}

fn consent(answer: &str) -> Result<(), Failure> {
    if matches!(answer.trim(), "y" | "Y" | "yes") {
        Ok(())
    } else {
        Err(Failure {
            code: DECLINED,
            message: "not confirmed (pass --yes to confirm)".into(),
        })
    }
}

fn csv_row(a: &App) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    format!(
        "{},{},{},{:?},{},{},{}",
        quote(&a.name),
        quote(&a.version),
        quote(&a.publisher),
        a.category,
        a.install_date.as_deref().unwrap_or_default(),
        a.size_kb.map(|kb| kb.to_string()).unwrap_or_default(),
        quote(&a.install_location)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwell_uninstall::scan::Evidence;

    #[test]
    fn all_verbs_and_restricted_flags() {
        for args in [
            "list --csv",
            "scan app --json",
            "uninstall app --quiet --no-clean --yes",
            "force-remove app --dry-run --all",
            "remove-entry app",
            "startup",
            "history",
            "update --all",
            "trace setup --msi",
            "context-menu on",
            "context-menu off",
            "restore 1-2",
            "purge 1-2",
        ] {
            let words: Vec<_> = args.split_whitespace().collect();
            let o = parse(&words).unwrap();
            assert_eq!(o.command, words[0]);
        }
        for args in [
            "list --json --csv",
            "scan x --csv",
            "update --only file",
            "uninstall --only",
            "force-remove x --all --only file",
            "uninstall a --no-clean --only file",
            "force-remove x --only --yes",
            "uninstall x --only q --only r",
            "startup --all",
            "context-menu maybe",
            "trace",
            "uninstall a b",
            "list --unknown",
            "remove-entry a --quiet",
            "scan a --msi",
            "purge",
            "uninstall --yes",
        ] {
            assert_eq!(
                parse(&args.split_whitespace().collect::<Vec<_>>())
                    .unwrap_err()
                    .code,
                2,
                "{args}"
            );
        }
    }

    #[test]
    fn reviewed_rows_never_inject_targets_or_bypass_defaults() {
        let row = |p: &str| Leftover {
            target: Target::Dir { path: p.into() },
            evidence: Evidence::InstallLocation,
            certain: true,
            documents: 0,
            size_kb: 1,
        };
        let mut doc = row("doc");
        doc.documents = 1;
        let mut weak = row("weak");
        weak.evidence = Evidence::NameMatch;
        let scan = [row("ok"), doc, weak];
        assert_eq!(
            scan.each_ref().map(|l| chosen(l, &Options::default())),
            [true, false, false]
        );
        let text = json!([scan[2], row("injected")]).to_string();
        assert_eq!(json!(scan)[0]["target"]["kind"], "dir");
        let wide: Vec<_> = [255, 254]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        for bytes in [wide.as_slice(), text.as_bytes()] {
            let opts = Options {
                only: Some(reviewed(bytes).unwrap()),
                ..Default::default()
            };
            assert_eq!(
                scan.each_ref().map(|l| chosen(l, &opts)),
                [false, false, true]
            );
            assert_eq!(not_offered(&scan, &opts), [&row("injected").target]);
        }
        assert!(reviewed(b"{}").is_err());
        assert!(reviewed(&[255, 254, 0]).is_err());
        assert!(reviewed(b"[]").unwrap().is_empty());
    }

    #[test]
    fn name_resolution_exit_codes_and_partial_json() {
        let apps = ["App", "App Plus"].map(|name| App {
            name: name.into(),
            ..Default::default()
        });
        assert_eq!(find(&apps, "APP").unwrap().name, "App");
        assert_eq!(find(&apps, "pl").unwrap().name, "App Plus");
        for q in ["ap", "other"] {
            assert_eq!(find(&apps, q).unwrap_err().code, 4);
        }
        assert_eq!(Failure::from(String::new()).code, 1);
        assert_eq!(consent("").unwrap_err().code, 3);
        assert!(consent("yes\n").is_ok());
        let mut out = json!({"removal":{"batch":"123-4"}});
        report_error(&mut out, &partly("one failure".into()));
        assert_eq!(out["code"], 5);
        assert_eq!(out["removal"]["batch"], "123-4");
        assert!(
            csv_row(&App {
                name: "A,\"X\"".into(),
                ..Default::default()
            })
            .starts_with("\"A,\"\"X\"\"\",")
        );
        let inv = clearwell_uninstall::inventory::Inventory {
            apps: apps.to_vec(),
            warnings: vec![],
        };
        assert_eq!(json!(inv)["apps"][1]["category"], "apps");
    }
}
