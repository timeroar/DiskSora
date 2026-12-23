use super::{Command::*, Entry, Pane, Target, commands, explorer};
use crate::ui::icons;
use gpui_kit::AssetSource;
use std::path::Path;
#[test]
fn disk_commands_keep_original_order_groups_and_shortcuts() {
    let rows = commands(Path::new("demo.txt"), Target::File, false);
    assert_eq!(
        rows.iter().map(|e| e.action).collect::<Vec<_>>(),
        [
            Run("menu.cut"),
            Run("menu.copy"),
            Run("btn.rename"),
            Run("menu.delete"),
            Run("space.open"),
            Run("btn.permanent"),
            Run("menu.zip"),
            Run("menu.move"),
            Branch(-1),
            Run("menu.add_favorite"),
            Run("menu.add_shelf"),
            Run("label.ctx_copy_full"),
            Explorer,
            Run("space.properties"),
            Branch(0)
        ]
    );
    assert_eq!(
        rows.iter()
            .filter(|e| e.divider)
            .map(|e| e.action)
            .collect::<Vec<_>>(),
        [Run("space.open"), Run("menu.zip"), Branch(-1), Branch(0)]
    );
    assert_eq!(
        rows.iter().map(|e| e.access.as_str()).collect::<String>(),
        "opfhqlaxri"
    );
    assert_eq!(rows[5].hint, "Shift+Del");
    assert!(rows[6].label.contains("demo.zip"));
    assert_eq!(
        [&rows[4].hint, &rows[10].hint, &rows[13].hint].map(String::as_str),
        ["Enter", "Ctrl+Shift+A", "Alt+Enter"]
    );
    for e in rows {
        assert!(
            icons::Icons
                .load(&format!("menu/{}.svg", e.symbol))
                .unwrap()
                .is_some()
        );
    }
}
#[test]
fn protected_directory_and_file_group_cannot_mutate() {
    let path = Path::new("dir");
    let rows = commands(path, Target::Directory, true);
    for i in [0, 2, 3, 5, 7, 8, 14] {
        assert!(!rows[i].enabled)
    }
    let rows = commands(path, Target::Group, false);
    assert_eq!(
        rows.iter().map(|e| e.action).collect::<Vec<_>>(),
        [Run("space.open"), Run("label.ctx_copy_full")]
    );
}
#[test]
fn results_commands_are_separate_and_do_not_delete_files() {
    let rows = commands(Path::new("a.txt"), Target::Result, false);
    assert_eq!(rows.len(), 10);
    assert_eq!(rows.iter().filter(|e| e.divider).count(), 3);
    assert_eq!(rows[0].action, Run("label.ctx_open"));
    assert_eq!(rows[9].action, Run("label.ctx_exclude"));
    assert!(
        rows.iter()
            .all(|e| !matches!(e.action, Run("menu.delete" | "btn.permanent") | Branch(_)))
    );
}
#[test]
fn edge_anchor_flips_submenu_and_bounds_long_lists() {
    let path = Path::new("dir/file.txt");
    let size = (880., 570.);
    let mut root = Pane::new(
        commands(path, Target::File, false),
        (878., 569.),
        size,
        Some(Target::File),
        &[],
    );
    assert_eq!(root.h, 425.);
    assert_eq!(root.offsets[4], 60.);
    assert_eq!((root.x + root.w, root.y + root.h), (872., 562.));
    root.active = root.entries.iter().position(|e| e.action == Explorer);
    let parents = [root];
    let rows = explorer(path);
    #[cfg(windows)]
    assert_eq!(rows.len(), 4);
    let child = Pane::new(rows, (0., 0.), size, None, &parents);
    assert_eq!(child.x + child.w, parents[0].x + 2.);
    assert!(child.y + child.h <= 562.);
    let long = Pane::new(
        vec![Entry::new(Notice, "menu.loading", "", ""); 40],
        (0., 0.),
        size,
        None,
        &parents,
    );
    assert_eq!((long.y, long.h), (8., 554.));
}

#[test]
fn permanent_delete_starts_at_irreversible_confirmation() {
    let items = vec![
        ("file".into(), Target::File),
        ("folder".into(), Target::Directory),
    ];
    let recycle = super::Prompt::delete(items.clone(), false);
    assert!(!recycle.permanent && !recycle.second);
    let prompt = super::Prompt::delete(items.clone(), true);
    assert!(prompt.permanent && prompt.second);
    assert_eq!(prompt.items, items);
}
