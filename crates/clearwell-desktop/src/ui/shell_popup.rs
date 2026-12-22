//! Native menus belong to a single path. Late replies can fill this session's
//! cache, but never reopen a branch the pointer already left.
use super::{
    context::{Command, Entry},
    *,
};
use crate::space_shell::{self, APPS, Job, ROOT, Reply, Request};
use std::{collections::HashSet, os::windows::ffi::OsStrExt, sync::Arc};

pub(super) struct Shell {
    session: Arc<()>,
    host: crossbeam_channel::Sender<Job>,
    cache: HashMap<i32, Vec<Entry>>,
    waiting: HashSet<i32>,
    error: Option<&'static str>,
}
impl Drop for Shell {
    fn drop(&mut self) {
        let _ = self.host.send(Job::Close(1));
    }
}
impl Shell {
    pub fn start(path: &Path, cx: &mut Context<Desktop>) -> Self {
        let (tx, rx) = async_channel::unbounded();
        let host = space_shell::prewarm(move |_, token, reply| {
            let _ = tx.try_send((token, reply));
        });
        let session = Arc::new(());
        let identity = session.clone();
        cx.spawn(async move |weak, cx| {
            while let Ok((token, reply)) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        if token == space_shell::INVOKED {
                            this.status = t(if matches!(reply, Reply::Done) {
                                "menu.refresh"
                            } else {
                                "menu.invoke_failed"
                            });
                            cx.notify();
                            return;
                        }
                        let Some(popup) = &mut this.popup else { return };
                        let Some(shell) = &mut popup.shell else {
                            return;
                        };
                        if !Arc::ptr_eq(&identity, &shell.session) {
                            return;
                        }
                        shell.waiting.remove(&token);
                        match reply {
                            Reply::Menu(items) => {
                                shell
                                    .cache
                                    .insert(token, items.into_iter().map(native).collect());
                            }
                            _ => {
                                shell.error = Some(match reply {
                                    Reply::Blocked => "space.open_blocked",
                                    Reply::Timeout => "menu.timeout",
                                    _ => "menu.shell_failed",
                                })
                            }
                        }
                        if let Some(visible) = popup.panes.last().and_then(|p| p.source)
                            && (visible == token || shell.error.is_some())
                        {
                            let rows = shell.rows(visible);
                            popup.panes.pop();
                            popup.push(rows, Some(visible));
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let _ = host.send(Job::Request(
            1,
            Request::Query(path.as_os_str().encode_wide().collect()),
        ));
        Self {
            session,
            host,
            cache: HashMap::new(),
            waiting: HashSet::from([ROOT]),
            error: None,
        }
    }
    pub fn invoke(&self, token: i32) {
        let _ = self.host.send(Job::Request(1, Request::Invoke(token)));
    }
    pub fn rows(&mut self, token: i32) -> Vec<Entry> {
        let notice = |key| Entry::new(Command::Notice, key, "", "");
        let mut rows = if let Some(error) = self.error {
            vec![notice(error)]
        } else if let Some(rows) = self.cache.get(&token) {
            rows.clone()
        } else {
            if token != ROOT && self.waiting.insert(token) {
                let _ = self.host.send(Job::Request(1, Request::Expand(token)));
            }
            return vec![notice("menu.loading")];
        };
        if token == APPS
            && !rows.iter().any(|e| {
                let name = e
                    .label
                    .split('(')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches(['…', '.', ' ']);
                name.eq_ignore_ascii_case(t("menu.choose_app").trim_end_matches(['…', '.', ' ']))
            })
        {
            let mut choose = Entry::new(
                Command::Run("space.open_with"),
                "menu.choose_app",
                "choose-app",
                "",
            );
            choose.divider = !rows.is_empty();
            choose.enabled = self.error != Some("space.open_blocked");
            rows.push(choose)
        }
        if rows.is_empty() {
            rows.push(notice("menu.no_commands"))
        }
        rows
    }
}
fn native(item: space_shell::Item) -> Entry {
    let send = item.stock == "send" && item.label.is_empty() && item.branch;
    Entry {
        action: if item.branch {
            Command::Branch(item.token)
        } else {
            Command::Native(item.token)
        },
        access: if send {
            "n".into()
        } else {
            item.access.to_lowercase()
        },
        label: if send {
            format!("{}(N)", t("menu.send"))
        } else {
            item.label
        },
        symbol: item.stock,
        enabled: item.enabled,
        divider: item.divider,
        hint: item.shortcut,
        checked: item.checked,
        image: crate::media::render(16, 16, item.icon),
    }
}
