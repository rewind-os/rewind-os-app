use crate::app::{Page, Shared};
use crate::charts;
use crate::jobs::{self, Job};
use crate::theme;
use crate::widgets::{self, Choice, card, page_header};
use egui::RichText;
use rewind_os_engine::format::{bytes, count};
use rewind_os_engine::leftovers::{Confidence, Leftover, RegistryLeftover};
use rewind_os_engine::{Request, Response};
use rewind_os_i18n::{tr, trf};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Default)]
pub struct State {
    find: Option<Job>,
    registry_job: Option<Job>,
    trash: Option<Job>,
    found: Option<Vec<Leftover>>,
    registry: Option<Vec<RegistryLeftover>>,
    selected: HashSet<PathBuf>,
    moved: HashSet<PathBuf>,
    min_confidence: Option<Confidence>,
    confirming: bool,
    /// The folders the person kept, which the search leaves out; read when the page opens.
    kept: Option<Vec<rewind_os_engine::kept::Kept>>,
    /// Keeping a folder, or offering one again, asked for this frame; done at the next.
    keep_pending: Option<Request>,
}

fn confidence_label(c: Confidence) -> &'static str {
    match c {
        Confidence::High => "Likely unused",
        Confidence::Medium => "Possibly unused",
        Confidence::Low => "Recently used",
    }
}

impl State {
    pub fn busy(&self) -> bool {
        self.find.is_some() || self.trash.is_some() || self.registry_job.is_some()
    }

    fn search(&mut self, ctx: &egui::Context, shared: &Shared) {
        self.find = Some(Job::start(ctx, &shared.engine, Request::LeftoversFind));
        if rewind_os_engine::tool("leftovers.registry").is_some_and(|t| t.available()) {
            self.registry_job = Some(Job::start(ctx, &shared.engine, Request::RegistryLeftovers));
        }
    }

