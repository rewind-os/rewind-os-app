use rewind_os_engine::cleanup::{self, CategoryReport};
use rewind_os_engine::recommend::{Action, DriveFact, Facts, Level, VirtualDiskFacts, rules};
use std::path::PathBuf;

const GB: u64 = 1024 * 1024 * 1024;

fn report(id: &str, bytes: u64) -> CategoryReport {
    let category = cleanup::LINUX
        .iter()
        .find(|c| c.id == id)
        .copied()
        .unwrap_or(cleanup::LINUX[0]);
    CategoryReport {
        category,
        files: 1,
        bytes,
        present: true,
        blocked: false,
        note: None,
    }
}

fn drive(total_gb: u64, free_gb: u64) -> DriveFact {
    DriveFact {
        mount: PathBuf::from("/"),
        total: total_gb * GB,
        available: free_gb * GB,
        removable: false,
        full_in_days: None,
    }
}

#[test]
fn a_healthy_computer_gets_no_advice() {
    let facts = Facts {
        drives: vec![drive(500, 300)],
        startup_enabled: Some(3),
        ..Facts::default()
    };
    assert!(rules(&facts).is_empty());
}

#[test]
fn a_full_drive_comes_first_and_points_at_the_analyzer() {
    let facts = Facts {
        drives: vec![drive(500, 8)],
        cleanup: vec![report("linux.thumbnails", 2 * GB)],
        startup_enabled: Some(20),
        ..Facts::default()
    };
    let advice = rules(&facts);
    assert!(advice.len() >= 3);
    assert_eq!(advice[0].level, Level::Important);
    assert!(matches!(advice[0].action, Action::Analyze { .. }));
    assert!(advice.windows(2).all(|w| w[0].level <= w[1].level));
}

#[test]
fn junk_advice_cleans_only_the_safe_categories_it_measured() {
    let facts = Facts {
        drives: vec![drive(500, 300)],
        cleanup: vec![
            report("linux.thumbnails", GB),
            report("developer.package_caches", GB),
            report("browsers.chrome", 0),
        ],
        ..Facts::default()
    };
    let advice = rules(&facts);
    let junk = advice.iter().find(|r| r.id == "junk").unwrap();
    let Action::Clean { categories } = &junk.action else {
        panic!("junk advice must clean")
    };
    assert!(categories.contains(&"linux.thumbnails".to_owned()));
    assert!(
        !categories.contains(&"developer.package_caches".to_owned()),
        "not a default category"
    );
    assert!(
        !categories.contains(&"browsers.chrome".to_owned()),
        "nothing to clean there"
    );
}

#[test]
fn blocked_categories_are_not_counted_as_savings() {
    let mut blocked = report("linux.thumbnails", 5 * GB);
    blocked.blocked = true;
    let facts = Facts {
        drives: vec![drive(500, 300)],
        cleanup: vec![blocked],
        ..Facts::default()
    };
    assert!(rules(&facts).iter().all(|r| r.id != "junk"));
}

#[test]
fn small_empty_volumes_are_not_full() {
    let facts = Facts {
        drives: vec![drive(4, 4), drive(2, 1)],
        ..Facts::default()
    };
    assert!(rules(&facts).iter().all(|r| r.id != "drive_full"));
}

#[test]
fn duplicates_and_leftovers_are_advised_only_when_they_free_real_space() {
    let downloads = PathBuf::from("/home/me/Downloads");
    let small = Facts {
        drives: vec![drive(500, 300)],
        download_duplicates: Some((downloads.clone(), 20 * 1024 * 1024)),
        leftovers: Some((3, 40 * 1024 * 1024)),
        ..Facts::default()
    };
    assert!(rules(&small).is_empty());

    let large = Facts {
        download_duplicates: Some((downloads.clone(), 3 * GB)),
        leftovers: Some((4, 2 * GB)),
        ..small
    };
    let advice = rules(&large);
    assert!(
        advice
            .iter()
            .any(|r| matches!(&r.action, Action::Duplicates { path } if *path == downloads))
    );
    assert!(advice.iter().any(|r| r.action == Action::Leftovers));
}

fn virtual_disk_advice(
    reclaimable: Option<u64>,
    unknown: u64,
) -> Vec<rewind_os_engine::recommend::Recommendation> {
    rules(&Facts {
        drives: vec![drive(500, 300)],
        virtual_disks: Some(VirtualDiskFacts {
            total: 80 * GB + unknown,
            reclaimable,
            unknown,
        }),
        ..Facts::default()
    })
    .into_iter()
    .filter(|r| r.action == Action::VirtualDisks)
    .collect()
}

#[test]
fn virtual_disks_are_advised_when_compacting_would_give_a_lot_back() {
    let worth = virtual_disk_advice(Some(20 * GB), 0);
    assert_eq!(worth.len(), 1);
    assert_eq!(worth[0].saving, Some(20 * GB));
    assert!(
        virtual_disk_advice(Some(GB), 0).is_empty(),
        "little to give back"
    );
    // A large disk whose use inside is not known (Docker) gets a tip, with no promise, even
    // next to a running distribution with little to give back.
    let unknown = virtual_disk_advice(Some(GB), 40 * GB);
    assert_eq!(unknown.len(), 1);
    assert!(
        unknown
            .iter()
            .all(|r| r.level == Level::Tip && r.saving.is_none())
    );
    assert!(virtual_disk_advice(None, 10 * GB).is_empty());
}

