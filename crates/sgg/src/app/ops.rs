use std::fs;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::{DialogFooter, DialogHeader, DialogTitle};
use gpui_kit::component::diff::{DiffFile, DiffMode};
use gpui_kit::*;

use super::busy::BusyKind;
use super::dialogs::{open_busy_confirm, open_confirm, BusyConfirmOk, FetchPromptSkip};
use super::i18n::UiText;
use super::prefs::absolute_path;
use super::remote_url::remote_browse_url;
use super::view::{AppView, RemoteForm};

/// Soft cap so the editor rope / display_map stay responsive. Larger files
/// should be opened externally (the Editor already paints only the visible
/// line range; soft_wrap is off on the preview state).
const PREVIEW_MAX_BYTES: usize = 1_048_576;
const PREVIEW_MAX_LINES: usize = 40_000;

fn read_preview_text(rel_path: &str, full: &std::path::Path) -> Result<String, String> {
    let meta = fs::metadata(full).map_err(|err| format!("Failed to read {rel_path}: {err}"))?;
    if meta.len() as usize > PREVIEW_MAX_BYTES {
        return Err(format!(
            "{rel_path} is too large to preview ({} KiB). Open externally.",
            meta.len() / 1024
        ));
    }
    let bytes = fs::read(full).map_err(|err| format!("Failed to read {rel_path}: {err}"))?;
    if bytes.len() > PREVIEW_MAX_BYTES {
        return Err(format!(
            "{rel_path} is too large to preview ({} KiB). Open externally.",
            bytes.len() / 1024
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        format!("{rel_path} is binary and cannot be previewed")
    })?;
    let line_count = text.bytes().filter(|&b| b == b'\n').count().saturating_add(1);
    if line_count > PREVIEW_MAX_LINES {
        return Err(format!(
            "{rel_path} has too many lines ({line_count}). Open externally."
        ));
    }
    Ok(text)
}

#[derive(Clone, Copy)]
pub(super) enum RemoteAction {
    Fetch,
    Pull,
    Push,
}

impl RemoteAction {
    fn title(self, t: UiText) -> &'static str {
        match self {
            Self::Fetch => t.confirm_fetch,
            Self::Pull => t.confirm_pull,
            Self::Push => t.confirm_push,
        }
    }

    fn ok_text(self, t: UiText) -> &'static str {
        match self {
            Self::Fetch => t.fetch,
            Self::Pull => t.pull,
            Self::Push => t.push,
        }
    }

    fn ok_icon(self) -> gpui_kit::assets::IconName {
        match self {
            Self::Fetch => gpui_kit::assets::IconName::CloudDownload,
            Self::Pull => gpui_kit::assets::IconName::ArrowDownToLine,
            Self::Push => gpui_kit::assets::IconName::CloudUpload,
        }
    }

    fn description(self, remote: &str, t: UiText) -> String {
        let template = match self {
            Self::Fetch => t.desc_fetch,
            Self::Pull => t.desc_pull,
            Self::Push => t.desc_push,
        };
        template.replace("{remote}", remote)
    }

    fn busy_kind(self) -> BusyKind {
        match self {
            Self::Fetch => BusyKind::Fetch,
            Self::Pull => BusyKind::Pull,
            Self::Push => BusyKind::Push,
        }
    }
}

