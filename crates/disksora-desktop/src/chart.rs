use super::*;
use crate::{
    disk::Part,
    ui::{Colors, bytes},
};
use gpui_kit::prelude::FluentBuilder;
use std::{cell::Cell, rc::Rc};

pub fn tint(id: usize) -> Hsla {
    let colors = [
        0x087d79, 0x3474a2, 0x8d609b, 0xb16c30, 0x477f58, 0x495dab, 0x9d536b, 0x397b91,
    ];
    rgb(if id == usize::MAX {
        0x617683
    } else {
        colors[id % colors.len()]
    })
    .into()
}

fn sector(p: &Part, bounds: Bounds<Pixels>, window: &mut Window) {
    let radius = f32::from(bounds.size.width.min(bounds.size.height)) * 0.49;
    let center = bounds.center();
    let (a, b) = p.radii();
    let mut path = PathBuilder::fill();
    let pos = |r: f32, t: f32| point(center.x + px(r * t.sin()), center.y - px(r * t.cos()));
    let sweep = p.end - p.start;
    let steps = (sweep * radius / 4.).ceil().max(2.) as usize;
    let angle = |i: usize| p.start + sweep * i as f32 / steps as f32;
    path.move_to(pos(a * radius, p.start));
    for i in 0..=steps {
        path.line_to(pos((b * radius - 1.).max(0.), angle(i)));
    }
    for i in (0..=steps).rev() {
        path.line_to(pos(a * radius, angle(i)));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, tint(p.color).opacity(1. - p.ring as f32 * 0.16));
    }
}

impl Desktop {
    pub fn open_node(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(d) = self.disk.as_mut() else { return };
        let Some(node) = d.get(id) else {
            return;
        };
        if node.folder.is_some() {
            d.focus(id);
            self.scroll = UniformListScrollHandle::new();
            self.selected = None;
        } else {
            let parent = node.parent;
            let expanded = d.expanded_files.insert(parent);
            if d.focus != parent
                && (d.is_live()
                    || d.node(parent)
                        .folder
                        .as_ref()
                        .is_some_and(|f| f.children.contains(&id)))
            {
                d.focus(parent);
            } else if expanded {
                d.rows_changed()
            }
            self.group_selected = false;
            d.pick(id, false, false);
            self.selected = Some(id);
            if let Some(i) = d.rows.iter().position(|r| r.0 == id) {
                self.scroll.scroll_to_item(i, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    pub fn chart(&self, c: Colors, wide: bool, cx: &Context<Self>) -> AnyElement {
        let d = self.disk.as_ref().unwrap();
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let paint_bounds = bounds.clone();
        let sun = self.sun;
        let parts = d.parts.clone();
        let paint = canvas(
            |_, _, _| (),
            move |area, _, window, _| {
                paint_bounds.set(area);
                if sun {
                    for p in &parts {
                        sector(p, area, window);
                    }
                }
            },
        )
        .absolute()
        .size_full();
        let coordinates = move |b: Bounds<Pixels>, p: Point<Pixels>| {
            let (x, y) = if sun {
                let r = b.size.width.min(b.size.height) * 0.49;
                ((p.x - b.center().x) / r, (p.y - b.center().y) / r)
            } else {
                (
                    (p.x - b.origin.x) / b.size.width,
                    (p.y - b.origin.y) / b.size.height,
                )
            };
            (x, y)
        };
        let menu_bounds = bounds.clone();
        let mut view = div()
            .id("plot")
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(paint)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let Some(d) = &this.disk else { return };
                    let (x, y) = coordinates(menu_bounds.get(), event.position);
                    if let Some(id) = d.hit(x, y, sun) {
                        let target = if d.node(id).folder.is_some() {
                            crate::ui::Target::Directory
                        } else {
                            crate::ui::Target::File
                        };
                        this.menu(d.path(id), target, event.position, window, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let Some(d) = &this.disk else { return };
                let (x, y) = coordinates(bounds.get(), event.position());
                if let Some(id) = d.hit(x, y, sun) {
                    this.open_node(id, cx);
                } else if sun && x.hypot(y) < 0.25 && d.focus != d.root {
                    this.open_node(d.node(d.focus).parent, cx);
                }
            }));
        if d.parts.is_empty() {
            return view
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(if d.is_live() {
                            disksora_engine::i18n::t("label.scanning")
                        } else {
                            "0 B".into()
                        }),
                )
                .into_any_element();
        }
        if sun {
            view = view.cursor_pointer().child(
                div()
                    .size_full()
                    .flex()
                    .justify_center()
                    .items_center()
                    .text_color(c.accent)
                    .text_size(px(12.))
                    .child(bytes(d.node(d.focus).size)),
            );
        } else {
            for p in d.parts.iter().take_while(|p| p.ring == 0) {
                let [x, y, w, h] = p.rect;
                let node = d.get(p.id);
                let name =
                    node.map_or_else(|| "…".into(), |n| n.name.to_string_lossy().into_owned());
                let tip = node
                    .map(|n| format!("{}   {}", name, bytes(n.size)))
                    .unwrap_or_else(|| "…".to_owned());
                let mut cell = div()
                    .id(("tile", p.id))
                    .tooltip(move |window, cx| {
                        component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .absolute()
                    .top(relative(y))
                    .left(relative(x))
                    .w(relative(w))
                    .h(relative(h))
                    .border_1()
                    .border_color(c.bg)
                    .overflow_hidden()
                    .bg(tint(p.color))
                    .text_color(rgb(0xffffff))
                    .when(node.is_some(), |el| {
                        el.cursor_pointer().hover(|el| el.opacity(0.82))
                    });
                if w > 0.13 && h > 0.11 {
                    cell = cell.child(
                        div()
                            .px_2()
                            .pt_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    );
                    if h > 0.21
                        && let Some(n) = node
                    {
                        cell = cell.child(
                            div()
                                .px_2()
                                .truncate()
                                .text_size(px(12.))
                                .child(bytes(n.size)),
                        );
                    }
                }
                view = view.child(cell);
            }
        }
        if sun {
            let mut legend = div()
                .id("legend")
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .flex_none()
                .when(wide, |v| v.h(px(118.)))
                .when(!wide, |v| v.w(relative(0.5)));
            for p in d.parts.iter().take_while(|p| p.ring == 0) {
                let id = p.id;
                if let Some(node) = d.get(id) {
                    legend = legend.child(
                        crate::ui::row()
                            .id(("sector", id))
                            .px_3()
                            .h(px(28.))
                            .flex_none()
                            .hover(move |el| el.bg(c.panel))
                            .cursor_pointer()
                            .child(div().size(px(10.)).rounded_sm().bg(tint(p.color)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(node.name.to_string_lossy().into_owned()),
                            )
                            .child(bytes(node.size))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_node(id, cx))),
                    );
                }
            }
            return div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(wide, |v| v.flex_col())
                .child(view)
                .child(legend)
                .into_any_element();
        }
        view.into_any_element()
    }
}
