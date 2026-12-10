//! The terminal interface's keys, without a terminal: what they change and which requests they
//! name.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rewind_os_engine::cleanup::{self, CategoryReport};
use rewind_os_engine::{Request, Response, Task};
use rewind_os_tui::{App, Effect, Jobs, Purpose, View};
use std::path::PathBuf;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn press(app: &mut App, keys: &[KeyCode]) -> Vec<Effect> {
    let jobs = Jobs::default();
    keys.iter().flat_map(|&k| app.key(key(k), &jobs)).collect()
}

fn runs(effects: &[Effect], purpose: Purpose) -> Option<&Request> {
    effects.iter().find_map(|e| match e {
        Effect::Run(p, request) if *p == purpose => Some(request),
        _ => None,
    })
}

/// Two categories with junk, the second needing rights the app does not have.
fn analysis() -> Vec<CategoryReport> {
    cleanup::categories()
        .iter()
        .take(2)
        .enumerate()
        .map(|(i, c)| CategoryReport {
            category: *c,
            files: 10,
            bytes: 1_000_000 * (2 - i as u64),
            present: true,
            blocked: i == 1,
            note: None,
        })
        .collect()
}

fn cleanup_view() -> App {
    let mut app = App::new(PathBuf::from("."));
    let opened = press(&mut app, &[KeyCode::Char('3')]);
    assert!(runs(&opened, Purpose::Analyze).is_some());
    app.cleanup.selected.clear();
    let mut reports = analysis();
    reports
        .iter_mut()
        .for_each(|r| r.category.selected_by_default = false);
    app.finished(Purpose::Analyze, Ok(Response::CleanupAnalysis(reports)));
    app
}

#[test]
fn cleaning_always_asks_first_and_cleans_only_what_was_picked() {
    let mut app = cleanup_view();
    // Nothing picked: nothing to confirm.
    assert!(press(&mut app, &[KeyCode::Enter]).is_empty());
    assert!(!app.cleanup.confirming);
    // Picked, then Enter: the question, no request yet; "n" closes it with none.
    assert!(press(&mut app, &[KeyCode::Char(' '), KeyCode::Enter]).is_empty());
    assert!(app.cleanup.confirming);
    assert!(press(&mut app, &[KeyCode::Char('n')]).is_empty());
    assert!(!app.cleanup.confirming);
    // Asked again and answered "y": the picked category, and only it.
    let effects = press(&mut app, &[KeyCode::Enter, KeyCode::Char('y')]);
    let picked = app
        .cleanup
        .reports
        .as_ref()
        .and_then(|r| r.first())
        .map(|r| r.category.id);
    match runs(&effects, Purpose::Clean) {
        Some(Request::CleanupRun { categories }) => {
            assert_eq!(categories.len(), 1);
            assert_eq!(categories.first().map(String::as_str), picked);
        }
        other => panic!("expected a cleanup, got {other:?}"),
    }
}

#[test]
fn a_category_without_the_rights_to_clean_it_cannot_be_picked() {
    let mut app = cleanup_view();
    press(&mut app, &[KeyCode::Down, KeyCode::Char(' ')]);
    assert!(app.cleanup.selected.is_empty());
    press(
        &mut app,
        &[KeyCode::Char('a'), KeyCode::Enter, KeyCode::Char('y')],
    );
    let blocked = app
        .cleanup
        .reports
        .as_ref()
        .and_then(|r| r.iter().find(|r| r.blocked));
    assert!(blocked.is_some_and(|b| !app.cleanup.selected.contains(b.category.id)));
}

#[test]
fn folders_open_largest_first_and_back_leaves_the_cursor_on_the_folder_left() -> std::io::Result<()>
{
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))?;
    for (folder, size) in [("small", 10), ("large", 5_000), ("middle", 500)] {
        std::fs::create_dir_all(dir.path().join(folder).join("inner"))?;
        std::fs::write(
            dir.path().join(folder).join("inner").join("f"),
            vec![0; size],
        )?;
    }
    let tree =
        rewind_os_engine::scan::scan(dir.path(), &Task::new()).map_err(std::io::Error::other)?;
    let mut app = App::new(dir.path().to_path_buf());
    press(&mut app, &[KeyCode::Char('2')]);
    app.finished(Purpose::Scan, Ok(Response::Scan(std::sync::Arc::new(tree))));
    let name = |app: &App, id| {
        app.scan
            .tree
            .as_ref()
            .and_then(|t| t.node(id))
            .map(|n| n.name.to_string())
    };
    let first = app.scan.rows().first().copied();
    assert_eq!(
        first.and_then(|id| name(&app, id)).as_deref(),
        Some("large")
    );
    // Into the second folder, then back: the cursor is on it again.
    press(&mut app, &[KeyCode::Down, KeyCode::Enter]);
    assert_eq!(name(&app, app.scan.current).as_deref(), Some("middle"));
    press(&mut app, &[KeyCode::Backspace]);
    assert_eq!(app.scan.cursor, 1);
    Ok(())
}