impl AppView {
    /// Run work after painting a loading spinner on matching action buttons.
    pub(super) fn run_busy(
        &mut self,
        kind: BusyKind,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(kind);
        self.begin_progress(kind);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            let _ = cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    work(this, window, cx);
                    this.busy = None;
                    // If work never called set_ok_status / set_error, close the Running line.
                    if this
                        .progress_log
                        .last()
                        .is_some_and(|e| e.state == super::progress::ProgressState::Running)
                    {
                        let done = this.status_line.clone();
                        this.finish_progress(this.error.is_none(), done);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    pub(super) fn maybe_prompt_fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ask_fetch_on_open || self.snapshot.is_none() {
            return;
        }
        let root = self.repo_root();
        if self.fetch_prompted_root.as_ref() == Some(&root) {
            return;
        }
        let root_key = crate::app::prefs::display_path(&root);
        if self.fetch_prompt_muted.iter().any(|p| p == &root_key) {
            return;
        }
        // Don't mark prompted until we can actually open; otherwise a stacked
        // dialog would permanently suppress the fetch prompt for this root.
        if window.has_active_dialog(cx) {
            return;
        }
        self.fetch_prompted_root = Some(root.clone());
        self.fetch_dont_ask = false;
        let t = self.t();
        let title = t.confirm_fetch_on_open;
        let desc = t.desc_fetch_on_open.replace("{path}", &root_key);
        let fetch_label = t.fetch;
        let skip_label = t.skip_fetch;
        let dont_ask_label = t.dont_ask_again;
        let view = cx.entity();

        let fetch_ok = BusyConfirmOk::mount(
            cx,
            view.clone(),
            BusyKind::Fetch,
            fetch_label.into(),
            gpui_kit::assets::IconName::CloudDownload,
            Rc::new(|this, _window, cx| {
                this.apply_fetch_prompt_prefs(cx);
                this.fetch_now(cx);
            }),
        );
        let fetch_skip = FetchPromptSkip::mount(cx, view.clone(), skip_label.into());

        window.open_dialog(cx, move |dialog, _, cx| {
            let view_check = view.clone();
            let checked = view.read(cx).fetch_dont_ask;
            dialog
                .child(
                    DialogHeader::new().child(DialogTitle::new().child(title)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .child(
                            div()
                                .text_sm()
                                .text_left()
                                .child(desc.clone()),
                        )
                        .child(
                            Checkbox::new("fetch-dont-ask")
                                .cursor_pointer()
                                .label(dont_ask_label)
                                .checked(checked)
                                .on_click(move |checked, _, cx| {
                                    view_check.update(cx, |this, cx| {
                                        this.set_fetch_dont_ask(*checked, cx);
                                    });
                                }),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(fetch_skip.clone())
                        .child(fetch_ok.clone()),
                )
        });
    }

    pub(super) fn apply_fetch_prompt_prefs(&mut self, cx: &mut Context<Self>) {
        if self.fetch_dont_ask {
            self.mute_current_fetch_prompt(cx);
        }
        self.fetch_dont_ask = false;
        cx.notify();
    }

    pub(super) fn stage_selected(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.selected.iter().cloned().collect();
        if paths.is_empty() {
            self.set_error(self.t().select_files_first.into(), cx);
            return;
        }
        self.begin_index_task(BusyKind::Stage, cx, move |repo| {
            let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
            repo.stage_paths(&refs).map_err(|e| e.to_string())
        });
    }

    pub(super) fn unstage_selected(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.selected.iter().cloned().collect();
        if paths.is_empty() {
            self.set_error(self.t().select_files_first.into(), cx);
            return;
        }
        self.begin_index_task(BusyKind::Unstage, cx, move |repo| {
            let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
            repo.unstage_paths(&refs).map_err(|e| e.to_string())
        });
    }

    pub(super) fn stage_one(&mut self, path: String, _window: &mut Window, cx: &mut Context<Self>) {
        self.begin_index_task(BusyKind::Stage, cx, move |repo| {
            repo.stage_paths(&[path.as_str()])
                .map_err(|e| e.to_string())
        });
    }

    pub(super) fn unstage_one(
        &mut self,
        path: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_index_task(BusyKind::Unstage, cx, move |repo| {
            repo.unstage_paths(&[path.as_str()])
                .map_err(|e| e.to_string())
        });
    }

    pub(super) fn stage_all(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.begin_index_task(BusyKind::StageAll, cx, |repo| {
            repo.stage_all().map_err(|e| e.to_string())
        });
    }

    /// Stage every untracked path currently listed in the snapshot.
    pub(super) fn stage_all_untracked(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.paths_with_kind(sgg_core::ChangeKind::Untracked);
        if paths.is_empty() {
            self.set_error(self.t().select_files_first.into(), cx);
            return;
        }
        self.begin_index_task(BusyKind::StageAll, cx, move |repo| {
            let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
            repo.stage_paths(&refs).map_err(|e| e.to_string())
        });
    }

    fn paths_with_kind(&self, kind: sgg_core::ChangeKind) -> Vec<String> {
        self.snapshot
            .as_ref()
            .map(|s| {
                s.changes
                    .iter()
                    .filter(|c| c.kind == kind)
                    .map(|c| c.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn unstage_all(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.begin_index_task(BusyKind::UnstageAll, cx, |repo| {
            repo.unstage_all().map_err(|e| e.to_string())
        });
    }

    /// Run index work (stage/unstage) off the UI thread.
    ///
    /// Large `git add` batches used to freeze the app because [`Self::run_busy`]
    /// executes on the main thread after the spinner paint.
    fn begin_index_task(
        &mut self,
        kind: BusyKind,
        cx: &mut Context<Self>,
        work: impl FnOnce(&sgg_core::RepoState) -> Result<(), String> + Send + 'static,
    ) {
        let _ = self.begin_network_task(
            kind,
            cx,
            move |root| {
                let repo =
                    sgg_core::RepoState::open_nearest(&root).map_err(|e| e.to_string())?;
                work(&repo)?;
                Ok(String::new())
            },
            |this, _, cx| {
                this.error = None;
                this.reload(cx);
            },
        );
    }

    pub(super) fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.commit_input.read(cx).value().to_string();
        self.run_busy(BusyKind::Commit, window, cx, move |this, window, cx| {
            match this.with_repo(|repo| repo.commit(&message)) {
                Ok(oid) => {
                    this.commit_input.update(cx, |input, cx| {
                        input.set_value("", window, cx);
                    });
                    this.set_ok_status(format!("Committed {}", &oid[..8.min(oid.len())]));
                    this.reload(cx);
                }
                Err(err) => this.set_error(err, cx),
            }
        });
    }

    pub(super) fn confirm_remote_action(
        &mut self,
        action: RemoteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remote = self.selected_remote.clone();
        let t = self.t();
        let title = action.title(t);
        let ok = action.ok_text(t);
        let cancel = t.branch_cancel;
        let description = action.description(&remote, t);
        let view = cx.entity();
        let kind = action.busy_kind();
        open_busy_confirm(
            window,
            cx,
            view,
            kind,
            title,
            description,
            ok,
            cancel,
            action.ok_icon(),
            move |this, _, cx| match action {
                RemoteAction::Fetch => this.fetch_now(cx),
                RemoteAction::Pull => this.pull_now(cx),
                RemoteAction::Push => this.push_now(cx),
            },
        );
    }

    /// Start a git op off the UI thread (network CLI or heavy index work).
    /// Returns false if already busy.
    fn begin_network_task(
        &mut self,
        kind: BusyKind,
        cx: &mut Context<Self>,
        work: impl FnOnce(std::path::PathBuf) -> Result<String, String> + Send + 'static,
        on_ok: impl FnOnce(&mut Self, String, &mut Context<Self>) + 'static,
    ) -> bool {
        if self.busy.is_some() || self.network_task.is_some() {
            return false;
        }
        let root = self.repo_root();
        if root.as_os_str().is_empty() {
            self.set_error(self.t().no_folder_open.into(), cx);
            return false;
        }
        self.busy = Some(kind);
        self.begin_progress(kind);
        cx.notify();
        self.network_task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { work(root) }).await;
            let _ = this.update(cx, |this, cx| {
                this.network_task = None;
                this.busy = None;
                match result {
                    Ok(out) => on_ok(this, out, cx),
                    Err(err) => this.set_error(err.into(), cx),
                }
                if this
                    .progress_log
                    .last()
                    .is_some_and(|e| e.state == super::progress::ProgressState::Running)
                {
                    let done = this.status_line.clone();
                    this.finish_progress(this.error.is_none(), done);
                }
                cx.notify();
            });
        }));
        true
    }

    pub(super) fn push_now(&mut self, cx: &mut Context<Self>) {
        let remote = self.selected_remote.clone();
        let remote_ok = remote.clone();
        let _ = self.begin_network_task(
            BusyKind::Push,
            cx,
            move |root| {
                let repo = sgg_core::RepoState::open_nearest(&root)
                    .map_err(|e| e.to_string())?;
                repo.push(Some(&remote)).map_err(|e| e.to_string())
            },
            move |this, out, cx| {
                let msg = if out.is_empty() {
                    format!("Push completed → {remote_ok}")
                } else {
                    out
                };
                this.set_ok_status(msg);
                this.reload(cx);
            },
        );
    }

    pub(super) fn pull_now(&mut self, cx: &mut Context<Self>) {
        let remote = self.selected_remote.clone();
        let remote_ok = remote.clone();
        let reconcile = self.pull_strategy.git_flag();
        let _ = self.begin_network_task(
            BusyKind::Pull,
            cx,
            move |root| {
                let repo = sgg_core::RepoState::open_nearest(&root)
                    .map_err(|e| e.to_string())?;
                repo.pull(Some(&remote), reconcile)
                    .map_err(|e| e.to_string())
            },
            move |this, out, cx| {
                let msg = if out.is_empty() {
                    format!("Pull completed ← {remote_ok}")
                } else {
                    out
                };
                this.set_ok_status(msg);
                this.reload(cx);
            },
        );
    }

    pub(super) fn fetch_now(&mut self, cx: &mut Context<Self>) {
        let remote = self.selected_remote.clone();
        let remote_ok = remote.clone();
        let _ = self.begin_network_task(
            BusyKind::Fetch,
            cx,
            move |root| {
                let repo = sgg_core::RepoState::open_nearest(&root)
                    .map_err(|e| e.to_string())?;
                repo.fetch(Some(&remote)).map_err(|e| e.to_string())
            },
            move |this, out, cx| {
                let msg = if out.is_empty() {
                    format!("Fetch completed ← {remote_ok}")
                } else {
                    out
                };
                this.set_ok_status(msg);
                this.reload(cx);
            },
        );
    }

    /// After any branch-related mutation: `git fetch` then reload so the branch
    /// list (remotes + ahead/behind) matches the remote. Soft-fails fetch so a
    /// network blip still refreshes local refs. Deferred so `run_busy` can clear
    /// `busy` before the network task starts.
    pub(super) fn refresh_branches_after_op(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.busy.is_some() || this.network_task.is_some() {
                    this.reload(cx);
                    return;
                }
                let remote = this.selected_remote.clone();
                let started = this.begin_network_task(
                    BusyKind::Fetch,
                    cx,
                    move |root| {
                        let repo = sgg_core::RepoState::open_nearest(&root)
                            .map_err(|e| e.to_string())?;
                        // Soft-fail: local branch list must still refresh.
                        let _ = repo.fetch(Some(&remote));
                        Ok(String::new())
                    },
                    move |this, _, cx| {
                        this.reload(cx);
                    },
                );
                if !started {
                    this.reload(cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn confirm_switch_branch(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.repo_operation() != sgg_core::RepoOperation::Clean {
            self.set_error(self.t().desc_op_in_progress.into(), cx);
            return;
        }
        let t = self.t();
        let title = t.confirm_switch_branch;
        let ok = t.branch_confirm;
        let cancel = t.branch_cancel;
        let description = t.desc_switch_branch.replace("{name}", &name);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            false,
            move |_, window, cx| {
                let name = name.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(BusyKind::SwitchBranch, window, cx, move |this, _, cx| {
                        this.switch_branch_now(name, cx);
                    });
                });
                true
            },
        );
    }

    /// Double-click remote row: confirm fetch + local checkout/switch.
    pub(super) fn confirm_checkout_remote_branch(
        &mut self,
        remote_ref: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let local = remote_ref
            .split_once('/')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_else(|| remote_ref.clone());
        let remote = remote_ref
            .split_once('/')
            .map(|(r, _)| r.to_string())
            .unwrap_or_else(|| "origin".into());
        if local.is_empty() || local == "HEAD" {
            self.set_error("Pick a named remote branch (not remote HEAD)".into(), cx);
            return;
        }
        let t = self.t();
        let title = t.confirm_checkout_remote;
        let ok = t.branch_confirm;
        let cancel = t.branch_cancel;
        let description = t
            .desc_checkout_remote
            .replace("{name}", &remote_ref)
            .replace("{local}", &local)
            .replace("{remote}", &remote);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            false,
            move |_, _, cx| {
                let remote_ref = remote_ref.clone();
                view.update(cx, |this, cx| {
                    this.checkout_remote_branch_now(remote_ref, cx);
                });
                true
            },
        );
    }

    pub(super) fn checkout_remote_branch_now(
        &mut self,
        remote_ref: String,
        cx: &mut Context<Self>,
    ) {
        let remote_ref_ok = remote_ref.clone();
        let _ = self.begin_network_task(
            BusyKind::Fetch,
            cx,
            move |root| {
                let repo = sgg_core::RepoState::open_nearest(&root)
                    .map_err(|e| e.to_string())?;
                repo.checkout_remote_branch(&remote_ref)
                    .map_err(|e| e.to_string())
            },
            move |this, local, cx| {
                this.error = None;
                this.set_ok_status(format!("Checked out `{local}` ← {remote_ref_ok}"));
                // checkout_remote_branch already ran `git fetch`; reload list.
                this.reload(cx);
            },
        );
    }

    pub(super) fn confirm_branch_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.branch_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.set_error("branch name is empty".into(), cx);
            return;
        }
        match self.branch_form.clone() {
            super::view::BranchForm::Create => {
                let t = self.t();
                let title = t.confirm_create_branch;
                let ok = t.create_switch;
                let cancel = t.branch_cancel;
                let description = t.desc_create_branch.replace("{name}", &name);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let name = name.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::CreateBranch, window, cx, move |this, window, cx| {
                                this.create_branch_now(&name, window, cx);
                            });
                        });
                        true
                    },
                );
            }
            super::view::BranchForm::Rename { from } => {
                let t = self.t();
                let title = t.confirm_rename_branch;
                let ok = t.branch_confirm;
                let cancel = t.branch_cancel;
                let description = t
                    .desc_rename_branch
                    .replace("{old}", &from)
                    .replace("{new}", &name);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let from = from.clone();
                        let name = name.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::RenameBranch, window, cx, move |this, window, cx| {
                                this.rename_branch_now(&from, &name, window, cx);
                            });
                        });
                        true
                    },
                );
            }
            super::view::BranchForm::Hidden => {}
        }
    }

    pub(super) fn confirm_remote_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.remote_name_input.read(cx).value().trim().to_string();
        let url = self.remote_url_input.read(cx).value().trim().to_string();
        if name.is_empty() || url.is_empty() {
            self.set_error(self.t().remote_name_url_required.into(), cx);
            return;
        }
        match self.remote_form.clone() {
            RemoteForm::Add => {
                let t = self.t();
                let title = t.confirm_add_remote;
                let ok = t.branch_confirm;
                let cancel = t.branch_cancel;
                let description = t
                    .desc_add_remote
                    .replace("{name}", &name)
                    .replace("{url}", &url);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let name = name.clone();
                        let url = url.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::AddRemote, window, cx, move |this, window, cx| {
                                match this.with_repo(|repo| repo.add_remote(&name, &url)) {
                                    Ok(()) => {
                                        this.selected_remote = name.clone();
                                        this.close_remote_form(window, cx);
                                        this.set_ok_status(format!("Added remote {name}"));
                                        this.reload(cx);
                                    }
                                    Err(err) => this.set_error(err, cx),
                                }
                            });
                        });
                        true
                    },
                );
            }
            RemoteForm::Edit { name: old } => {
                let t = self.t();
                let title = t.confirm_edit_remote;
                let ok = t.branch_confirm;
                let cancel = t.branch_cancel;
                let description = t
                    .desc_edit_remote
                    .replace("{old}", &old)
                    .replace("{name}", &name)
                    .replace("{url}", &url);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let old = old.clone();
                        let name = name.clone();
                        let url = url.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::EditRemote, window, cx, move |this, window, cx| {
                                let result = this.with_repo(|repo| {
                                    repo.rename_remote(&old, &name)?;
                                    repo.set_remote_url(&name, &url)?;
                                    Ok(())
                                });
                                match result {
                                    Ok(()) => {
                                        if this.selected_remote == old {
                                            this.selected_remote = name.clone();
                                        }
                                        this.close_remote_form(window, cx);
                                        this.set_ok_status(format!("Updated remote {name}"));
                                        this.reload(cx);
                                    }
                                    Err(err) => this.set_error(err, cx),
                                }
                            });
                        });
                        true
                    },
                );
            }
            RemoteForm::Hidden => {}
        }
    }

    pub(super) fn confirm_delete_remote(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.t();
        let title = t.confirm_delete_remote;
        let ok = t.branch_confirm;
        let cancel = t.branch_cancel;
        let description = t.desc_delete_remote.replace("{name}", &name);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            true,
            move |_, window, cx| {
                let name = name.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(BusyKind::DeleteRemote, window, cx, move |this, _, cx| {
                        match this.with_repo(|repo| repo.remove_remote(&name)) {
                            Ok(()) => {
                                if this.selected_remote == name {
                                    this.selected_remote = "origin".into();
                                }
                                this.set_ok_status(format!("Removed remote {name}"));
                                this.reload(cx);
                            }
                            Err(err) => this.set_error(err, cx),
                        }
                    });
                });
                true
            },
        );
    }

    pub(super) fn open_remote_in_browser(&mut self, url: &str, cx: &mut Context<Self>) {
        match remote_browse_url(url) {
            Some(browse) => {
                cx.open_url(&browse);
                self.set_ok_status(format!("Opened {browse}"));
                cx.notify();
            }
            None => {
                self.set_error(
                    format!("Could not convert remote URL to a browser link: {url}").into(),
                    cx,
                );
            }
        }
    }

    pub(super) fn confirm_delete_branch(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.t();
        let title = t.confirm_delete_branch;
        let ok = t.branch_confirm;
        let cancel = t.branch_cancel;
        let description = t.desc_delete_branch.replace("{name}", &name);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            true,
            move |_, window, cx| {
                let name = name.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(BusyKind::DeleteBranch, window, cx, move |this, _, cx| {
                        this.delete_branch_now(&name, cx);
                    });
                });
                true
            },
        );
    }

    pub(super) fn create_branch_now(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.with_repo(|repo| {
            repo.create_branch(name)?;
            repo.switch_branch(name.trim())?;
            Ok(())
        }) {
            Ok(()) => {
                self.close_branch_form(window, cx);
                self.error = None;
                self.refresh_branches_after_op(cx);
            }
            Err(err) => self.set_error(err, cx),
        }
    }

    pub(super) fn switch_branch_now(&mut self, name: String, cx: &mut Context<Self>) {
        match self.with_repo(|repo| repo.switch_branch(&name)) {
            Ok(()) => {
                self.error = None;
                self.refresh_branches_after_op(cx);
            }
            Err(err) => self.set_error(err, cx),
        }
    }

    pub(super) fn rename_branch_now(
        &mut self,
        old: &str,
        new: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.with_repo(|repo| repo.rename_branch(old, new)) {
            Ok(()) => {
                self.close_branch_form(window, cx);
                self.error = None;
                self.refresh_branches_after_op(cx);
            }
            Err(err) => self.set_error(err, cx),
        }
    }

    pub(super) fn delete_branch_now(&mut self, name: &str, cx: &mut Context<Self>) {
        match self.with_repo(|repo| repo.delete_branch(name)) {
            Ok(()) => {
                self.error = None;
                self.refresh_branches_after_op(cx);
            }
            Err(err) => self.set_error(err, cx),
        }
    }

    /// Close the working repository and show the welcome screen.
    pub(super) fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use super::page::AppPage;
        if !self.has_repo() && self.start_path.is_none() {
            return;
        }
        self.persist_project_ui(cx);
        self.project_ui_applied = None;
        self.start_path = None;
        self.fetch_prompted_root = None;
        self.reload_task = None;
        self.selected.clear();
        self.clear_all_page_previews(window, cx);
        if matches!(
            self.page,
            AppPage::History
                | AppPage::Files
                | AppPage::PullRequests
                | AppPage::Actions
        ) {
            self.set_page(AppPage::Git, window, cx);
        }
        self.reload(cx);
        self.sync_auto_refresh(cx);
        self.sync_window_title(window);
        self.set_ok_status(self.t().close_project);
        cx.notify();
    }

    /// Wipe Git / History / Files preview sessions (project close, repo switch).
    pub(super) fn clear_all_page_previews(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_preview_path = None;
        self.history_file_preview = None;
        self.preview_tabs.clear();
        self.preview_tab_index = 0;
        self.preview_path = None;
        self.clear_shared_preview_buffers(window, cx);
    }

    /// Empty the shared preview editors without touching per-page sessions.
    pub(super) fn clear_shared_preview_buffers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_blame_state();
        self.clear_preview_diff_gutter(cx);
        self.preview_input.update(cx, |input, cx| {
            input.set_line_number(true, window, cx);
            input.set_value("", window, cx);
        });
        self.preview_input_old.update(cx, |input, cx| {
            input.set_line_number(true, window, cx);
            input.set_value("", window, cx);
        });
        self.history_diff.update(cx, |state, cx| {
            state.set_files([], cx);
        });
        self.history_aligned_split = None;
    }

    /// Reload the current page's retained preview into the shared editors.
    pub(super) fn restore_page_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::page::AppPage;

        match self.page {
            AppPage::Git => {
                if let Some(path) = self.git_preview_path.clone() {
                    self.load_git_preview(&path, window, cx);
                } else {
                    self.preview_path = None;
                    self.clear_shared_preview_buffers(window, cx);
                }
            }
            AppPage::History => {
                if self.history_file_preview.is_some() {
                    if let Some(path) = self
                        .history_file_preview
                        .as_ref()
                        .map(|p| p.path.clone())
                    {
                        self.preview_path = Some(path);
                    }
                    self.load_history_file_into_preview(window, cx);
                    self.refresh_inline_blame(cx);
                } else {
                    self.preview_path = None;
                    self.clear_shared_preview_buffers(window, cx);
                }
            }
            AppPage::Files => {
                if self.preview_tabs.is_empty() {
                    self.preview_path = None;
                    self.clear_shared_preview_buffers(window, cx);
                    self.notify_preview(cx);
                    return;
                }
                let idx = self
                    .preview_tab_index
                    .min(self.preview_tabs.len().saturating_sub(1));
                self.preview_tab_index = idx;
                let path = self.preview_tabs[idx].path.clone();
                let content = self.preview_tabs[idx].content.clone();
                self.preview_input.update(cx, |input, cx| {
                    input.set_line_number(true, window, cx);
                    input.set_value(&content, window, cx);
                });
                self.preview_input_old.update(cx, |input, cx| {
                    input.set_line_number(true, window, cx);
                    input.set_value("", window, cx);
                });
                self.history_diff.update(cx, |state, cx| {
                    state.set_files([], cx);
                });
                self.history_aligned_split = None;
                self.preview_path = Some(path);
                self.clear_blame_state();
                self.clear_preview_diff_gutter(cx);
                self.refresh_inline_blame(cx);
                self.refresh_preview_diff_gutter(cx);
            }
            AppPage::PullRequests | AppPage::Actions | AppPage::Settings => {}
        }
        self.notify_preview(cx);
    }

    pub(super) fn open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open folder".into()),
        });

        self.busy = Some(BusyKind::OpenFolder);
        cx.notify();

        cx.spawn_in(window, async move |this, window| {
            let Ok(result) = paths.await else {
                let _ = window.update(|_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = None;
                        cx.notify();
                    });
                });
                return;
            };
            let Ok(Some(selected)) = result else {
                let _ = window.update(|_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = None;
                        cx.notify();
                    });
                });
                return;
            };
            let Some(path) = selected.into_iter().next() else {
                let _ = window.update(|_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.busy = None;
                        cx.notify();
                    });
                });
                return;
            };

            let _ = window.update(|window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.busy = None;
                    this.fetch_prompted_root = None;
                    this.start_path = Some(absolute_path(path));
                    this.sync_window_title(window);
                    this.reload(cx);
                    this.sync_auto_refresh(cx);
                    this.maybe_prompt_fetch(window, cx);
                });
            });
        })
        .detach();
    }

    pub(super) fn confirm_revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.selected.iter().cloned().collect();
        if paths.is_empty() {
            self.set_error(self.t().select_files_first.into(), cx);
            return;
        }
        self.confirm_revert_paths(paths, window, cx);
    }

    /// Confirm discarding / deleting every untracked path in the snapshot.
    pub(super) fn confirm_revert_all_untracked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.paths_with_kind(sgg_core::ChangeKind::Untracked);
        if paths.is_empty() {
            self.set_error(self.t().select_files_first.into(), cx);
            return;
        }
        self.confirm_revert_paths(paths, window, cx);
    }

    pub(super) fn confirm_revert_one(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_revert_paths(vec![path], window, cx);
    }

    fn confirm_revert_paths(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = paths.join(", ");
        let t = self.t();
        let title = t.confirm_revert;
        let ok = t.revert;
        let cancel = t.branch_cancel;
        let description = t.desc_revert.replace("{paths}", &preview);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            true,
            move |_, window, cx| {
                let paths = paths.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(BusyKind::Revert, window, cx, move |this, _, cx| {
                        this.revert_paths_now(&paths, cx);
                    });
                });
                true
            },
        );
    }

    pub(super) fn revert_paths_now(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
        match self.with_repo(|repo| repo.revert_paths(&refs)) {
            Ok(()) => {
                self.error = None;
                if let Some(preview) = &self.preview_path {
                    if paths.iter().any(|p| p == preview) {
                        let path = preview.clone();
                        self.load_preview(&path, cx);
                    }
                }
                self.reload(cx);
            }
            Err(err) => self.set_error(err, cx),
        }
    }

    pub(super) fn open_project_in_editor(&mut self, cx: &mut Context<Self>) {
        self.sync_custom_command_from_input(cx);
        let root = self.repo_root();
        let editor = self.preferred_editor.clone();
        match editor.open_project(&root) {
            Ok(()) => self.set_ok_status(format!("Opened project in {}", editor.label())),
            Err(err) => self.set_error(err.to_string().into(), cx),
        }
        cx.notify();
    }

    pub(super) fn open_path_in_editor(&mut self, rel_path: &str, cx: &mut Context<Self>) {
        self.sync_custom_command_from_input(cx);
        let root = self.repo_root();
        let editor = self.preferred_editor.clone();
        match editor.open_file(&root, rel_path) {
            Ok(()) => self.set_ok_status(format!("Opened {rel_path} in {}", editor.label())),
            Err(err) => self.set_error(err.to_string().into(), cx),
        }
        cx.notify();
    }

    pub(super) fn preview_file(
        &mut self,
        rel_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use super::page::AppPage;
        use super::view::PreviewTab;

        self.ensure_parents_expanded(&rel_path);

        if self.page == AppPage::Files {
            self.stash_active_preview_tab(cx);
            if let Some(idx) = self
                .preview_tabs
                .iter()
                .position(|t| t.path == rel_path)
            {
                self.select_preview_tab(idx, window, cx);
                self.set_ok_status(format!("Preview {rel_path}"));
                return;
            }
            // Open the tab immediately (like Git's optimistic preview_path) so the
            // Files preview pane mounts before the disk read finishes.
            self.preview_tabs.push(PreviewTab {
                path: rel_path.clone(),
                content: String::new(),
            });
            let idx = self.preview_tabs.len() - 1;
            self.preview_tab_index = idx;
            self.preview_path = Some(rel_path.clone());
            self.error = None;
            self.clear_blame_state();
            self.history_aligned_split = None;
            self.preview_input.update(cx, |input, cx| {
                input.set_line_number(true, window, cx);
                input.set_value("", window, cx);
            });
            self.preview_input_old.update(cx, |input, cx| {
                input.set_line_number(true, window, cx);
                input.set_value("", window, cx);
            });
            self.history_diff.update(cx, |state, cx| {
                state.set_files([], cx);
            });
            self.push_nav_entry(self.current_nav_entry());
            self.set_ok_status(format!("Preview {rel_path}"));
            self.configure_preview_host(cx);
            self.notify_preview_layout(cx);

            self.preview_load_gen = self.preview_load_gen.wrapping_add(1);
            let gen = self.preview_load_gen;
            let path = rel_path.clone();
            let full = self.repo_root().join(&path);
            self.preview_load_task = Some(cx.spawn_in(window, async move |this, cx| {
                let path_bg = path.clone();
                let result = cx
                    .background_spawn(async move { read_preview_text(&path_bg, &full) })
                    .await;
                let _ = cx.update(|window, cx| {
                    this.update(cx, |this, cx| {
                        if this.preview_load_gen == gen {
                            this.preview_load_task = None;
                        }
                        // Tab may outlive a superseded load; still fill/close it.
                        if !this.preview_tabs.iter().any(|t| t.path == path) {
                            return;
                        }
                        match result {
                            Ok(content) => {
                                if let Some(tab) =
                                    this.preview_tabs.iter_mut().find(|t| t.path == path)
                                {
                                    tab.content = content.clone();
                                }
                                // Active editor only if this path is still showing.
                                if this.page == AppPage::Files
                                    && this.preview_path.as_deref() == Some(path.as_str())
                                {
                                    this.preview_input.update(cx, |input, cx| {
                                        input.set_line_number(true, window, cx);
                                        input.set_value(&content, window, cx);
                                    });
                                    this.refresh_inline_blame(cx);
                                    this.refresh_preview_diff_gutter(cx);
                                    this.notify_preview(cx);
                                    this.error = None;
                                }
                                cx.notify();
                            }
                            Err(err) => {
                                // Only the latest load owns error UI / tab teardown.
                                if this.preview_load_gen != gen {
                                    return;
                                }
                                if let Some(i) =
                                    this.preview_tabs.iter().position(|t| t.path == path)
                                {
                                    this.close_preview_tab(i, window, cx);
                                }
                                this.set_error(err.into(), cx);
                            }
                        }
                    })
                });
            }));
            return;
        }

        // Git page: single preview pane (no tab strip).
        // Same path in File mode: keep scroll/caret. Diff mode reloads so a
        // re-click after stage/unstage picks up a fresh patch.
        if self.git_preview_path.as_deref() == Some(rel_path.as_str())
            && self.preview_path.as_deref() == Some(rel_path.as_str())
            && self.changes_file_view_mode == super::view::ChangesFileViewMode::File
        {
            return;
        }
        self.load_git_preview(&rel_path, window, cx);
        self.push_nav_entry(self.current_nav_entry());
        self.set_ok_status(format!("Preview {rel_path}"));
        cx.notify();
        self.notify_preview(cx);
        self.notify_changes(cx);
    }

    pub(super) fn set_changes_file_view_mode(
        &mut self,
        mode: super::view::ChangesFileViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changes_file_view_mode == mode {
            return;
        }
        self.changes_file_view_mode = mode;
        if let Some(path) = self.git_preview_path.clone() {
            self.load_git_preview(&path, window, cx);
        }
        self.notify_preview(cx);
        self.notify_changes(cx);
    }

    pub(super) fn set_changes_diff_layout(
        &mut self,
        layout: super::view::HistoryDiffLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changes_file_view_mode != super::view::ChangesFileViewMode::Diff {
            return;
        }
        if self.changes_diff_layout == layout {
            return;
        }
        self.changes_diff_layout = layout;
        if let Some(path) = self.git_preview_path.clone() {
            self.load_git_preview(&path, window, cx);
        }
        self.notify_preview(cx);
    }

    pub(super) fn confirm_delete_path(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.t();
        let title = t.confirm_delete_file;
        let ok = t.delete_file;
        let cancel = t.branch_cancel;
        let description = t.desc_delete_file.replace("{path}", &path);
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            true,
            move |_, window, cx| {
                let path = path.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(BusyKind::FileDelete, window, cx, move |this, _, cx| {
                        this.delete_path_now(&path, cx);
                    });
                });
                true
            },
        );
    }

    pub(super) fn confirm_file_op_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = self.file_op_input.read(cx).value().trim().to_string();
        if value.is_empty() {
            self.set_error("path is empty".into(), cx);
            return;
        }
        match self.file_op_form.clone() {
            super::view::FileOpForm::Rename { from } => {
                let parent = from.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
                let new_path = if parent.is_empty() {
                    value.clone()
                } else {
                    format!("{parent}/{value}")
                };
                let t = self.t();
                let title = t.confirm_rename_file;
                let ok = t.rename_file;
                let cancel = t.branch_cancel;
                let description = t
                    .desc_rename_file
                    .replace("{old}", &from)
                    .replace("{new}", &new_path);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let from = from.clone();
                        let new_path = new_path.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::FileRename, window, cx, move |this, window, cx| {
                                this.rename_path_now(&from, &new_path, window, cx);
                            });
                        });
                        true
                    },
                );
            }
            super::view::FileOpForm::Move { from } => {
                let t = self.t();
                let title = t.confirm_move_file;
                let ok = t.move_file;
                let cancel = t.branch_cancel;
                let description = t
                    .desc_move_file
                    .replace("{old}", &from)
                    .replace("{new}", &value);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let from = from.clone();
                        let value = value.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::FileMove, window, cx, move |this, window, cx| {
                                this.rename_path_now(&from, &value, window, cx);
                            });
                        });
                        true
                    },
                );
            }
            super::view::FileOpForm::NewFile { parent } => {
                if let Err(err) = validate_new_entry_name(&value) {
                    self.set_error(err.into(), cx);
                    return;
                }
                let path = join_parent_name(&parent, &value);
                let t = self.t();
                let title = t.confirm_new_file;
                let ok = t.new_file;
                let cancel = t.branch_cancel;
                let description = t.desc_new_file.replace("{path}", &path);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let path = path.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(BusyKind::FileCreate, window, cx, move |this, window, cx| {
                                this.create_file_now(&path, window, cx);
                            });
                        });
                        true
                    },
                );
            }
            super::view::FileOpForm::NewFolder { parent } => {
                if let Err(err) = validate_new_entry_name(&value) {
                    self.set_error(err.into(), cx);
                    return;
                }
                let path = join_parent_name(&parent, &value);
                let t = self.t();
                let title = t.confirm_new_folder;
                let ok = t.new_folder;
                let cancel = t.branch_cancel;
                let description = t.desc_new_folder.replace("{path}", &path);
                let view = cx.entity();
                open_confirm(
                    window,
                    cx,
                    title,
                    description,
                    ok,
                    cancel,
                    false,
                    move |_, window, cx| {
                        let path = path.clone();
                        view.update(cx, |this, cx| {
                            this.run_busy(
                                BusyKind::FolderCreate,
                                window,
                                cx,
                                move |this, window, cx| {
                                    this.create_folder_now(&path, window, cx);
                                },
                            );
                        });
                        true
                    },
                );
            }
            super::view::FileOpForm::Hidden => {}
        }
    }

    pub(super) fn create_file_now(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let full = self.repo_root().join(path);
        if full.exists() {
            self.set_error(format!("Already exists: {path}").into(), cx);
            return;
        }
        if let Some(parent) = full.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                self.set_error(format!("Failed to create parent: {err}").into(), cx);
                return;
            }
        }
        match fs::write(&full, b"") {
            Ok(()) => {
                self.ensure_parents_expanded(path);
                self.close_file_op_form(window, cx);
                self.set_ok_status(format!("Created file {path}"));
                self.reload(cx);
                self.preview_file(path.to_string(), window, cx);
            }
            Err(err) => self.set_error(format!("Failed to create {path}: {err}").into(), cx),
        }
    }

    pub(super) fn create_folder_now(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let full = self.repo_root().join(path);
        if full.exists() {
            self.set_error(format!("Already exists: {path}").into(), cx);
            return;
        }
        match fs::create_dir_all(&full) {
            Ok(()) => {
                self.ensure_parents_expanded(&format!("{path}/_"));
                self.expanded_dirs.insert(path.to_string());
                self.close_file_op_form(window, cx);
                self.set_ok_status(format!("Created folder {path}"));
                self.reload(cx);
            }
            Err(err) => self.set_error(format!("Failed to create {path}: {err}").into(), cx),
        }
    }

    pub(super) fn rename_path_now(
        &mut self,
        from: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.repo_root();
        let src = root.join(from);
        let dst = root.join(to);
        if let Some(parent) = dst.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                self.set_error(format!("Failed to create parent: {err}").into(), cx);
                return;
            }
        }
        match fs::rename(&src, &dst) {
            Ok(()) => {
                if self.preview_path.as_deref() == Some(from) {
                    self.preview_path = Some(to.to_string());
                }
                if self.git_preview_path.as_deref() == Some(from) {
                    self.git_preview_path = Some(to.to_string());
                }
                for tab in &mut self.preview_tabs {
                    if tab.path == from {
                        tab.path = to.to_string();
                    }
                }
                self.close_file_op_form(window, cx);
                self.set_ok_status(format!("Moved {from} → {to}"));
                self.reload(cx);
            }
            Err(err) => self.set_error(format!("Failed to move {from}: {err}").into(), cx),
        }
    }

    pub(super) fn delete_path_now(&mut self, path: &str, cx: &mut Context<Self>) {
        let full = self.repo_root().join(path);
        let result = if full.is_dir() {
            fs::remove_dir_all(&full)
        } else {
            fs::remove_file(&full)
        };
        match result {
            Ok(()) => {
                self.preview_tabs.retain(|t| t.path != path);
                if self.preview_tab_index >= self.preview_tabs.len()
                    && !self.preview_tabs.is_empty()
                {
                    self.preview_tab_index = self.preview_tabs.len() - 1;
                }
                if self.git_preview_path.as_deref() == Some(path) {
                    self.git_preview_path = None;
                }
                if self.preview_path.as_deref() == Some(path) {
                    if self.page == super::page::AppPage::Files {
                        if let Some(tab) = self.preview_tabs.get(self.preview_tab_index) {
                            self.preview_path = Some(tab.path.clone());
                        } else {
                            self.preview_path = None;
                            self.preview_tab_index = 0;
                        }
                    } else if self.git_preview_path.is_none() {
                        self.preview_path = None;
                    }
                }
                self.set_ok_status(format!("Deleted {path}"));
                self.reload(cx);
            }
            Err(err) => self.set_error(format!("Failed to delete {path}: {err}").into(), cx),
        }
    }

    pub(super) fn ensure_parents_expanded(&mut self, rel_path: &str) {
        let parts: Vec<&str> = rel_path.split('/').collect();
        if parts.len() <= 1 {
            return;
        }
        let mut changed = false;
        let mut prefix = String::new();
        for part in &parts[..parts.len() - 1] {
            if prefix.is_empty() {
                prefix = (*part).to_string();
            } else {
                prefix = format!("{prefix}/{part}");
            }
            changed |= self.expanded_dirs.insert(prefix.clone());
        }
        if changed {
            self.rebuild_files_tree();
        }
    }

    pub(super) fn load_preview(&mut self, rel_path: &str, cx: &mut Context<Self>) {
        let full = self.repo_root().join(rel_path);
        match fs::read(&full) {
            Ok(bytes) => {
                if String::from_utf8(bytes).is_err() {
                    self.set_error(
                        format!("{rel_path} is binary and cannot be previewed").into(),
                        cx,
                    );
                    return;
                }
                self.preview_path = Some(rel_path.to_string());
            }
            Err(err) => {
                self.preview_path = Some(rel_path.to_string());
                self.set_error(format!("Failed to read {rel_path}: {err}").into(), cx);
            }
        }
    }

    pub(super) fn load_preview_into(
        &mut self,
        rel_path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.load_git_preview(rel_path, window, cx);
    }

    /// Load Git Changes preview for `rel_path` (working-tree file or Diff).
    fn load_git_preview(
        &mut self,
        rel_path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview_load_gen = self.preview_load_gen.wrapping_add(1);
        let gen = self.preview_load_gen;
        let path = rel_path.to_string();
        let root = self.repo_root();

        match self.changes_file_view_mode {
            super::view::ChangesFileViewMode::File => {
                self.git_preview_path = Some(path.clone());
                self.preview_path = Some(path.clone());
                self.error = None;
                self.clear_blame_state();
                self.history_aligned_split = None;
                let full = root.join(&path);
                let path_bg = path.clone();
                self.preview_load_task = Some(cx.spawn_in(window, async move |this, cx| {
                    let result = cx
                        .background_spawn(async move { read_preview_text(&path_bg, &full) })
                        .await;
                    let _ = cx.update(|window, cx| {
                        this.update(cx, |this, cx| {
                            this.preview_load_task = None;
                            if this.preview_load_gen != gen {
                                return;
                            }
                            match result {
                                Ok(content) => {
                                    this.preview_input.update(cx, |input, cx| {
                                        input.set_line_number(true, window, cx);
                                        input.set_value(&content, window, cx);
                                    });
                                    this.preview_input_old.update(cx, |input, cx| {
                                        input.set_line_number(true, window, cx);
                                        input.set_value("", window, cx);
                                    });
                                    this.history_diff.update(cx, |state, cx| {
                                        state.set_files([], cx);
                                    });
                                    this.refresh_inline_blame(cx);
                                    this.refresh_preview_diff_gutter(cx);
                                    this.notify_preview(cx);
                                }
                                Err(err) => this.set_error(err.into(), cx),
                            }
                        })
                    });
                }));
                cx.notify();
            }
            super::view::ChangesFileViewMode::Diff => {
                self.git_preview_path = Some(path.clone());
                self.preview_path = Some(path.clone());
                self.load_changes_diff_into_preview(&path, gen, window, cx);
            }
        }
    }

    fn load_changes_diff_into_preview(
        &mut self,
        rel_path: &str,
        gen: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.repo_root();
        let layout = self.changes_diff_layout;
        let path = rel_path.to_string();
        const MAX: usize = 1_048_576;

        self.preview_load_task = Some(cx.spawn_in(window, async move |this, cx| {
            let path_bg = path.clone();
            let root_bg = root.clone();
            let loaded = cx
                .background_spawn(async move {
                    let content = sgg_core::diff_file_at_commit(
                        &root_bg,
                        sgg_core::UNCOMMITTED_OID,
                        &path_bg,
                    )
                    .map_err(|e| e.to_string())?;
                    let truncate = |text: String| -> String {
                        if text.len() > MAX {
                            format!(
                                "{}\n\n… truncated ({} KiB).",
                                &text[..MAX],
                                text.len() / 1024
                            )
                        } else {
                            text
                        }
                    };
                    let patch = if content.len() > MAX {
                        truncate(content.clone())
                    } else {
                        content.clone()
                    };
                    let empty_msg = "(no uncommitted diff for this path)\n";
                    let unified_files = if matches!(
                        layout,
                        super::view::HistoryDiffLayout::Unified
                    ) {
                        Some(if content.trim().is_empty() {
                            vec![DiffFile::unchanged(&path_bg, empty_msg)]
                        } else {
                            match DiffFile::parse(&patch) {
                                Ok(files) if !files.is_empty() => files,
                                Ok(_) => vec![DiffFile::unchanged(&path_bg, empty_msg)],
                                Err(_) => vec![DiffFile::unchanged(&path_bg, &patch)],
                            }
                        })
                    } else {
                        None
                    };
                    let aligned = sgg_core::align_split_from_unified(&patch);
                    let sides = if aligned.is_none() && !content.trim().is_empty() {
                        sgg_core::split_file_at_commit(
                            &root_bg,
                            sgg_core::UNCOMMITTED_OID,
                            &path_bg,
                        )
                        .ok()
                        .map(|(old, new)| (truncate(old), truncate(new)))
                    } else {
                        None
                    };
                    Ok::<_, String>((content, patch, aligned, sides, unified_files))
                })
                .await;

            let _ = cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    this.preview_load_task = None;
                    if this.preview_load_gen != gen {
                        return;
                    }
                    match loaded {
                        Ok((content, patch, aligned, sides, unified_files)) => match layout {
                            super::view::HistoryDiffLayout::Unified => {
                                let files = unified_files.unwrap_or_else(|| {
                                    vec![DiffFile::unchanged(
                                        &path,
                                        "(no uncommitted diff for this path)\n",
                                    )]
                                });
                                this.history_diff.update(cx, |state, cx| {
                                    state.set_context_lines(None, cx);
                                    state.set_files(files, cx);
                                    state.set_mode(DiffMode::Unified, cx);
                                });
                                this.preview_input.update(cx, |input, cx| {
                                    input.set_line_number(true, window, cx);
                                    input.set_value("", window, cx);
                                });
                                this.preview_input_old.update(cx, |input, cx| {
                                    input.set_line_number(true, window, cx);
                                    input.set_value("", window, cx);
                                });
                                this.history_aligned_split = None;
                                this.clear_preview_diff_gutter(cx);
                                this.error = None;
                                this.refresh_inline_blame(cx);
                                this.notify_preview(cx);
                            }
                            super::view::HistoryDiffLayout::Split => {
                                let (old_text, new_text) = if let Some(ref aligned) = aligned {
                                    (aligned.plain_side(true), aligned.plain_side(false))
                                } else if content.trim().is_empty() {
                                    (
                                        "(no uncommitted diff for this path)\n".into(),
                                        "(no uncommitted diff for this path)\n".into(),
                                    )
                                } else if let Some(sides) = sides {
                                    sides
                                } else {
                                    (patch.clone(), patch)
                                };
                                this.history_aligned_split = aligned;
                                this.history_diff.update(cx, |state, cx| {
                                    state.set_files([], cx);
                                });
                                this.preview_input_old.update(cx, |input, cx| {
                                    input.set_line_number(false, window, cx);
                                    input.set_value(&old_text, window, cx);
                                    input.set_scroll_offset(point(px(0.), px(0.)), cx);
                                });
                                this.preview_input.update(cx, |input, cx| {
                                    input.set_line_number(false, window, cx);
                                    input.set_value(&new_text, window, cx);
                                    input.set_scroll_offset(point(px(0.), px(0.)), cx);
                                });
                                this.history_split_scroll_old
                                    .set_offset(point(px(0.), px(0.)));
                                this.history_split_scroll_new
                                    .set_offset(point(px(0.), px(0.)));
                                this.history_split_scroll_shared
                                    .set_offset(point(px(0.), px(0.)));
                                this.error = None;
                                this.refresh_inline_blame(cx);
                                this.refresh_history_diff_decorations(cx);
                                this.notify_preview(cx);
                            }
                        },
                        Err(err) => this.set_error(err.into(), cx),
                    }
                })
            });
        }));
        cx.notify();
    }

    pub(super) fn reload_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_repo() {
            self.clear_history_state();
            cx.notify();
            return;
        }
        self.run_busy(BusyKind::HistoryLoad, window, cx, |this, _, cx| {
            let root = this.repo_root();
            let tips = this.history_log_tips();
            // Empty tips + nothing excluded → no branch list yet; use --all.
            // Empty tips with exclusions → user hid every branch; show nothing.
            let rev = if tips.is_empty() && this.history_graph_excluded.is_empty() {
                sgg_core::HistoryRevSpec::All
            } else {
                sgg_core::HistoryRevSpec::Tips(&tips)
            };
            match sgg_core::list_history(&root, rev) {
                Ok(commits) => {
                    this.history_commits = commits;
                    this.history_head_oid = sgg_core::rev_parse(&root, "HEAD").ok();
                    this.rebuild_history_graph();
                    this.error = None;
                    if let Some(sel) = this.history_selected.clone() {
                        let keep_wip = sgg_core::is_uncommitted_oid(&sel)
                            && this.history_has_uncommitted();
                        let keep_commit = this.history_commits.iter().any(|c| c.full_oid == sel);
                        if keep_wip || keep_commit {
                            match sgg_core::show_commit(&root, &sel) {
                                Ok(detail) => this.history_detail = Some(detail),
                                Err(err) => {
                                    this.history_detail = None;
                                    this.set_error(err.to_string().into(), cx);
                                    return;
                                }
                            }
                        } else {
                            this.history_selected = None;
                            this.history_detail = None;
                        }
                    }
                    this.set_ok_status(this.t().tab_history);
                }
                Err(err) => this.set_error(err.to_string().into(), cx),
            }
        });
    }

    /// Tips for `git log`: single `history_rev`, else visible branches from the snapshot.
    /// Empty means fall back to `--all` in [`Self::reload_history`].
    fn history_log_tips(&self) -> Vec<String> {
        if let Some(rev) = self.history_rev.as_ref() {
            return vec![rev.clone()];
        }
        let Some(snapshot) = self.snapshot.as_ref() else {
            return Vec::new();
        };
        snapshot
            .branches
            .iter()
            .filter(|b| !self.history_graph_excluded.contains(&b.name))
            .map(|b| b.name.clone())
            .collect()
    }

    pub(super) fn set_history_graph_branch_visible(
        &mut self,
        name: String,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Leave single-revision mode when the user customizes the graph filter.
        self.history_rev = None;
        if visible {
            self.history_graph_excluded.remove(&name);
        } else {
            self.history_graph_excluded.insert(name);
        }
        self.reload_history(window, cx);
    }

    /// Show or hide every local/remote branch tip in the History graph.
    pub(super) fn set_all_history_graph_branches_visible(
        &mut self,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_rev = None;
        if visible {
            self.history_graph_excluded.clear();
        } else if let Some(snapshot) = self.snapshot.as_ref() {
            self.history_graph_excluded = snapshot
                .branches
                .iter()
                .map(|b| b.name.clone())
                .collect();
        } else {
            self.history_graph_excluded.clear();
        }
        self.reload_history(window, cx);
    }

    pub(super) fn copy_commit_hash(&mut self, oid: String, cx: &mut Context<Self>) {
        if sgg_core::is_uncommitted_oid(&oid) {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(oid));
        self.set_ok_status(self.t().copy_commit_hash_done);
        cx.notify();
    }

    pub(super) fn select_history_commit(
        &mut self,
        oid: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.history_selected.as_deref() == Some(oid.as_str()) && self.history_detail.is_some()
        {
            return;
        }
        self.history_selected = Some(oid.clone());
        self.run_busy(BusyKind::HistoryLoad, window, cx, move |this, _, cx| {
            let root = this.repo_root();
            match sgg_core::show_commit(&root, &oid) {
                Ok(detail) => {
                    this.history_detail = Some(detail);
                    this.error = None;
                    this.set_ok_status(oid);
                }
                Err(err) => {
                    this.history_detail = None;
                    this.set_error(err.to_string().into(), cx);
                }
            }
        });
    }

    /// Close a History file preview and show the commit detail for `oid`.
    pub(super) fn show_history_commit(
        &mut self,
        oid: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_history_file_preview(window, cx);
        self.select_history_commit(oid, window, cx);
        cx.notify();
    }

    pub(super) fn confirm_reset(
        &mut self,
        oid: String,
        mode: sgg_core::ResetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sgg_core::is_uncommitted_oid(&oid) {
            return;
        }
        let t = self.t();
        let short = oid.chars().take(7).collect::<String>();
        let (title, description, busy, danger) = match mode {
            sgg_core::ResetMode::Soft => (
                t.confirm_reset_soft,
                t.desc_reset_soft.replace("{oid}", &short),
                BusyKind::ResetSoft,
                false,
            ),
            sgg_core::ResetMode::Mixed => (
                t.confirm_reset_mixed,
                t.desc_reset_mixed.replace("{oid}", &short),
                BusyKind::ResetMixed,
                false,
            ),
            sgg_core::ResetMode::Hard => (
                t.confirm_reset_hard,
                t.desc_reset_hard.replace("{oid}", &short),
                BusyKind::ResetHard,
                true,
            ),
        };
        if matches!(mode, sgg_core::ResetMode::Hard)
            && self.repo_operation() != sgg_core::RepoOperation::Clean
        {
            self.set_error(self.t().desc_op_in_progress.into(), cx);
            return;
        }
        let ok = match mode {
            sgg_core::ResetMode::Soft => t.reset_soft,
            sgg_core::ResetMode::Mixed => t.reset_mixed,
            sgg_core::ResetMode::Hard => t.reset_hard,
        };
        let cancel = t.branch_cancel;
        let view = cx.entity();
        open_confirm(
            window,
            cx,
            title,
            description,
            ok,
            cancel,
            danger,
            move |_, window, cx| {
                let oid = oid.clone();
                view.update(cx, |this, cx| {
                    this.run_busy(busy, window, cx, move |this, window, cx| {
                        this.reset_to_now(&oid, mode, window, cx);
                    });
                });
                true
            },
        );
    }

    pub(super) fn reset_to_now(
        &mut self,
        oid: &str,
        mode: sgg_core::ResetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.repo_root();
        match sgg_core::reset_to(&root, oid, mode) {
            Ok(_) => {
                self.error = None;
                let short: String = oid.chars().take(7).collect();
                self.set_ok_status(format!("Reset ({}) to {short}", mode.as_git_arg()));
                self.reload(cx);
                self.reload_history(window, cx);
            }
            Err(err) => self.set_error(err.to_string().into(), cx),
        }
    }

    pub(super) fn open_branch_history(
        &mut self,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_rev = Some(branch);
        self.history_selected = None;
        self.history_detail = None;
        self.close_history_file_preview(window, cx);
        self.set_page(super::page::AppPage::History, window, cx);
        self.reload_history(window, cx);
    }

    pub(super) fn open_history_file(
        &mut self,
        oid: String,
        path: String,
        mode: super::view::HistoryFileViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let diff_layout = self
            .history_file_preview
            .as_ref()
            .map(|p| p.diff_layout)
            .unwrap_or_default();
        self.history_file_preview = Some(super::view::HistoryFilePreview {
            oid: oid.clone(),
            path: path.clone(),
            mode,
            diff_layout,
        });
        // Display path only — do not touch git_preview_path / Files tabs.
        self.preview_path = Some(path);
        self.configure_preview_host(cx);
        // Keep DiffState mode aligned with the layout before the host paints.
        let diff_mode = match (mode, diff_layout) {
            (super::view::HistoryFileViewMode::Diff, super::view::HistoryDiffLayout::Split) => {
                DiffMode::Split
            }
            (super::view::HistoryFileViewMode::Diff, super::view::HistoryDiffLayout::Unified) => {
                DiffMode::Unified
            }
            _ => DiffMode::Unified,
        };
        self.history_diff.update(cx, |state, cx| {
            state.set_mode(diff_mode, cx);
        });
        self.clear_preview_diff_gutter(cx);
        self.load_history_file_into_preview(window, cx);
        self.refresh_inline_blame(cx);
        self.notify_preview_layout(cx);
    }

    pub(super) fn set_history_file_view_mode(
        &mut self,
        mode: super::view::HistoryFileViewMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.history_file_preview.as_mut() else {
            return;
        };
        if preview.mode == mode {
            return;
        }
        preview.mode = mode;
        let diff_layout = preview.diff_layout;
        let diff_mode = match (mode, diff_layout) {
            (super::view::HistoryFileViewMode::Diff, super::view::HistoryDiffLayout::Split) => {
                DiffMode::Split
            }
            _ => DiffMode::Unified,
        };
        self.history_diff.update(cx, |state, cx| {
            state.set_mode(diff_mode, cx);
        });
        self.load_history_file_into_preview(window, cx);
        self.refresh_inline_blame(cx);
        self.notify_preview(cx);
    }

    pub(super) fn set_history_diff_layout(
        &mut self,
        layout: super::view::HistoryDiffLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.history_file_preview.as_mut() else {
            return;
        };
        if preview.mode != super::view::HistoryFileViewMode::Diff {
            return;
        }
        if preview.diff_layout == layout {
            return;
        }
        preview.diff_layout = layout;
        let diff_mode = match layout {
            super::view::HistoryDiffLayout::Split => DiffMode::Split,
            super::view::HistoryDiffLayout::Unified => DiffMode::Unified,
        };
        self.history_diff.update(cx, |state, cx| {
            state.set_mode(diff_mode, cx);
        });
        // Unified uses Diff; Split uses dual Editors — reload content for the layout.
        self.load_history_file_into_preview(window, cx);
        self.refresh_inline_blame(cx);
        self.notify_preview(cx);
    }

    pub(super) fn close_history_file_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.history_file_preview.is_none() {
            return;
        }
        self.history_file_preview = None;
        // Only clear shared editors while History is showing them.
        if self.page == super::page::AppPage::History {
            self.preview_path = None;
            self.clear_shared_preview_buffers(window, cx);
        }
        self.notify_preview_layout(cx);
    }

    fn load_history_file_into_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.history_file_preview.clone() else {
            return;
        };
        let root = self.repo_root();
        const MAX: usize = 1_048_576;
        self.preview_load_gen = self.preview_load_gen.wrapping_add(1);
        let gen = self.preview_load_gen;
        let mode = preview.mode;
        let layout = preview.diff_layout;
        let oid = preview.oid.clone();
        let path = preview.path.clone();

        self.preview_load_task = Some(cx.spawn_in(window, async move |this, cx| {
            enum HistLoaded {
                File(String),
                Unified {
                    files: Vec<DiffFile>,
                },
                Split {
                    old_text: String,
                    new_text: String,
                    aligned: Option<sgg_core::AlignedSplitView>,
                },
            }

            let loaded: Result<HistLoaded, String> = cx
                .background_spawn(async move {
                    let truncate = |text: String| -> String {
                        if text.len() > MAX {
                            format!(
                                "{}\n\n… truncated ({} KiB).",
                                &text[..MAX],
                                text.len() / 1024
                            )
                        } else {
                            text
                        }
                    };
                    match mode {
                        super::view::HistoryFileViewMode::FileAtCommit => {
                            let content = sgg_core::show_file_at_revision(&root, &oid, &path)
                                .map_err(|e| e.to_string())?;
                            Ok(HistLoaded::File(truncate(content)))
                        }
                        super::view::HistoryFileViewMode::Diff => {
                            let content =
                                sgg_core::diff_file_at_commit(&root, &oid, &path)
                                    .map_err(|e| e.to_string())?;
                            let empty_msg = "(no diff for this path in the commit)\n";
                            match layout {
                                super::view::HistoryDiffLayout::Unified => {
                                    let files = if content.trim().is_empty() {
                                        vec![DiffFile::unchanged(path.as_str(), empty_msg)]
                                    } else {
                                        let patch = if content.len() > MAX {
                                            truncate(content)
                                        } else {
                                            content
                                        };
                                        match DiffFile::parse(&patch) {
                                            Ok(files) if !files.is_empty() => files,
                                            Ok(_) => {
                                                vec![DiffFile::unchanged(path.as_str(), empty_msg)]
                                            }
                                            Err(_) => {
                                                vec![DiffFile::unchanged(path.as_str(), &patch)]
                                            }
                                        }
                                    };
                                    Ok(HistLoaded::Unified { files })
                                }
                                super::view::HistoryDiffLayout::Split => {
                                    let patch = if content.len() > MAX {
                                        truncate(content.clone())
                                    } else {
                                        content.clone()
                                    };
                                    let aligned = sgg_core::align_split_from_unified(&patch);
                                    let (old_text, new_text) =
                                        if let Some(ref aligned) = aligned {
                                            (aligned.plain_side(true), aligned.plain_side(false))
                                        } else if content.trim().is_empty() {
                                            (empty_msg.into(), empty_msg.into())
                                        } else {
                                            match sgg_core::split_file_at_commit(
                                                &root, &oid, &path,
                                            ) {
                                                Ok((old, new)) => (truncate(old), truncate(new)),
                                                Err(_) => {
                                                    (truncate(patch.clone()), truncate(patch))
                                                }
                                            }
                                        };
                                    Ok(HistLoaded::Split {
                                        old_text,
                                        new_text,
                                        aligned,
                                    })
                                }
                            }
                        }
                    }
                })
                .await;

            let _ = cx.update(|window, cx| {
                this.update(cx, |this, cx| {
                    this.preview_load_task = None;
                    if this.preview_load_gen != gen {
                        return;
                    }
                    match loaded {
                        Ok(HistLoaded::File(text)) => {
                            this.preview_input.update(cx, |input, cx| {
                                input.set_line_number(true, window, cx);
                                input.set_value(&text, window, cx);
                            });
                            this.preview_input_old.update(cx, |input, cx| {
                                input.set_value("", window, cx);
                            });
                            this.history_diff.update(cx, |state, cx| {
                                state.set_files([], cx);
                            });
                            this.history_aligned_split = None;
                            this.clear_preview_diff_gutter(cx);
                            this.error = None;
                            this.refresh_inline_blame(cx);
                            this.notify_preview(cx);
                            cx.notify();
                        }
                        Ok(HistLoaded::Unified { files }) => {
                            this.history_diff.update(cx, |state, cx| {
                                state.set_context_lines(None, cx);
                                state.set_files(files, cx);
                                state.set_mode(DiffMode::Unified, cx);
                            });
                            this.preview_input.update(cx, |input, cx| {
                                input.set_line_number(true, window, cx);
                                input.set_value("", window, cx);
                            });
                            this.preview_input_old.update(cx, |input, cx| {
                                input.set_line_number(true, window, cx);
                                input.set_value("", window, cx);
                            });
                            this.history_aligned_split = None;
                            this.clear_preview_diff_gutter(cx);
                            this.error = None;
                            this.refresh_inline_blame(cx);
                            this.notify_preview(cx);
                            cx.notify();
                        }
                        Ok(HistLoaded::Split {
                            old_text,
                            new_text,
                            aligned,
                        }) => {
                            this.history_aligned_split = aligned;
                            this.history_diff.update(cx, |state, cx| {
                                state.set_files([], cx);
                            });
                            this.preview_input_old.update(cx, |input, cx| {
                                input.set_line_number(false, window, cx);
                                input.set_value(&old_text, window, cx);
                                input.set_scroll_offset(point(px(0.), px(0.)), cx);
                            });
                            this.preview_input.update(cx, |input, cx| {
                                input.set_line_number(false, window, cx);
                                input.set_value(&new_text, window, cx);
                                input.set_scroll_offset(point(px(0.), px(0.)), cx);
                            });
                            this.history_split_scroll_old
                                .set_offset(point(px(0.), px(0.)));
                            this.history_split_scroll_new
                                .set_offset(point(px(0.), px(0.)));
                            this.history_split_scroll_shared
                                .set_offset(point(px(0.), px(0.)));
                            this.error = None;
                            this.refresh_inline_blame(cx);
                            this.refresh_history_diff_decorations(cx);
                            this.notify_preview(cx);
                            cx.notify();
                        }
                        Err(err) => this.set_error(err.into(), cx),
                    }
                })
            });
        }));
    }

    pub(super) fn save_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == super::page::AppPage::History && self.history_file_preview.is_some() {
            self.set_error("History preview is read-only".into(), cx);
            return;
        }
        if self.page == super::page::AppPage::Git
            && self.changes_file_view_mode == super::view::ChangesFileViewMode::Diff
        {
            self.set_error("Diff preview is read-only".into(), cx);
            return;
        }
        let Some(rel) = self.preview_path.clone() else {
            self.set_error("No file open in preview".into(), cx);
            return;
        };
        let content = self.preview_input.read(cx).value().to_string();
        if let Some(tab) = self.preview_tabs.iter_mut().find(|t| t.path == rel) {
            tab.content = content.clone();
        }
        self.run_busy(BusyKind::SavePreview, window, cx, move |this, _, cx| {
            let full = this.repo_root().join(&rel);
            match fs::write(&full, &content) {
                Ok(()) => {
                    this.set_ok_status(format!("Saved {rel}"));
                    this.reload(cx);
                    this.refresh_preview_diff_gutter(cx);
                }
                Err(err) => this.set_error(format!("Failed to save {rel}: {err}").into(), cx),
            }
        });
    }

    pub(super) fn save_custom_editor_command(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_busy(BusyKind::SaveEditor, window, cx, |this, _, cx| {
            this.persist_prefs(cx);
            this.set_ok_status(this.t().settings_saved);
            cx.notify();
        });
    }

    pub(super) fn open_project_in_editor_busy(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_busy(BusyKind::OpenProject, window, cx, |this, _, cx| {
            this.open_project_in_editor(cx);
        });
    }

    pub(super) fn mute_current_fetch_prompt(&mut self, cx: &mut Context<Self>) {
        let root = self.repo_root();
        let key = crate::app::prefs::display_path(&root);
        if !self.fetch_prompt_muted.iter().any(|p| p == &key) {
            self.fetch_prompt_muted.push(key);
            self.persist_prefs(cx);
            cx.notify();
        }
    }
}

fn join_parent_name(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

fn validate_new_entry_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("name is empty");
    }
    if name.contains('/') || name.contains('\\') {
        return Err("name must not contain path separators");
    }
    if name == "." || name == ".." {
        return Err("invalid name");
    }
    Ok(())
}