#[test]
fn restore_points_matter_more_when_the_drive_is_tight() {
    let advice = |free_gb, old| {
        rules(&Facts {
            drives: vec![drive(500, free_gb)],
            restore_points: Some((old, 12 * GB)),
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.action == Action::RestorePoints)
    };
    let roomy = advice(300, 4).map(|r| r.level);
    let tight = advice(60, 4).map(|r| r.level);
    assert!(tight.is_some() && roomy.is_some() && tight < roomy);
    assert!(
        advice(300, 0).is_none(),
        "only the newest is left, and it is kept"
    );
}

#[test]
fn a_device_with_a_driver_problem_is_named_and_several_are_counted() {
    let one = Facts {
        device_problems: vec![(
            "Wireless adapter".to_owned(),
            "Its driver is not installed.",
        )],
        ..Facts::default()
    };
    let advice = rules(&one);
    let device = advice.iter().find(|r| r.id == "device_problem").unwrap();
    assert!(matches!(device.action, Action::DeviceManager));
    assert!(device.args.iter().any(|(_, v)| v == "Wireless adapter"));
    assert_eq!(device.detail, "Its driver is not installed.");

    let several = Facts {
        device_problems: vec![
            (
                "Wireless adapter".to_owned(),
                "Its driver is not installed.",
            ),
            ("Card reader".to_owned(), "It cannot start."),
        ],
        ..Facts::default()
    };
    let advice = rules(&several);
    let devices: Vec<_> = advice.iter().filter(|r| r.id == "device_problem").collect();
    assert_eq!(devices.len(), 1);
    assert!(devices.iter().all(|r| r.args.iter().any(|(_, v)| v == "2")));
    // Nothing wrong: no advice about devices.
    assert!(
        rules(&Facts::default())
            .iter()
            .all(|r| r.id != "device_problem")
    );
}

#[test]
fn a_worn_battery_is_mentioned_once_with_the_most_worn() {
    let advice = |worn: Vec<u8>| {
        rules(&Facts {
            worn_batteries: worn,
            ..Facts::default()
        })
        .into_iter()
        .filter(|r| r.id == "battery_worn")
        .collect::<Vec<_>>()
    };
    assert!(advice(Vec::new()).is_empty());
    let two = advice(vec![72, 61]);
    assert_eq!(two.len(), 1);
    assert!(matches!(two[0].action, Action::Battery));
    assert!(two[0].args.iter().any(|(_, v)| v == "61"));
    // Nothing on the computer frees space or fixes it.
    assert!(two[0].saving.is_none());
}

#[test]
fn what_updates_left_behind_is_named_only_when_it_takes_a_lot() {
    let advice = |kernels, snaps, drivers, free_gb| {
        rules(&Facts {
            drives: vec![drive(500, free_gb)],
            old_kernels: kernels,
            old_snaps: snaps,
            old_drivers: drivers,
            ..Facts::default()
        })
        .into_iter()
        .filter(|r| r.action == Action::Maintenance)
        .collect::<Vec<_>>()
    };
    let small = Some((2, 100 * 1024 * 1024));
    let large = Some((3, 2 * GB));
    assert!(advice(small, small, small, 300).is_empty());
    assert!(advice(Some((0, 2 * GB)), None, None, 300).is_empty());
    let all = advice(large, large, large, 300);
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|r| r.saving == Some(2 * GB)));
    let roomy = all.first().map(|r| r.level);
    let tight = advice(large, None, None, 60).first().map(|r| r.level);
    assert!(tight.is_some() && tight < roomy);
}

#[test]
fn a_drive_filling_up_soon_is_named_unless_it_is_already_almost_full() {
    let advice = |free_gb, full_in_days| {
        rules(&Facts {
            drives: vec![DriveFact {
                full_in_days,
                ..drive(500, free_gb)
            }],
            ..Facts::default()
        })
        .into_iter()
        .map(|r| r.id)
        .collect::<Vec<_>>()
    };
    assert!(advice(150, Some(30)).contains(&"drive_filling"));
    assert!(!advice(150, Some(400)).contains(&"drive_filling"));
    assert!(!advice(150, None).contains(&"drive_filling"));
    // Almost full already says more than how soon.
    let full = advice(20, Some(10));
    assert!(full.contains(&"drive_full") && !full.contains(&"drive_filling"));
}

#[test]
fn docker_is_named_from_two_gigabytes_it_can_make_again() {
    let advice = |docker| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            docker,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "docker")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some(GB)).is_none());
    let found = advice(Some(3 * GB));
    assert!(found.is_some_and(|r| r.saving == Some(3 * GB) && r.action == Action::Maintenance));
}