#[test]
fn typing_a_folder_never_runs_the_keys_it_contains() {
    let mut app = App::new(PathBuf::from("/"));
    press(&mut app, &[KeyCode::Char('2'), KeyCode::Char('e')]);
    let effects = press(
        &mut app,
        &[KeyCode::Char('q'), KeyCode::Char('3'), KeyCode::Enter],
    );
    assert!(!app.quit);
    assert_eq!(app.view, View::Scan);
    match runs(&effects, Purpose::Scan) {
        Some(Request::DiskScan { root }) => assert!(root.ends_with("q3")),
        other => panic!("expected a scan, got {other:?}"),
    }
}

#[test]
fn a_view_opens_by_the_start_of_its_name_and_an_unknown_name_changes_nothing() {
    let mut app = App::new(PathBuf::from("."));
    let typed: Vec<KeyCode> = ":dis\n"
        .chars()
        .map(|c| {
            if c == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(c)
            }
        })
        .collect();
    press(&mut app, &typed);
    assert_eq!(app.view, View::Scan);
    let typed: Vec<KeyCode> = ":nope\n"
        .chars()
        .map(|c| {
            if c == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(c)
            }
        })
        .collect();
    assert!(press(&mut app, &typed).is_empty());
    assert_eq!(app.view, View::Scan);
}

fn entry(name: &str, enabled: bool, essential: bool) -> rewind_os_engine::startup::StartupEntry {
    rewind_os_engine::startup::StartupEntry {
        id: format!("xdg|{name}"),
        name: name.to_owned(),
        command: format!("/usr/bin/{name}"),
        source: rewind_os_engine::startup::Source::UserAutostart,
        enabled,
        needs_admin: false,
        essential,
        when: None,
    }
}

fn startup_view(entries: Vec<rewind_os_engine::startup::StartupEntry>) -> App {
    let mut app = App::new(PathBuf::from("."));
    let opened = press(&mut app, &[KeyCode::Char('4')]);
    assert!(runs(&opened, Purpose::Startup).is_some());
    let report = rewind_os_engine::startup::Report {
        entries,
        not_shown: Vec::new(),
    };
    app.finished(Purpose::Startup, Ok(Response::Startup(report)));
    app
}

#[test]
fn space_turns_an_entry_the_other_way_and_never_turns_off_an_essential_one() {
    let mut app = startup_view(vec![
        entry("keyring", true, true),
        entry("updater", false, false),
    ]);
    assert!(press(&mut app, &[KeyCode::Char(' ')]).is_empty());
    assert!(app.startup.note.as_ref().is_some_and(|(_, error)| *error));
    let effects = press(&mut app, &[KeyCode::Down, KeyCode::Char(' ')]);
    match runs(&effects, Purpose::StartupSet) {
        Some(Request::StartupSet { id, enabled }) => {
            assert!(id.ends_with("updater"));
            assert!(*enabled);
        }
        other => panic!("expected a change, got {other:?}"),
    }
}

#[test]
fn the_filter_takes_the_keys_it_is_typed_with() {
    let mut app = startup_view(vec![
        entry("alpha", true, false),
        entry("quick", true, false),
    ]);
    let effects = press(
        &mut app,
        &[KeyCode::Char('/'), KeyCode::Char('q'), KeyCode::Char(' ')],
    );
    assert!(effects.is_empty());
    assert!(!app.quit);
    press(&mut app, &[KeyCode::Backspace, KeyCode::Enter]);
    let shown: Vec<&str> = app
        .startup
        .shown()
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(shown, ["quick"]);
}