    fn poll(&mut self, ctx: &egui::Context, shared: &mut Shared) {
        match jobs::finished(&mut self.find, ctx) {
            Some(Ok(Response::Leftovers(found))) => {
                shared.info(trf(
                    "Search finished: {n} leftover folders found.",
                    &[("n", &count(found.len() as u64))],
                ));
                self.selected.clear();
                self.moved.clear();
                self.found = Some(found);
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.registry_job, ctx) {
            Some(Ok(Response::RegistryLeftovers(keys))) => self.registry = Some(keys),
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
        match jobs::finished(&mut self.trash, ctx) {
            Some(Ok(Response::Trashed(results))) => {
                let mut moved = 0;
                let mut failed = Vec::new();
                for r in results {
                    match r.error {
                        None => {
                            moved += r.bytes;
                            self.selected.remove(&r.path);
                            self.moved.insert(r.path);
                        }
                        Some(err) => failed.push(format!(
                            "{}: {}",
                            r.path.display(),
                            crate::widgets::reason(&err)
                        )),
                    }
                }
                let text = trf(
                    "Moved {size} to the recycle bin. Space is freed when the recycle bin is emptied.",
                    &[("size", &bytes(moved))],
                );
                if failed.is_empty() {
                    shared.info(text);
                } else {
                    shared.error(format!("{text} {}", failed.join("; ")));
                }
            }
            Some(Ok(_)) => {}
            Some(Err(err)) => shared.error(err),
            None => {}
        }
    }

    /// Keeps a folder out of the search, or offers it again, and updates the list at once.
    fn keep_request(&mut self, shared: &mut Shared, request: Request) {
        let (kept, path) = match &request {
            Request::LeftoversKeep { path } => (true, path.clone()),
            Request::LeftoversUnkeep { path } => (false, path.clone()),
            _ => return,
        };
        match shared.engine.run(request, &rewind_os_engine::Task::new()) {
            Ok(_) => {
                if kept {
                    if let Some(found) = &mut self.found {
                        found.retain(|l| l.path != path);
                    }
                    self.selected.remove(&path);
                    shared.info(trf(
                        "{path} is kept and not offered again.",
                        &[("path", &path.display().to_string())],
                    ));
                } else {
                    shared.info(tr("It is offered again from the next search."));
                }
                self.kept = None;
            }
            Err(err) => shared.error(crate::widgets::error_text(&err)),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, shared: &mut Shared) {
        if let Some(request) = self.keep_pending.take() {
            self.keep_request(shared, request);
        }
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        if std::mem::take(&mut shared.leftovers_request) && !self.busy() {
            self.min_confidence = Some(Confidence::High);
            self.search(&ctx, shared);
        }
        self.poll(&ctx, shared);
        page_header(
            ui,
            tr("Program leftovers"),
            if rewind_os_engine::Os::current() == rewind_os_engine::Os::Windows {
                tr(
                    "Folders in Program Files, ProgramData and AppData that no installed program, service, running program or startup entry refers to.",
                )
            } else if rewind_os_engine::Os::current() == rewind_os_engine::Os::MacOs {
                tr(
                    "Folders in ~/Library/Application Support and ~/Library/Containers that no app, Homebrew package or running program refers to.",
                )
            } else {
                tr(
                    "Folders in ~/.config and ~/.local/share that no installed package, app, program on your PATH or running program refers to.",
                )
            },
        );
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(if rewind_os_engine::Os::current() == rewind_os_engine::Os::Windows {
                    tr(
                        "This is an estimate. Portable programs and games installed outside Windows' list can show up here. Check each folder before moving it; everything goes to the recycle bin so you can restore it.",
                    )
                } else {
                    tr(
                        "This is an estimate. Tools you run without installing them (npx, AppImages, scripts) can show up here. Check each folder before moving it; everything goes to the trash so you can restore it.",
                    )
                })
                .color(t.warn),
            );
        });
        ui.add_space(t.gap);

        let busy = self.find.is_some() || self.trash.is_some();
        let visible: Vec<Leftover> = self
            .found
            .iter()
            .flatten()
            .filter(|l| self.min_confidence.is_none_or(|m| l.confidence >= m))
            .cloned()
            .collect();
        let selected_bytes: u64 = visible
            .iter()
            .filter(|l| self.selected.contains(&l.path))
            .map(|l| l.bytes)
            .sum();
        ui.horizontal_wrapped(|ui| {
            let label = if self.found.is_some() {
                tr("Search again")
            } else {
                tr("Search")
            };
            if widgets::primary_button(ui, label, !busy).clicked() {
                self.search(&ctx, shared);
            }
            egui::ComboBox::from_id_salt("leftover_filter")
                .selected_text(match self.min_confidence {
                    None => tr("Show all"),
                    Some(c) => tr(confidence_label(c)),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.min_confidence, None, tr("Show all"));
                    ui.selectable_value(
                        &mut self.min_confidence,
                        Some(Confidence::Medium),
                        tr("Possibly unused"),
                    );
                    ui.selectable_value(
                        &mut self.min_confidence,
                        Some(Confidence::High),
                        tr("Likely unused"),
                    );
                });
            let label = trf(
                "Move {size} to recycle bin",
                &[("size", &bytes(selected_bytes))],
            );
            if widgets::danger_button(ui, &label, !busy && !self.selected.is_empty()).clicked() {
                self.confirming = true;
            }
            if ui.button(tr("Installed programs")).clicked() {
                shared.goto = Some(Page::Programs);
            }
        });
        ui.add_space(t.gap);
        for job in [&self.find, &self.trash].into_iter().flatten() {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::job_progress(ui, job, false);
            });
            ui.add_space(t.gap);
        }
        self.registry_section(ui);
        let Some(found) = &self.found else { return };
        if found.is_empty() {
            ui.label(tr("No leftover folders found."));
            return;
        }
        let total: u64 = visible.iter().map(|l| l.bytes).sum();
        let largest = visible.iter().max_by_key(|l| l.bytes);
        let files: u64 = visible.iter().map(|l| l.files).sum();
        charts::grid(ui, 3, 180.0, |ui, i| match i {
            0 => charts::stat_tile(
                ui,
                tr("Leftover folders"),
                &count(visible.len() as u64),
                &trf("{n} files", &[("n", &count(files))]),
                None,
            ),
            1 => charts::stat_tile(ui, tr("Total size"), &bytes(total), "", None),
            _ => charts::stat_tile(
                ui,
                tr("Largest folder"),
                &largest.map(|l| bytes(l.bytes)).unwrap_or_default(),
                &largest
                    .map(|l| l.path.display().to_string())
                    .unwrap_or_default(),
                None,
            ),
        });
        ui.add_space(t.gap * 0.75);
        if self.kept.is_none() {
            self.kept = match shared
                .engine
                .run(Request::LeftoversKept, &rewind_os_engine::Task::new())
            {
                Ok(Response::Kept(list)) => Some(list),
                _ => Some(Vec::new()),
            };
        }
        let mut show_again = None;
        if let Some(kept) = self.kept.as_ref().filter(|k| !k.is_empty()) {
            egui::CollapsingHeader::new(trf(
                "Kept folders ({n})",
                &[("n", &kept.len().to_string())],
            ))
            .id_salt("kept_folders")
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr(
                        "You told Rewind OS to keep these; the search does not offer them.",
                    ))
                    .small()
                    .color(t.text_muted),
                );
                for k in kept {
                    ui.horizontal(|ui| {
                        if ui.small_button(tr("Offer again")).clicked() {
                            show_again = Some(k.path.clone());
                        }
                        ui.label(RichText::new(k.path.display().to_string()).small());
                    });
                }
            });
            ui.add_space(t.gap * 0.5);
        }
        if let Some(path) = show_again {
            self.keep_pending = Some(Request::LeftoversUnkeep { path });
            ui.ctx().request_repaint();
        }
        let mut keep_now = None;
        let row_height = 54.0;
        egui::ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show_rows(ui, row_height, visible.len(), |ui, range| {
                for (index, item) in visible
                    .iter()
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                {
                    let gone = self.moved.contains(&item.path);
                    widgets::list_row(ui, index, row_height, |ui| {
                        let mut checked = self.selected.contains(&item.path);
                        let refusal = rewind_os_engine::safety::removal_refusal(&item.path);
                        let response = ui.add_enabled(
                            !gone && refusal.is_none(),
                            egui::Checkbox::without_text(&mut checked),
                        );
                        let response = match refusal {
                            Some(why) => response.on_disabled_hover_text(tr(why)),
                            None => response,
                        };
                        if response.changed() {
                            if checked {
                                self.selected.insert(item.path.clone());
                            } else {
                                self.selected.remove(&item.path);
                            }
                        }
                        ui.add_sized(
                            [80.0, 20.0],
                            egui::Label::new(
                                RichText::new(bytes(item.bytes))
                                    .strong()
                                    .family(crate::theme::bold()),
                            ),
                        );
                        let color = match item.confidence {
                            Confidence::High => t.ok,
                            Confidence::Medium => t.warn,
                            Confidence::Low => t.text_muted,
                        };
                        ui.allocate_ui(egui::vec2(130.0, 20.0), |ui| {
                            widgets::badge(ui, tr(confidence_label(item.confidence)), color);
                        });
                        ui.vertical(|ui| {
                            let mut name = RichText::new(item.path.display().to_string());
                            if gone {
                                name = name.strikethrough().color(t.text_muted);
                            }
                            ui.add(egui::Label::new(name).truncate());
                            ui.label(
                                RichText::new(trf(
                                    "{location} · {n} files · last change {date}",
                                    &[
                                        ("location", tr(item.location.label())),
                                        ("n", &count(item.files)),
                                        ("date", &widgets::date(item.last_change)),
                                    ],
                                ))
                                .small()
                                .color(t.text_muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(tr("Open")).clicked() {
                                shared.reveal(item.path.clone());
                            }
                            if !gone
                                && ui
                                    .button(tr("Keep"))
                                    .on_hover_text(tr(
                                        "Not a leftover: never offer it again. You can offer it again from Kept folders.",
                                    ))
                                    .clicked()
                            {
                                keep_now = Some(item.path.clone());
                            }
                        });
                    });
                }
            });
        if let Some(path) = keep_now {
            self.keep_pending = Some(Request::LeftoversKeep { path });
            ui.ctx().request_repaint();
        }

        if self.confirming {
            let paths: Vec<PathBuf> = visible
                .iter()
                .filter(|l| self.selected.contains(&l.path))
                .map(|l| l.path.clone())
                .collect();
            let body = trf(
                "{n} items ({size}) will be moved to the recycle bin. You can restore them from there.",
                &[
                    ("n", &paths.len().to_string()),
                    ("size", &bytes(selected_bytes)),
                ],
            );
            match widgets::confirm(
                &ctx,
                "confirm_leftovers",
                tr("Move to the recycle bin?"),
                &body,
                tr("Move to recycle bin"),
            ) {
                Choice::Open => {}
                Choice::Cancelled => self.confirming = false,
                Choice::Confirmed => {
                    self.confirming = false;
                    self.trash = Some(Job::start(
                        &ctx,
                        &shared.engine,
                        Request::FilesTrash { paths },
                    ));
                }
            }
        }
    }

    /// Registry keys of removed programs: a report, never removed by the app.
    fn registry_section(&self, ui: &mut egui::Ui) {
        let Some(keys) = &self.registry else { return };
        if keys.is_empty() {
            return;
        }
        let t = theme::current(ui.ctx());
        egui::CollapsingHeader::new(trf(
            "Registry keys of removed programs ({n})",
            &[("n", &keys.len().to_string())],
        ))
        .id_salt("registry_leftovers")
        .show(ui, |ui| {
            ui.label(
                RichText::new(tr(
                    "Report only: Rewind OS never removes registry keys. Export a key in Registry Editor before removing it by hand.",
                ))
                .small()
                .color(t.text_muted),
            );
            egui::ScrollArea::vertical()
                .id_salt("registry_leftovers_list")
                .max_height(180.0)
                .show(ui, |ui| {
                    for (index, key) in keys.iter().enumerate() {
                        widgets::list_row(ui, index, 30.0, |ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if widgets::row_button(ui, tr("Copy"), true)
                                    .on_hover_text(tr("Copy the key's path"))
                                    .clicked()
                                {
                                    ui.ctx().copy_text(key.key.clone());
                                }
                                ui.with_layout(
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(RichText::new(&key.key).small())
                                                .truncate(),
                                        );
                                    },
                                );
                            });
                        });
                    }
                });
        });
        ui.add_space(t.gap);
    }
}
