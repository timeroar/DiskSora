use super::*;
// Exercise hit testing through GPUI on temporary fixtures only. These events
// are confined to this window and never move the desktop pointer.
fn click(window: &mut Window, cx: &mut App, position: Point<Pixels>, button: MouseButton) {
    click_with(window, cx, position, button, Modifiers::default(), 1);
}
fn click_with(
    window: &mut Window,
    cx: &mut App,
    position: Point<Pixels>,
    button: MouseButton,
    modifiers: Modifiers,
    click_count: usize,
) {
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button,
            modifiers,
            click_count,
        }),
        cx,
    );
}

impl Desktop {
    #[cfg(windows)]
    pub(crate) fn test_update_messages(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let size = window.viewport_size();
            click(
                window,
                cx,
                point(size.width - px(48.), size.height - px(18.)),
                MouseButton::Left,
            );
            weak.update(cx, |this, _| {
                let Some(Sheet::Details(_, lines)) = &this.sheet else {
                    panic!("missing source details")
                };
                assert_eq!(lines.len(), 3);
                assert!(lines[1].starts_with("scoop:") && lines[2].starts_with("chocolatey:"));
                eprintln!("source messages verified");
            })
            .unwrap();
        });
    }

    pub(crate) fn test_ffmpeg(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let size = window.viewport_size();
            weak.update(cx, |this, _| {
                assert!(this.needs_ffmpeg() && !this.ffmpeg.available)
            })
            .unwrap();
            click(
                window,
                cx,
                point(size.width - px(164.), size.height - px(23.)),
                MouseButton::Left,
            );
            weak.update(cx, |this, _| {
                assert!(matches!(this.sheet, Some(Sheet::External(_))));
                eprintln!("ffmpeg setup verified");
            })
            .unwrap();
        });
    }
    #[cfg(windows)]
    pub(crate) fn test_restore(
        &self,
        reply: std::sync::mpsc::Receiver<crate::software::Reply>,
        window: &mut Window,
    ) {
        window.on_next_frame(move |window, cx| {
            let center = window.viewport_size().width / 2.;
            click(window, cx, point(center, px(220.)), MouseButton::Left);
            window.on_next_frame(move |window, cx| {
                click(
                    window,
                    cx,
                    point(center + px(330.), window.viewport_size().height - px(58.)),
                    MouseButton::Left,
                );
                window.on_next_frame(move |window, cx| {
                    click(
                        window,
                        cx,
                        point(
                            center + px(330.),
                            window.viewport_size().height / 2. + px(87.),
                        ),
                        MouseButton::Left,
                    );
                    assert_eq!(
                        reply.try_recv(),
                        Ok(crate::software::Reply::Restore(vec![1]))
                    );
                    eprintln!("selected restore verified");
                });
            });
        });
    }

    #[cfg(windows)]
    pub(crate) fn test_batch_stop(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let size = window.viewport_size();
            let status = point(px(300.), size.height - px(21.));
            click(window, cx, status, MouseButton::Left);
            weak.update(cx, |this, _| assert!(this.apps.expanded && this.busy))
                .unwrap();
            window.on_next_frame(move |window, cx| {
                click(window, cx, status, MouseButton::Left);
                weak.update(cx, |this, _| assert!(!this.apps.expanded && this.busy))
                    .unwrap();
                click(
                    window,
                    cx,
                    point(size.width - px(55.), size.height - px(21.)),
                    MouseButton::Left,
                );
                weak.update(cx, |this, _| {
                    assert!(
                        this.apps
                            .cancel
                            .as_ref()
                            .unwrap()
                            .0
                            .load(std::sync::atomic::Ordering::Relaxed)
                    );
                    assert!(this.busy && this.apps.progress.is_some());
                    assert!(!this.apps.expanded);
                    if this.apps.id() == "updates" {
                        let activity = this.apps.progress.as_ref().unwrap();
                        assert_eq!(activity.position, Some((2, 5)));
                        assert_eq!(activity.item, "image-tools");
                        assert_eq!(activity.outcomes, [true, false]);
                        eprintln!("update queue stop verified");
                    } else {
                        eprintln!("uninstall queue stop verified");
                    }
                })
                .unwrap();
            });
        });
    }

    #[cfg(windows)]
    pub(crate) fn test_update_confirm(
        &self,
        reply: std::sync::mpsc::Receiver<crate::software::Reply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let size = window.viewport_size();
            click(
                window,
                cx,
                point(size.width / 2. + px(280.), size.height / 2. + px(235.)),
                MouseButton::Left,
            );
            weak.update(cx, |this, _| {
                assert_eq!(reply.try_recv(), Ok(crate::software::Reply::Confirm));
                let a = this.apps.progress.as_ref().unwrap();
                assert_eq!(a.queue.len(), 12);
                assert_eq!(a.stage, "updates.installing");
                assert!(!this.apps.expanded && this.apps.dialog.is_none());
                eprintln!("update modal verified");
            })
            .unwrap();
        });
    }

    #[cfg(windows)]
    pub(crate) fn test_uninstall_cancel(
        &self,
        reply: std::sync::mpsc::Receiver<crate::software::Reply>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let middle = window.viewport_size().height / 2.;
            click(window, cx, point(px(64.), px(76.)), MouseButton::Left);
            weak.update(cx, |this, _| {
                assert!(this.page == Page::Software && this.apps.dialog.is_some());
            })
            .unwrap();
            click(
                window,
                cx,
                point(
                    window.viewport_size().width / 2. + px(250.),
                    middle + px(85.),
                ),
                MouseButton::Left,
            );
            weak.update(cx, |this, _| {
                assert_eq!(reply.try_recv(), Ok(crate::software::Reply::Dismiss));
                assert!(this.apps.dialog.is_none());
                assert_eq!(
                    this.apps
                        .selection
                        .marked
                        .iter()
                        .copied()
                        .collect::<Vec<_>>(),
                    vec![0]
                );
                assert_eq!(this.apps.selection.visible.len(), 12);
                eprintln!("uninstall modal cancel verified");
            })
            .unwrap();
        });
    }

    pub(in crate::ui) fn test_stop(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let size = window.viewport_size();
            click(
                window,
                cx,
                point(size.width - px(32.), size.height - px(16.)),
                MouseButton::Left,
            );
            weak.update(cx, |this, _| {
                assert!(this.job.as_ref().unwrap().control.is_stop_requested());
                eprintln!("stop button verified");
            })
            .unwrap();
        });
    }
    pub(in crate::ui) fn test_file_tip(&self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            click(window, cx, point(px(405.), px(157.)), MouseButton::Left);
            weak.update(cx, |this, _| {
                assert_eq!(this.selected, Some(0));
                assert_eq!(this.results[&BrokenFiles].files, 2);
                assert!(!this.results[&BrokenFiles].partial);
                eprintln!("broken results verified");
            })
            .unwrap();
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(411.), px(158.)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        });
    }

    // 880 x 630 fixture, default scaling. Click the chart controls, a type and Apply.
    pub(in crate::ui) fn test_disk_options(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            click(window, cx, point(px(625.), px(23.)), MouseButton::Left);
            view.update(cx, |this, _| {
                assert!(matches!(this.sheet, Some(Sheet::Edit(_))))
            })
            .unwrap();
            window.on_next_frame(move |window, cx| {
                for (x, y) in [(345., 201.), (292., 244.), (113., 413.), (750., 515.)] {
                    click(window, cx, point(px(x), px(y)), MouseButton::Left);
                }
                view.update(cx, |this, _| {
                    assert!(this.sheet.is_none());
                    let opts = &this.preset.disk_usage;
                    assert_eq!(opts.sunburst_levels, 4);
                    assert_eq!(opts.detail_group_exp, 3);
                    assert!(!opts.type_folder && opts.type_audio);
                    eprintln!("disk options verified");
                })
                .unwrap();
            });
        })
    }

    pub(in crate::ui) fn test_space_tabs(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            view.update(cx, |this, _| {
                assert_eq!(this.current(), Some(Temporary));
                assert!(this.results[&Temporary].files > 0);
                assert!(this.results[&EmptyFolders].files > 0);
                assert!(this.results[&EmptyFiles].files > 0);
                assert!(this.disk.is_some());
            })
            .unwrap();
            click(window, cx, point(px(74.), px(276.)), MouseButton::Left);
            view.update(cx, |this, cx| {
                assert_eq!(this.current(), Some(BigFiles));
                assert!(this.job.is_none());
                let result = &this.results[&BigFiles];
                assert!(result.entry(0).unwrap().path.ends_with("big.bin"));
                let files = result.files;
                this.edit(Section::Filters, window, cx);
                this.submit_editor(false, cx);
                assert_eq!(this.results[&BigFiles].files, files);
                eprintln!("shared tabs verified: {files} big files");
            })
            .unwrap();
        })
    }

    pub(in crate::ui) fn test_tree_columns(&self, window: &mut Window, cx: &Context<Self>) {
        use crate::ui::panels::{FIXED, PAD};
        let view = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let bounds = view
                .update(cx, |this, _| this.tree_scroll.bounds())
                .unwrap();
            let start = bounds.origin + point(bounds.size.width - px(FIXED - PAD + 6.), px(14.));
            let end = start + point(px(116.), px(0.));
            let modifiers = Modifiers::default();
            let button = MouseButton::Left;
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: start,
                    pressed_button: None,
                    modifiers,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    position: start,
                    button,
                    modifiers,
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
            for position in [start + point(px(12.), px(0.)), end] {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        pressed_button: Some(button),
                        modifiers,
                    }),
                    cx,
                );
            }
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    position: end,
                    button,
                    modifiers,
                    click_count: 1,
                }),
                cx,
            );
            window.on_next_frame(move |window, cx| {
                view.update(cx, |this, _| {
                    let width = this
                        .config
                        .tree_name_width
                        .expect("drag should resize the name column");
                    assert!((width + FIXED - f32::from(bounds.size.width) - 116.).abs() < 2.);
                    assert!(this.tree_scroll.max_offset().x >= px(114.));
                    assert!(this.disk.as_ref().unwrap().order == Order::Size);
                })
                .unwrap();
                click_with(window, cx, end, button, modifiers, 2);
                view.update(cx, |this, _| {
                    assert_eq!(this.config.tree_name_width, None);
                    eprintln!("tree resize and reset verified");
                })
                .unwrap();
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: bounds.origin + point(px(94.), px(43.)),
                        pressed_button: None,
                        modifiers,
                    }),
                    cx,
                );
            });
        });
    }

    pub(in crate::ui) fn test_menu_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let disk = self.current() == Some(DiskUsage);
        let original = self.page;
        let view = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let position = point(px(315.), px(if disk { 235. } else { 199. }));
            if disk && crate::arg("--ui-zoom=").as_deref() == Some("b") {
                let (index, id) = view
                    .update(cx, |this, _| {
                        let d = this.disk.as_ref().unwrap();
                        let index = d
                            .rows
                            .iter()
                            .enumerate()
                            .position(|(i, r)| !d.is_group(i) && d.node(r.0).folder.is_some())
                            .unwrap();
                        (index, d.rows[index].0)
                    })
                    .unwrap();
                let folder = point(px(315.), px(235. + 29. * (index - 1) as f32));
                click(window, cx, folder, MouseButton::Left);
                view.update(cx, |this, _| {
                    let d = this.disk.as_ref().unwrap();
                    assert!(d.focus != id && d.picked.contains(&id));
                })
                .unwrap();
                click_with(
                    window,
                    cx,
                    position,
                    MouseButton::Left,
                    Modifiers {
                        control: true,
                        ..Default::default()
                    },
                    1,
                );
                click(window, cx, folder, MouseButton::Right);
                let paths = view
                    .update(cx, |this, cx| {
                        let menu = this.popup.as_ref().unwrap();
                        assert_eq!(menu.items.len(), 2);
                        let i = menu.panes[0]
                            .entries
                            .iter()
                            .position(|e| e.action == Run("btn.permanent"))
                            .unwrap();
                        this.menu_pick(0, i, window, cx);
                        let prompt = this.prompt.take().unwrap();
                        assert!(prompt.second);
                        prompt.items
                    })
                    .unwrap();
                for key in ["shift-delete", "delete"] {
                    window.dispatch_event(
                        PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: Keystroke::parse(key).unwrap(),
                            is_held: false,
                            prefer_character_input: false,
                        }),
                        cx,
                    );
                    view.update(cx, |this, _| {
                        let prompt = this.prompt.take().unwrap();
                        assert_eq!(prompt.items, paths);
                        assert_eq!(prompt.second, key == "shift-delete");
                    })
                    .unwrap();
                }
                click(window, cx, folder, MouseButton::Left);
                click_with(
                    window,
                    cx,
                    folder,
                    MouseButton::Left,
                    Modifiers::default(),
                    2,
                );
                view.update(cx, |this, cx| {
                    assert_eq!(this.disk.as_ref().unwrap().focus, id);
                    this.up_directory(cx);
                })
                .unwrap();
                eprintln!("tree selection verified");
            }
            click(window, cx, position, MouseButton::Right);
            let at = view
                .update(cx, |this, _| {
                    assert!(this.page == original && this.sheet.is_none());
                    let popup = this
                        .popup
                        .as_ref()
                        .expect("right click must keep the list and open a menu");
                    assert_eq!(
                        popup.target,
                        if disk { Target::File } else { Target::Result }
                    );
                    let root = &popup.panes[0];
                    let i = if disk {
                        root.entries
                            .iter()
                            .position(|e| e.action == super::Command::Explorer)
                            .unwrap()
                    } else {
                        5
                    };
                    point(px(root.x + 90.), px(root.y + root.offsets[i] + 16.))
                })
                .unwrap();
            window.on_next_frame(move |window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
                if !disk {
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    window.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position: at,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                }
                cx.spawn(async move |cx| {
                    async_io::Timer::after(std::time::Duration::from_millis(340)).await;
                    let _ = view.update(cx, |this, _| {
                        assert!(this.page == original && this.sheet.is_none());
                        if disk {
                            assert_eq!(this.popup.as_ref().unwrap().panes.len(), 2)
                        } else {
                            assert!(this.popup.is_none() && this.prompt.is_some())
                        }
                        eprintln!("menu input verified");
                    });
                })
                .detach();
            })
        });
    }
}