#[test]
fn uninstalling_asks_first_and_names_the_program_under_the_cursor() {
    let program = |name: &str| rewind_os_engine::programs::InstalledProgram {
        key: format!("apt|{name}"),
        name: name.to_owned(),
        publisher: None,
        version: None,
        install_location: None,
        display_icon: None,
        uninstall_command: None,
        estimated_bytes: None,
        installed_on: None,
        scope: rewind_os_engine::programs::Scope::Machine,
        manager: Some("APT"),
        last_used: None,
        measured_bytes: None,
    };
    let mut app = App::new(PathBuf::from("."));
    press(&mut app, &[KeyCode::Char('5')]);
    app.finished(
        Purpose::Programs,
        Ok(Response::Programs(vec![program("curl"), program("vim")])),
    );
    let available = rewind_os_engine::tool("programs.uninstall").is_some_and(|t| t.available());
    assert!(press(&mut app, &[KeyCode::Down, KeyCode::Char('u')]).is_empty());
    if !available {
        assert!(app.programs.confirming.is_none());
        return;
    }
    assert!(press(&mut app, &[KeyCode::Char('n')]).is_empty());
    let effects = press(&mut app, &[KeyCode::Char('u'), KeyCode::Char('y')]);
    match runs(&effects, Purpose::Uninstall) {
        Some(Request::ProgramUninstall { key }) => assert_eq!(key, "apt|vim"),
        other => panic!("expected an uninstall, got {other:?}"),
    }
}

fn duplicate_set(
    name: &str,
    n: usize,
    similar: bool,
) -> rewind_os_engine::duplicates::DuplicateSet {
    use rewind_os_engine::duplicates::{Copy, DuplicateSet};
    DuplicateSet {
        bytes: 1_000,
        copies: (0..n)
            .map(|i| Copy {
                path: PathBuf::from(format!("/d/{name}{i}")),
                modified: None,
                bytes: 1_000,
                pixels: None,
            })
            .collect(),
        similar,
    }
}

fn duplicates_view_with(sets: Vec<rewind_os_engine::duplicates::DuplicateSet>) -> App {
    use rewind_os_engine::duplicates::DuplicateReport;
    let mut app = App::new(PathBuf::from("/d"));
    press(&mut app, &[KeyCode::Char('6')]);
    let report = DuplicateReport {
        root: PathBuf::from("/d"),
        min_bytes: 1,
        similar_photos: sets.iter().any(|s| s.similar),
        sets,
        files_seen: 5,
        unreadable: 0,
        cloud_skipped: 0,
        program_folders_skipped: 0,
        cancelled: false,
        photos_unreadable: 0,
    };
    app.finished(Purpose::Duplicates, Ok(Response::Duplicates(report)));
    app
}

fn duplicates_view() -> App {
    duplicates_view_with(vec![
        duplicate_set("a", 2, false),
        duplicate_set("b", 3, false),
    ])
}

#[test]
fn picking_all_but_the_oldest_never_picks_a_similar_photo() {
    let mut app = duplicates_view_with(vec![
        duplicate_set("a", 2, false),
        duplicate_set("photo", 3, true),
    ]);
    press(&mut app, &[KeyCode::Char('a')]);
    assert!(app.duplicates.selected.contains(&PathBuf::from("/d/a1")));
    assert!(
        app.duplicates
            .selected
            .iter()
            .all(|p| !p.to_string_lossy().contains("photo"))
    );
}

#[test]
fn the_last_copy_of_a_file_can_never_be_picked() {
    let mut app = duplicates_view();
    // Both copies of "a": the second is refused.
    press(
        &mut app,
        &[KeyCode::Char(' '), KeyCode::Down, KeyCode::Char(' ')],
    );
    assert_eq!(app.duplicates.selected.len(), 1);
    // All but the oldest, then cleaning: every set keeps its oldest copy.
    let effects = press(
        &mut app,
        &[KeyCode::Char('a'), KeyCode::Enter, KeyCode::Char('y')],
    );
    match runs(&effects, Purpose::DuplicatesTrash) {
        Some(Request::FilesTrash { paths }) => {
            assert_eq!(paths.len(), 3);
            assert!(!paths.iter().any(|p| p.ends_with("a0") || p.ends_with("b0")));
        }
        other => panic!("expected the copies to move, got {other:?}"),
    }
}

#[test]
fn a_file_left_with_one_copy_leaves_the_list() {
    let mut app = duplicates_view();
    let moved = vec![rewind_os_engine::TrashResult {
        path: PathBuf::from("/d/a1"),
        bytes: 1_000,
        error: None,
    }];
    app.finished(Purpose::DuplicatesTrash, Ok(Response::Trashed(moved)));
    let left = app.duplicates.remaining();
    assert_eq!(left.len(), 1);
    assert!(left.iter().all(|s| s.copies.len() == 3));
}