#[test]
fn what_a_windows_update_left_is_named_from_a_gigabyte() {
    let advice = |upgrade_leftovers| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            upgrade_leftovers,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "upgrade_leftovers")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some(GB / 2)).is_none());
    assert!(advice(Some(20 * GB)).is_some_and(|r| r.action == Action::Maintenance));
}

#[test]
fn the_scheduled_cleanup_is_suggested_only_while_off_and_junk_keeps_coming() {
    use rewind_os_engine::cleanup::{CategoryReport, WINDOWS};
    let junk = |bytes| {
        WINDOWS
            .iter()
            .filter(|c| c.selected_by_default && !c.needs_admin)
            .take(1)
            .map(|c| CategoryReport {
                category: *c,
                files: 10,
                bytes,
                present: true,
                blocked: false,
                note: None,
            })
            .collect::<Vec<_>>()
    };
    let advice = |bytes, schedule_off| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            cleanup: junk(bytes),
            schedule_off,
            ..Facts::default()
        })
        .into_iter()
        .any(|r| r.action == Action::Schedule)
    };
    assert!(advice(2 * GB, true));
    assert!(!advice(2 * GB, false), "it is on already");
    assert!(!advice(10 * 1024 * 1024, true), "too little to matter");
}

#[test]
fn local_snapshots_are_named_only_when_the_drive_is_tight() {
    let advice = |free_gb, n| {
        rules(&Facts {
            drives: vec![drive(500, free_gb)],
            local_snapshots: n,
            ..Facts::default()
        })
        .into_iter()
        .any(|r| r.id == "local_snapshots")
    };
    assert!(advice(60, Some(12)));
    assert!(
        !advice(300, Some(12)),
        "macOS frees them itself when it needs the space"
    );
    assert!(!advice(60, Some(0)));
    assert!(!advice(60, None));
}

#[test]
fn programs_unused_for_a_year_are_named_only_when_they_take_a_gigabyte() {
    let advice = |unused_programs| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            unused_programs,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "unused_programs")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some((3, 200 * 1024 * 1024))).is_none());
    assert!(advice(Some((3, 4 * GB))).is_some_and(|r| r.action == Action::UnusedPrograms));
}

#[test]
fn games_unplayed_for_a_year_are_named_only_when_they_take_a_gigabyte() {
    let advice = |unplayed_games| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            unplayed_games,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "unplayed_games")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some((2, 300 * 1024 * 1024))).is_none());
    assert!(advice(Some((2, 30 * GB))).is_some_and(|r| r.action == Action::Games));
}

#[test]
fn chrome_s_ai_model_is_named_from_a_gigabyte_and_leads_to_the_setting() {
    let advice = |chrome_ai_model| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            chrome_ai_model,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "chrome_ai_model")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some(200 * 1024 * 1024)).is_none());
    assert!(advice(Some(4 * GB)).is_some_and(|r| r.action == Action::Lighten));
}

#[test]
fn compact_os_is_suggested_only_while_off_and_a_drive_is_tight() {
    let advice = |free_gb, compact_os_off| {
        rules(&Facts {
            drives: vec![drive(256, free_gb)],
            compact_os_off,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "compact_os")
    };
    assert!(advice(150, true).is_none());
    assert!(advice(10, false).is_none());
    assert!(advice(10, true).is_some_and(|r| r.action == Action::Maintenance));
}

#[test]
fn reserved_storage_is_suggested_only_while_on_and_a_drive_is_tight() {
    let advice = |free_gb, reserved_storage| {
        rules(&Facts {
            drives: vec![drive(256, free_gb)],
            reserved_storage,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "reserved_storage")
    };
    assert!(advice(150, Some(7 * GB)).is_none());
    assert!(advice(10, None).is_none());
    assert!(advice(10, Some(7 * GB)).is_some_and(|r| r.action == Action::Maintenance));
}

#[test]
fn unused_onedrive_files_are_named_from_a_gigabyte_and_lead_to_their_page() {
    let advice = |onedrive_unused| {
        rules(&Facts {
            drives: vec![drive(500, 300)],
            onedrive_unused,
            ..Facts::default()
        })
        .into_iter()
        .find(|r| r.id == "onedrive_unused")
    };
    assert!(advice(None).is_none());
    assert!(advice(Some((40, 300 * 1024 * 1024))).is_none());
    assert!(advice(Some((40, 3 * GB))).is_some_and(|r| r.action == Action::OneDrive));
}

#[test]
fn a_drive_is_almost_full_by_its_share_free_and_small_drives_by_gigabytes_too() {
    use rewind_os_engine::recommend::almost_full;
    // A large drive: under a tenth free is almost full, plenty free is not.
    assert!(almost_full(50 * GB, 1000 * GB));
    assert!(!almost_full(300 * GB, 1000 * GB));
    // A small drive with a fifth free but only a few gigabytes is almost full too.
    assert!(almost_full(4 * GB, 20 * GB));
    assert!(!almost_full(4 * GB, 10 * GB));
    // A drive that reports no size is never said to be full.
    assert!(!almost_full(0, 0));
}
