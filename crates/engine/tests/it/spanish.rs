//! Texts the engine hands to the front ends as English keys, translated there through `tr`:
//! each needs its Spanish line, or a Spanish user sees English.

use rewind_os_engine::{cleanup, tweaks};
use std::collections::HashSet;

fn spanish() -> HashSet<&'static str> {
    include_str!("../../../i18n/locales/es.tsv")
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(en, _)| en))
        .collect()
}

#[test]
fn every_setting_category_and_activity_label_has_a_spanish_line() {
    let es = spanish();
    let mut missing: Vec<&str> = Vec::new();
    let mut need = |text: &'static str| {
        if !es.contains(text) {
            missing.push(text);
        }
    };
    for group in tweaks::Group::ALL {
        need(group.label());
    }
    for tweak in tweaks::CATALOG {
        need(tweak.name);
        need(tweak.description);
        need(tweak.takes.label());
    }
    for list in [cleanup::WINDOWS, cleanup::LINUX, cleanup::MACOS] {
        for category in list {
            need(category.name);
            need(category.description);
        }
    }
    for tool in rewind_os_engine::TOOLS {
        need(tool.summary);
    }
    for tool in rewind_os_engine::TOOLS.iter().filter(|t| t.changes_system) {
        let label = rewind_os_engine::activity::label(tool.id);
        if label != "Changed the system" {
            need(label);
        }
    }
    assert!(missing.is_empty(), "no Spanish line for {missing:?}");
}