#[test]
fn leftovers_and_build_folders_remove_only_what_was_picked_after_asking() {
    use rewind_os_engine::leftovers::{Confidence, Leftover, Location};
    let leftover = |name: &str, confidence| Leftover {
        path: PathBuf::from(format!("/home/me/.config/{name}")),
        location: Location::UserConfig,
        bytes: 10,
        files: 1,
        last_change: None,
        confidence,
    };
    let mut app = App::new(PathBuf::from("/home/me"));
    let opened = press(&mut app, &[KeyCode::Char('7')]);
    assert!(runs(&opened, Purpose::Leftovers).is_some());
    app.finished(
        Purpose::Leftovers,
        Ok(Response::Leftovers(vec![
            leftover("old", Confidence::High),
            leftover("recent", Confidence::Low),
        ])),
    );
    // "Likely unused" only, then the picked one after the question.
    press(&mut app, &[KeyCode::Char('c'), KeyCode::Char('c')]);
    assert_eq!(app.leftovers.shown().len(), 1);
    assert!(press(&mut app, &[KeyCode::Char(' '), KeyCode::Enter]).is_empty());
    let effects = press(&mut app, &[KeyCode::Char('y')]);
    match runs(&effects, Purpose::LeftoversTrash) {
        Some(Request::FilesTrash { paths }) => {
            assert_eq!(paths, &[PathBuf::from("/home/me/.config/old")]);
        }
        other => panic!("expected the folder to move, got {other:?}"),
    }

    use rewind_os_engine::projects::{BuildFolder, Kind, Report};
    let folder = |name: &str| BuildFolder {
        path: PathBuf::from(format!("/home/me/{name}/node_modules")),
        project: PathBuf::from(format!("/home/me/{name}")),
        kind: Kind::NodeModules,
        risk: Kind::NodeModules.risk(),
        bytes: 100,
        files: 3,
        last_used: None,
    };
    press(&mut app, &[KeyCode::Char('8')]);
    app.finished(
        Purpose::BuildFolders,
        Ok(Response::BuildFolders(Report {
            root: PathBuf::from("/home/me"),
            folders: vec![folder("site"), folder("app")],
            unreadable: 0,
            cancelled: false,
        })),
    );
    let effects = press(
        &mut app,
        &[
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Enter,
            KeyCode::Char('n'),
        ],
    );
    assert!(effects.is_empty());
    let effects = press(&mut app, &[KeyCode::Enter, KeyCode::Char('y')]);
    match runs(&effects, Purpose::BuildClean) {
        Some(Request::DevClean { paths }) => {
            assert_eq!(paths, &[PathBuf::from("/home/me/app/node_modules")]);
        }
        other => panic!("expected a deletion, got {other:?}"),
    }
}

#[test]
fn closing_a_program_asks_first_and_never_offers_one_that_is_refused() {
    use rewind_os_engine::processes::{Program, Report};
    let program = |name: &str, refusal| Program {
        name: name.to_owned(),
        exe: None,
        pids: vec![10, 11],
        cpu: 1.0,
        memory: 1_000,
        refusal,
        startup: None,
    };
    let mut app = App::new(PathBuf::from("."));
    let opened = press(&mut app, &[KeyCode::Char('9')]);
    assert!(runs(&opened, Purpose::Processes).is_some());
    app.finished(
        Purpose::Processes,
        Ok(Response::Processes(Report {
            programs: vec![
                program("init", Some(rewind_os_engine::safety::THIS_APP)),
                program("editor", None),
            ],
            cpu: 2.0,
            memory_used: 1,
            memory_total: 2,
            processes: 3,
        })),
    );
    assert!(press(&mut app, &[KeyCode::Char('x')]).is_empty());
    assert!(app.processes.confirming.is_none());
    assert!(
        press(
            &mut app,
            &[KeyCode::Down, KeyCode::Char('F'), KeyCode::Char('n')]
        )
        .is_empty()
    );
    let effects = press(&mut app, &[KeyCode::Char('x'), KeyCode::Char('y')]);
    match runs(&effects, Purpose::Close) {
        Some(Request::ProcessesClose { name, pids, force }) => {
            assert_eq!(name, "editor");
            assert_eq!(pids, &[10, 11]);
            assert!(!force);
        }
        other => panic!("expected a close, got {other:?}"),
    }
}

