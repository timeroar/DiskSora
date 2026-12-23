//! Original 16px DiskSora glyphs, resolved alongside the GPUI Kit assets.
use gpui_kit::{AssetSource, SharedString, assets};
use std::borrow::Cow;

pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        match path {
            "brand/disksora.png" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../../winres/disksora.png"
                ))));
            }
            "brand/disksora-dark.png" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../../winres/disksora-dark.png"
                ))));
            }
            _ => {}
        }
        let Some(key) = path.strip_prefix("menu/") else {
            return assets::Assets.load(path);
        };
        let (stroke, commands) = match key {
            "win.svg" => (
                "1.75",
                "M2.5 2.5H6.5V6.5H2.5Z M9.5 2.5H13.5V6.5H9.5Z M2.5 9.5H6.5V13.5H2.5Z M9.5 9.5H13.5V13.5H9.5Z",
            ),
            "npm.svg" => ("1.9", "M2.5 13V2.8H13.5V13H9.7V6.1H6.4V13Z"),
            "pip.svg" => (
                "1.35",
                "M4.7 5.4V3Q4.7 1.7 6 1.7H10Q11.3 1.7 11.3 3V6.4Q11.3 8 9.7 8H6.3Q4.7 8 4.7 9.6V13Q4.7 14.3 6 14.3H10Q11.3 14.3 11.3 13V10.6 M8 5H3Q1.6 5 1.6 6.4V9.6Q1.6 11 3 11H4.7 M8 11H13Q14.4 11 14.4 9.6V6.4Q14.4 5 13 5H11.3 M6.5 3.4H6.6 M9.4 12.6H9.5",
            ),
            "box.svg" => (
                "1.4",
                "M8 1.5L14 4.8V11.2L8 14.5L2 11.2V4.8Z M2 4.8L8 8L14 4.8 M8 8V14.5 M5 3.2L11 6.5",
            ),
            "net.svg" => ("1.8", "M2 12H2.2 M5 12V4L12 12V4"),
            "scoop.svg" => ("1.4", "M2 5H14L12 14H4Z M4 6A4 4 0 0 1 12 6 M5 7Q8 12 11 7"),
            "choco.svg" => ("1.3", "M2 2H14V14H2Z M6 2V14 M10 2V14 M2 8H14"),
            "cpp.svg" => ("1.5", "M6 5L2 8L6 11 M10 5L14 8L10 11 M9 3L7 13"),
            "print.svg" => (
                "1.25",
                "M4 5V2H12V5 M4 11H1.5V5H14.5V11H12 M4 9H12V14H4Z M11 7H13",
            ),
            "history.svg" => ("1.25", "M3 8A5 5 0 1 0 5 4 M3 2V4.5H5.5 M8 5V8L10 9.5"),
            "library.svg" => (
                "1.15",
                "M2 3H5V13H2Z M6.5 3H9.5V13H6.5Z M11 4L13.5 3.3L15 12.5L12.5 13.2Z",
            ),
            "pin.svg" => ("1.25", "M5.5 1.5H10.5L9.8 6L12 8.5H4L6.2 6Z M8 8.5V14.5"),
            "open.svg" => (
                "1.2",
                "M1.5 12.8V3.5Q1.5 2.6 2.6 2.6H6L7.8 4.4H12Q13.3 4.4 13.3 5.7V6.3 M1.6 12.8L3.3 7.3Q3.6 6.5 4.5 6.5H14Q14.9 6.5 14.5 7.5L12.9 12.3Q12.6 13.1 11.8 13.1H2Z",
            ),
            "edit.svg" => (
                "1.2",
                "M2.3 13.7L3 10.3L11.1 2.2Q11.8 1.5 12.6 2.3L13.7 3.4Q14.5 4.2 13.8 4.9L5.7 13Z M9.6 3.7L12.3 6.4",
            ),
            "share.svg" => (
                "1.25",
                "M8 10V1.8 M5 4.5L8 1.5L11 4.5 M4 7H2.8V14.2H13.2V7H12",
            ),
            "backup.svg" | "sync.svg" => (
                "1.25",
                "M3.2 6.5A5 5 0 0 1 12.6 5.2 M12.8 2.2V5.4H9.6 M12.8 9.5A5 5 0 0 1 3.4 10.8 M3.2 13.8V10.6H6.4",
            ),
            "scan.svg" => (
                "1.3",
                "M6.8 2A4.8 4.8 0 1 0 6.8 11.6A4.8 4.8 0 1 0 6.8 2Z M10.3 10.3L14.2 14.2",
            ),
            "cut.svg" => (
                "1.28",
                "M7.9 8.4L13.2 2 M2.8 2L10 10 M6.1 10.1L8 8 M6.7 11.8A2.15 2.15 0 1 1 2.4 11.8A2.15 2.15 0 1 1 6.7 11.8Z M13.6 11.8A2.15 2.15 0 1 1 9.3 11.8A2.15 2.15 0 1 1 13.6 11.8Z",
            ),
            "copy.svg" => (
                "1.28",
                "M5.6 10.6H3.5Q2 10.6 2 9V3.5Q2 2 3.5 2H9Q10.5 2 10.5 3.5V5.5 M6.9 5.5H12.6Q14 5.5 14 7V12.5Q14 14 12.5 14H7Q5.5 14 5.5 12.5V7Q5.5 5.5 6.9 5.5Z",
            ),
            "rename.svg" => (
                "1.28",
                "M2.3 13.7L3 10.3L11.1 2.2Q11.8 1.5 12.6 2.3L13.7 3.4Q14.5 4.2 13.8 4.9L5.7 13Z M9.6 3.7L12.3 6.4",
            ),
            "delete-item.svg" => (
                "1.28",
                "M1.6 4H14.4 M5.6 4V2H10.4V4 M3.3 4L4 13Q4 14 5 14H11Q12 14 12 13L12.7 4 M6.5 6.4V11.8 M9.5 6.4V11.8",
            ),
            "parent.svg" | "folder.svg" => (
                "1.28",
                "M1.5 12.8V3.5Q1.5 2.6 2.6 2.6H6L7.8 4.4H12Q13.3 4.4 13.3 5.7V6.3 M1.6 12.8L3.3 7.3Q3.6 6.5 4.5 6.5H14Q14.9 6.5 14.5 7.5L12.9 12.3Q12.6 13.1 11.8 13.1H2Z",
            ),
            "archive.svg" => (
                "1.28",
                "M1.5 2.3H14.5V5.5H1.5Z M2.7 5.5V12.5Q2.7 13.7 4 13.7H12Q13.3 13.7 13.3 12.5V5.5 M6.5 8H9.5V10.5H6.5Z",
            ),
            "move.svg" => (
                "1.28",
                "M1.4 12.2V3.5Q1.4 2.6 2.5 2.6H6L7.7 4.4H13.5Q14.6 4.4 14.6 5.4V12Q14.6 13.3 13.3 13.3H2.6Q1.4 13.3 1.4 12.2Z M8 6.2V11.6 M5.3 8.9H10.7",
            ),
            "applications.svg" | "choose-app.svg" | "app.svg" => (
                "1.28",
                "M2 2H6.5V6.5H2Z M9.5 2H14V6.5H9.5Z M2 9.5H6.5V14H2Z M9.4 14L14 9.4 M9.4 9.4H14V14",
            ),
            "favorite.svg" => (
                "1.28",
                "M5 2H11L10.3 6.1L12.3 8.7V9.6H3.7V8.7L5.7 6.1Z M8 9.6V14.6",
            ),
            "shelf.svg" => (
                "1.28",
                "M1.5 9L4 3H12L14.5 9V13.2H1.5Z M1.6 8.5H5L6.4 10.2H9.6L11 8.5H14.4",
            ),
            "copy-path.svg" | "copy-parent.svg" | "link.svg" => (
                "1.28",
                "M6.7 5.4L9.3 2.8A2.9 2.9 0 0 1 13.3 6.9L10.8 9.3 M5.3 6.7L2.7 9.2A2.9 2.9 0 0 0 6.8 13.3L9.4 10.7 M5.6 10.4L10.4 5.6",
            ),
            "reveal-menu.svg" | "reveal.svg" | "desktop.svg" => (
                "1.28",
                "M3 1.6H13Q14.6 1.6 14.6 3.2V12.8Q14.6 14.4 13 14.4H3Q1.4 14.4 1.4 12.8V3.2Q1.4 1.6 3 1.6Z M1.6 5.1H14.4 M4 8H7.3L8.4 9H12V12H4Z",
            ),
            "properties.svg" => (
                "1.28",
                "M14.4 8A6.4 6.4 0 1 1 1.6 8A6.4 6.4 0 1 1 14.4 8Z M8 6.9V11.8 M8 4.1V5.4",
            ),
            "more.svg" => ("2.2", "M1.9 8H4.3 M6.8 8H9.2 M11.7 8H14.1"),
            "copy-name.svg" | "documents.svg" => (
                "1.28",
                "M3 1.5H9.5L13 5V14.5H3Z M9 1.5V5.5H13 M5.3 8H10.7 M5.3 10.5H9.4",
            ),
            "send-to.svg" | "send.svg" => ("1.28", "M1.7 6.7L14.6 1.4L9.8 14.4L7 9Z M7 9L14 2"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path d="{commands}" stroke="black" stroke-width="{stroke}" fill="none"/></svg>"#).into_bytes())))
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        assets::Assets.list(path)
    }
}
