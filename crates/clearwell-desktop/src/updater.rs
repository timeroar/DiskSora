//! Desktop update flow. Network and disk operations stay off the GPUI thread.
use super::*;
use anyhow::{Context as _, ensure};
use dupclean_engine::{
    VERSION,
    app_update::{self, Check, Error, VerifiedPackage},
    i18n::t,
};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    process::Command,
};

pub fn portable() -> bool {
    flag("--portable")
        || std::env::current_exe()
            .is_ok_and(|exe| exe.with_file_name("Clearwell.portable").is_file())
}

fn message(e: Error) -> anyhow::Error {
    anyhow::anyhow!(
        "{}",
        t(match e {
            Error::NoAddress => "update.no_address",
            Error::NoCurl => "update.no_curl",
            Error::AuthRequired => "update.auth_required",
            Error::NoRelease => "update.no_release",
            Error::Network => "update.network",
            Error::InvalidRelease => "update.invalid_release",
            Error::MissingPackage => "update.missing_package",
            Error::MissingChecksum => "update.missing_checksum",
            Error::Mismatch => "update.mismatch",
            Error::File => "update.file_error",
        })
    )
}

impl Desktop {
    pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        #[cfg(windows)]
        if self.apps.associating() {
            operations::info(&t("update.check"), &t("update.tracking"));
            return;
        }
        let portable = self.config.portable_root.is_some();
        self.busy = true;
        self.status = t("update.checking");
        cx.notify();
        let (sender, receiver) = async_channel::bounded(1);
        let task = cx.background_executor().spawn(async move {
            let result = check_and_download(portable, sender);
            if let Err(err) = &result {
                operations::info(&t("update.failed"), &format!("{err:#}"));
            }
            result
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(status) = receiver.recv().await {
                let _ = weak.update(cx, |this, cx| {
                    this.status = status;
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Some(status)) => this.status = status,
                    Ok(None) => {
                        let _ = preferences::save(&this.config, this.dark);
                        cx.quit();
                    }
                    Err(err) => this.status = format!("{err:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn check_and_download(
    portable: bool,
    sender: async_channel::Sender<String>,
) -> anyhow::Result<Option<String>> {
    let Check::Available(update) = app_update::check(portable).map_err(message)? else {
        let status = i18n::tf("update.current", &[("version", VERSION)]);
        operations::info(&t("update.check"), &status);
        return Ok(Some(status));
    };
    if !operations::confirm(
        &t("update.download"),
        &i18n::tf("update.offer", &[("file", update.filename())]),
    ) {
        return Ok(Some(t("btn.cancel")));
    }
    let _ = sender.try_send(t("update.downloading"));
    let package = update.download_verified().map_err(message)?;
    let prompt = t(if portable {
        "update.replace_now"
    } else {
        "update.setup_now"
    });
    if !operations::confirm(
        &t("update.apply"),
        &format!("{prompt}\n\n{}", package.path.display()),
    ) {
        let path = package.keep();
        if let Some(dir) = path.parent() {
            let _ = open::that(dir);
        }
        return Ok(Some(format!("{}  {}", t("update.saved"), path.display())));
    }
    if let Err(err) = apply(&package, portable) {
        let path = package.keep();
        return Err(err.context(format!("{}  {}", t("update.saved"), path.display())));
    }
    if !portable {
        package.keep();
    }
    Ok(None)
}

fn apply(package: &VerifiedPackage, portable: bool) -> anyhow::Result<()> {
    if !portable {
        Command::new(&package.path).spawn()?;
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    replace_portable(&exe, &package.file, |path| {
        Command::new(path).arg("--portable").spawn().map(|_| ())
    })
}

fn replace_portable(
    exe: &Path,
    file: &fs::File,
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> anyhow::Result<()> {
    // Only read this single root entry. Never extract arbitrary archive paths.
    let mut zip = zip::ZipArchive::new(file)?;
    let mut entry = zip.by_name("dupclean.exe")?;
    let size = entry.size();
    ensure!(
        entry.is_file() && (2..=512 * 1024 * 1024).contains(&size),
        "Invalid executable size"
    );
    let mut staged = tempfile::NamedTempFile::new_in(exe.parent().context("Missing directory")?)?;
    let copied = io::copy(&mut entry.by_ref().take(size + 1), &mut staged)?;
    ensure!(copied == size, "Invalid executable length");
    staged.as_file().sync_all()?;
    let staged = staged.into_temp_path();
    let backup = exe.with_extension("exe.previous");
    fs::rename(exe, &backup)?;
    if let Err(err) = fs::rename(&staged, exe).and_then(|_| launch(exe)) {
        fs::rename(&backup, exe).with_context(|| format!("Restore {}", backup.display()))?;
        return Err(err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{fs, io, replace_portable};
    use std::io::Write;

    fn archive(name: &str) -> fs::File {
        let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"new version").unwrap();
        zip.finish().unwrap()
    }

    #[test]
    fn update_preserves_user_files_and_previous_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Clearwell.exe");
        let config = dir.path().join("settings.json");
        fs::write(&config, "settings").unwrap();
        fs::write(&exe, "old").unwrap();
        replace_portable(&exe, &archive("dupclean.exe"), |path| {
            assert_eq!(path, exe);
            assert_eq!(fs::read(path)?, b"new version");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            fs::read(exe.with_extension("exe.previous")).unwrap(),
            b"old"
        );
        assert_eq!(fs::read(config).unwrap(), b"settings");
    }

    #[test]
    fn failure_keeps_the_original_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("dupclean.exe");
        fs::write(&exe, "old").unwrap();
        for name in ["nested/dupclean.exe", "../dupclean.exe"] {
            assert!(
                replace_portable(&exe, &archive(name), |_| panic!("unexpected launch")).is_err()
            );
            assert_eq!(fs::read(&exe).unwrap(), b"old");
        }
        assert!(
            replace_portable(&exe, &archive("dupclean.exe"), |_| Err(io::Error::other(
                "launch failed"
            )))
            .is_err()
        );
        assert_eq!(fs::read(exe).unwrap(), b"old");
    }
}