#[test]
fn a_maintenance_action_that_changes_the_system_asks_first_and_needs_its_rights() {
    let mut app = App::new(PathBuf::from("."));
    press(&mut app, &[KeyCode::Char('0')]);
    assert_eq!(app.view, View::Maintenance);
    let actions = app.maintenance.actions();
    let Some(index) = actions.iter().position(|a| a.question().is_some()) else {
        return; // No maintenance tools on this system.
    };
    let to_it: Vec<KeyCode> = std::iter::repeat_n(KeyCode::Down, index).collect();
    press(&mut app, &to_it);
    // Without the rights it needs: nothing runs and nothing is asked.
    app.maintenance.elevated = false;
    let needs_admin = rewind_os_engine::tool(actions[index].request().id())
        .is_some_and(|t| t.admin == rewind_os_engine::AdminNeed::Yes);
    if needs_admin {
        assert!(press(&mut app, &[KeyCode::Enter]).is_empty());
        assert!(app.maintenance.confirming.is_none());
    }
    app.maintenance.elevated = true;
    assert!(press(&mut app, &[KeyCode::Enter]).is_empty());
    assert!(app.maintenance.confirming.is_some());
    assert!(press(&mut app, &[KeyCode::Char('n')]).is_empty());
    let effects = press(&mut app, &[KeyCode::Enter, KeyCode::Char('y')]);
    assert!(runs(&effects, Purpose::Maintenance).is_some());
}

fn click(column: u16, row: u16) -> ratatui::crossterm::event::MouseEvent {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// Draws the app as a 110 × 32 terminal would show it, and returns its lines as cells.
fn draw(app: &App, jobs: &Jobs) -> std::io::Result<Vec<Vec<String>>> {
    let backend = ratatui::backend::TestBackend::new(110, 32);
    let mut terminal = ratatui::Terminal::new(backend).map_err(std::io::Error::other)?;
    terminal
        .draw(|frame| app.draw(frame, jobs))
        .map_err(std::io::Error::other)?;
    let buffer = terminal.backend().buffer();
    Ok((0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect()
        })
        .collect())
}

/// The line and column where `text` starts on the screen.
fn find(lines: &[Vec<String>], text: &str) -> Option<(u16, u16)> {
    lines.iter().enumerate().find_map(|(y, cells)| {
        let line: String = cells.concat();
        let byte = line.find(text)?;
        let column = line.get(..byte)?.chars().count();
        Some((u16::try_from(column).ok()?, u16::try_from(y).ok()?))
    })
}

#[test]
fn a_click_on_a_tab_opens_its_view_and_one_on_a_row_moves_the_cursor_there() {
    let mut app = startup_view(vec![
        entry("alpha", true, false),
        entry("beta", true, false),
        entry("gamma", true, false),
    ]);
    let jobs = Jobs::default();
    let lines = draw(&app, &jobs).unwrap();
    // The row that shows "gamma", and the tab whose key is 9.
    let (column, gamma) = find(&lines, "gamma").unwrap();
    app.mouse(click(column, gamma), &jobs);
    assert_eq!(app.startup.cursor, 2);
    // Outside the list, a click changes nothing.
    app.mouse(click(column, 31), &jobs);
    assert_eq!(app.startup.cursor, 2);
    let (tab, top) = find(&lines, " 9 ").unwrap();
    assert_eq!(top, 0);
    let effects = app.mouse(click(tab + 1, 0), &jobs);
    assert_eq!(app.view, View::Processes);
    assert!(runs(&effects, Purpose::Processes).is_some());
}

#[test]
fn measuring_again_keeps_the_cursor_on_the_same_program() {
    use rewind_os_engine::processes::{Program, Report};
    let program = |name: &str, cpu: f32| Program {
        name: name.to_owned(),
        exe: None,
        pids: vec![1],
        cpu,
        memory: 1,
        refusal: None,
        startup: None,
    };
    let report = |programs| Report {
        programs,
        cpu: 1.0,
        memory_used: 1,
        memory_total: 2,
        processes: 2,
    };
    let mut app = App::new(PathBuf::from("."));
    press(&mut app, &[KeyCode::Char('9')]);
    app.finished(
        Purpose::Processes,
        Ok(Response::Processes(report(vec![
            program("editor", 5.0),
            program("browser", 1.0),
        ]))),
    );
    press(&mut app, &[KeyCode::Down]);
    // The browser is now the heaviest: the cursor follows it to the top.
    app.finished(
        Purpose::Processes,
        Ok(Response::Processes(report(vec![
            program("browser", 9.0),
            program("editor", 1.0),
        ]))),
    );
    let selected = app
        .processes
        .shown()
        .get(app.processes.cursor)
        .map(|p| p.name.clone());
    assert_eq!(selected.as_deref(), Some("browser"));
}

#[test]
fn a_power_plan_is_switched_only_to_another_plan_and_only_where_the_system_has_plans() {
    use rewind_os_engine::power::{Kind, Plan, Report};
    let mut app = App::new(PathBuf::from("."));
    let mut typed = vec![KeyCode::Char(':')];
    typed.extend("speed".chars().map(KeyCode::Char));
    typed.push(KeyCode::Enter);
    let opened = press(&mut app, &typed);
    let has_plans = rewind_os_engine::tool("power.list").is_some_and(|t| t.available());
    assert_eq!(app.view == View::Speed, has_plans);
    if !has_plans {
        return;
    }
    assert!(runs(&opened, Purpose::Power).is_some());
    let plan = |id: &str, kind, active| Plan {
        id: id.to_owned(),
        name: id.to_owned(),
        kind,
        active,
        degraded: None,
    };
    let report = Report {
        plans: vec![
            plan("saver", Kind::Saver, false),
            plan("balanced", Kind::Balanced, true),
        ],
        mode_plugged_in: None,
        mode_on_battery: None,
    };
    app.finished(Purpose::Power, Ok(Response::Power(report)));
    // The cursor starts on the plan in use, and choosing it again changes nothing.
    assert!(runs(&press(&mut app, &[KeyCode::Enter]), Purpose::PowerSet).is_none());
    let effects = press(&mut app, &[KeyCode::Up, KeyCode::Enter]);
    match runs(&effects, Purpose::PowerSet) {
        Some(Request::PowerSet { id }) => assert_eq!(id, "saver"),
        other => panic!("expected a switch, got {other:?}"),
    }
}

#[test]
fn the_scheduled_cleanup_goes_round_off_weekly_four_weeks_and_off_again() {
    use rewind_os_engine::schedule::{Frequency, Status};
    let mut app = cleanup_view();
    // Until the system says how it stands, the key changes nothing.
    assert!(
        runs(
            &press(&mut app, &[KeyCode::Char('s')]),
            Purpose::ScheduleSet
        )
        .is_none()
    );
    for (now, next) in [
        (None, Some(Frequency::Weekly)),
        (Some(Frequency::Weekly), Some(Frequency::FourWeeks)),
        (Some(Frequency::FourWeeks), None),
    ] {
        let status = Status {
            frequency: now,
            categories: Vec::new(),
            runs: Vec::new(),
        };
        app.finished(Purpose::Schedule, Ok(Response::Schedule(status)));
        let effects = press(&mut app, &[KeyCode::Char('s')]);
        match runs(&effects, Purpose::ScheduleSet) {
            Some(Request::ScheduleSet { frequency }) => assert_eq!(*frequency, next),
            other => panic!("expected a change, got {other:?}"),
        }
    }
}

fn lighten_view() -> rewind_os_tui::lighten::State {
    use rewind_os_engine::apps::StoreApp;
    use rewind_os_engine::tweaks::{CATALOG, State, TweakStatus};
    let mut view = rewind_os_tui::lighten::State::default();
    // Every setting at Windows' default; those needing rights cannot be changed in this run.
    let tweaks = CATALOG
        .iter()
        .map(|t| TweakStatus {
            tweak: *t,
            state: State::Default,
            needs_admin: t.needs_admin(),
        })
        .collect();
    view.finished(Purpose::Tweaks, Ok(Response::Tweaks(tweaks)));
    let app = |id: &str, recommended| StoreApp {
        id: id.to_owned(),
        name: "App",
        version: "1".to_owned(),
        recommended,
    };
    view.finished(
        Purpose::Apps,
        Ok(Response::Apps(vec![
            app("Bing.News", true),
            app("Calculator", false),
        ])),
    );
    view
}

#[test]
fn the_recommended_settings_are_applied_after_asking_one_at_a_time_and_only_those_allowed() {
    let mut view = lighten_view();
    let jobs = Jobs::default();
    let pending: Vec<String> = view
        .pending()
        .iter()
        .map(|s| s.tweak.id.to_owned())
        .collect();
    assert!(!pending.is_empty());
    assert!(view.pending().iter().all(|s| !s.needs_admin));
    assert!(view.key(key(KeyCode::Char('a')), &jobs).is_empty());
    assert!(view.asking.is_some());
    let mut applied = Vec::new();
    let mut effects = view.key(key(KeyCode::Char('y')), &jobs);
    // Each answer starts the next change, never two at once.
    while let Some(Request::TweakSet { id, applied: on }) = runs(&effects, Purpose::TweakSet) {
        assert!(*on);
        assert_eq!(effects.len(), 1);
        applied.push(id.clone());
        effects = view.finished(Purpose::TweakSet, Ok(Response::Done("Setting applied")));
    }
    assert_eq!(applied, pending);
    assert!(runs(&effects, Purpose::Tweaks).is_some());
}

#[test]
fn store_apps_are_removed_only_when_picked_and_after_asking() {
    let mut view = lighten_view();
    let jobs = Jobs::default();
    // Nothing picked: removing only says so.
    assert!(view.key(key(KeyCode::Char('x')), &jobs).is_empty());
    assert!(view.asking.is_none());
    assert!(view.key(key(KeyCode::Char('s')), &jobs).is_empty());
    assert!(view.key(key(KeyCode::Char('x')), &jobs).is_empty());
    assert!(view.key(key(KeyCode::Char('n')), &jobs).is_empty());
    assert!(view.key(key(KeyCode::Char('x')), &jobs).is_empty());
    let effects = view.key(key(KeyCode::Char('y')), &jobs);
    match runs(&effects, Purpose::AppsRemove) {
        Some(Request::AppsRemove { ids }) => assert_eq!(ids, &["Bing.News".to_owned()]),
        other => panic!("expected a removal, got {other:?}"),
    }
}

#[test]
fn a_virtual_disk_is_compacted_only_as_administrator_with_docker_closed_and_after_asking() {
    use rewind_os_engine::vdisks::{Owner, Report, VirtualDisk};
    let jobs = Jobs::default();
    let report = |docker_running| Report {
        disks: vec![VirtualDisk {
            name: "Ubuntu".to_owned(),
            owner: Owner::Wsl,
            path: PathBuf::from("ext4.vhdx"),
            bytes: 10,
            used_inside: Some(4),
            running: true,
        }],
        docker_running,
    };
    for (elevated, docker_running) in [(false, false), (true, true)] {
        let mut view = rewind_os_tui::vdisks::State::default();
        view.elevated = elevated;
        view.finished(
            Purpose::Vdisks,
            Ok(Response::VirtualDisks(report(docker_running))),
        );
        assert!(view.key(key(KeyCode::Char('c')), &jobs).is_empty());
        assert!(view.asking.is_none());
        assert!(view.note.as_ref().is_some_and(|(_, error)| *error));
    }
    let mut view = rewind_os_tui::vdisks::State::default();
    view.elevated = true;
    view.finished(Purpose::Vdisks, Ok(Response::VirtualDisks(report(false))));
    assert!(view.key(key(KeyCode::Char('c')), &jobs).is_empty());
    assert!(view.key(key(KeyCode::Char('n')), &jobs).is_empty());
    assert!(view.asking.is_none());
    assert!(view.key(key(KeyCode::Char('c')), &jobs).is_empty());
    let effects = view.key(key(KeyCode::Char('y')), &jobs);
    match runs(&effects, Purpose::Compact) {
        Some(Request::VdiskCompact { path }) => assert_eq!(path, &PathBuf::from("ext4.vhdx")),
        other => panic!("expected compacting, got {other:?}"),
    }
}

#[test]
fn a_kept_folder_leaves_the_list_and_the_kept_list_offers_it_again() {
    use rewind_os_engine::leftovers::{Confidence, Leftover, Location};
    let item = |path: &str| Leftover {
        path: PathBuf::from(path),
        location: Location::UserConfig,
        bytes: 10,
        files: 1,
        last_change: None,
        confidence: Confidence::High,
    };
    let mut app = App::new(PathBuf::from("."));
    app.leftovers.finished(
        Purpose::Leftovers,
        Ok(Response::Leftovers(vec![
            item("/a/portable"),
            item("/a/old"),
        ])),
    );
    let jobs = Jobs::default();
    let effects = app.leftovers.key(key(KeyCode::Char('i')), &jobs);
    match runs(&effects, Purpose::Keep) {
        Some(Request::LeftoversKeep { path }) => assert_eq!(path, &PathBuf::from("/a/portable")),
        other => panic!("expected keeping, got {other:?}"),
    }
    // The cursor moved before the answer came: the kept folder still is the one that goes.
    app.leftovers.key(key(KeyCode::Down), &jobs);
    app.leftovers.finished(
        Purpose::Keep,
        Ok(Response::Done("Kept; it is not offered again")),
    );
    let left: Vec<PathBuf> = app
        .leftovers
        .found
        .iter()
        .flatten()
        .map(|l| l.path.clone())
        .collect();
    assert_eq!(left, [PathBuf::from("/a/old")]);

    let kept = vec![rewind_os_engine::kept::Kept {
        path: PathBuf::from("/a/portable"),
        at: chrono::Utc::now(),
    }];
    app.leftovers
        .finished(Purpose::Keep, Ok(Response::Kept(kept)));
    let effects = app.leftovers.key(key(KeyCode::Enter), &jobs);
    match runs(&effects, Purpose::Keep) {
        Some(Request::LeftoversUnkeep { path }) => assert_eq!(path, &PathBuf::from("/a/portable")),
        other => panic!("expected offering again, got {other:?}"),
    }
}

#[test]
fn an_update_is_installed_only_after_asking_and_only_where_the_copy_can_take_it() {
    use rewind_os_engine::update::{Release, Status, Way};
    let status = |way| Status {
        current: "1.0.0",
        latest: Some(Release {
            version: "2.0.0".to_owned(),
            url: String::new(),
            published: None,
        }),
        newer: true,
        checked: None,
        auto: true,
        way,
        manual: None,
    };
    let shift_u = || KeyEvent::new(KeyCode::Char('U'), KeyModifiers::SHIFT);
    let jobs = Jobs::default();

    // A copy that cannot update itself only shows the notice.
    let mut app = App::new(PathBuf::from("."));
    app.finished(
        Purpose::UpdateCheck,
        Ok(Response::Update(status(Way::Manual))),
    );
    assert!(app.key(shift_u(), &jobs).is_empty());

    let mut app = App::new(PathBuf::from("."));
    app.finished(
        Purpose::UpdateCheck,
        Ok(Response::Update(status(Way::Portable))),
    );
    assert!(app.key(shift_u(), &jobs).is_empty());
    assert!(press(&mut app, &[KeyCode::Char('n')]).is_empty());
    assert!(app.key(shift_u(), &jobs).is_empty());
    let effects = press(&mut app, &[KeyCode::Char('y')]);
    match runs(&effects, Purpose::UpdateInstall) {
        // The terminal interface never starts itself again; it says so.
        Some(Request::UpdateInstall { restart }) => assert!(!restart),
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn uninstalling_a_game_asks_first_and_names_the_one_under_the_cursor() {
    use rewind_os_engine::games::Game;
    let game = |id: u32, name: &str, bytes: u64, played: Option<i64>| Game {
        id: id.to_string(),
        name: name.to_owned(),
        folder: PathBuf::from("/games").join(name),
        bytes,
        last_played: played.and_then(|s| chrono::DateTime::from_timestamp(s, 0)),
        store: rewind_os_engine::games::Store::Steam,
        uninstaller: None,
    };
    let mut app = App::new(PathBuf::from("."));
    let mut keys = vec![KeyCode::Char(':')];
    keys.extend("games".chars().map(KeyCode::Char));
    keys.push(KeyCode::Enter);
    let opened = press(&mut app, &keys);
    assert!(runs(&opened, Purpose::Games).is_some());
    app.finished(
        Purpose::Games,
        Ok(Response::Games(vec![
            game(1, "Big", 9_000, Some(1_800_000_000)),
            game(2, "Old", 1_000, Some(1_500_000_000)),
            game(3, "Unknown", 500, None),
        ])),
    );
    // Least recently played first: the old one, then the one without a record last.
    press(&mut app, &[KeyCode::Char('s')]);
    let names: Vec<&str> = app.games.shown().iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Old", "Big", "Unknown"]);
    // Saying no runs nothing; yes asks the launcher about the game under the cursor.
    assert!(press(&mut app, &[KeyCode::Char('u'), KeyCode::Char('n')]).is_empty());
    let effects = press(&mut app, &[KeyCode::Char('u'), KeyCode::Char('y')]);
    assert!(matches!(
        runs(&effects, Purpose::GameUninstall),
        Some(Request::GameUninstall { id }) if id == "2"
    ));
}

#[test]
fn removing_a_model_asks_first_and_names_the_one_under_the_cursor() {
    use rewind_os_engine::models::{Model, Report, Source};
    let model = |name: &str, bytes: u64| Model {
        id: format!("ollama:{name}"),
        name: name.to_owned(),
        source: Source::Ollama,
        bytes,
        frees: bytes,
        downloaded: None,
    };
    let mut app = App::new(PathBuf::from("."));
    let mut keys = vec![KeyCode::Char(':')];
    keys.extend("models".chars().map(KeyCode::Char));
    keys.push(KeyCode::Enter);
    assert!(runs(&press(&mut app, &keys), Purpose::Models).is_some());
    app.finished(
        Purpose::Models,
        Ok(Response::Models(Report {
            models: vec![
                model("llama3.1:8b", 9_000),
                model("qwen2.5-coder:7b", 4_000),
            ],
            bytes: 13_000,
        })),
    );
    assert!(
        press(
            &mut app,
            &[KeyCode::Down, KeyCode::Char('d'), KeyCode::Char('n')]
        )
        .is_empty()
    );
    let effects = press(&mut app, &[KeyCode::Char('d'), KeyCode::Char('y')]);
    assert!(matches!(
        runs(&effects, Purpose::ModelRemove),
        Some(Request::ModelRemove { id }) if id == "ollama:qwen2.5-coder:7b"
    ));
}
