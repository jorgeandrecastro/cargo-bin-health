use cargo_bin_health::{
    accounting::analyze,
    baseline::{Baseline, compare},
    cli::MemoryProfileArg,
    elf::{ElfReport, SectionUsage, SymbolUsage},
    memory_profiles::resolve_profile,
    report::{CargoContextReport, Report},
};

fn section(name: &str, address: u64, size: u64, file_size: u64, writable: bool) -> SectionUsage {
    SectionUsage {
        index: 0,
        name: name.into(),
        vma: address,
        lma: Some(address),
        size,
        file_size,
        memory_size: size,
        flags: 0,
        section_type: 1,
        allocated: true,
        writable,
        executable: !writable,
        segment_index: Some(0),
    }
}

fn report(elf: ElfReport) -> Report {
    let profile = resolve_profile(MemoryProfileArg::Rp2350, None, None);
    let accounting = analyze(&elf, &profile, None);
    Report {
        context: CargoContextReport {
            package: "demo".into(),
            target: "demo".into(),
            binary: "demo.elf".into(),
        },
        elf,
        profile,
        memory_map: None,
        accounting,
        diagnostics: vec![],
        baseline_comparison: None,
    }
}

fn elf(text_size: u64, stack_size: u64, symbol_size: u64) -> ElfReport {
    ElfReport {
        path: "demo.elf".into(),
        machine: 0,
        elf_class: 1,
        little_endian: true,
        entry: 0,
        sections: vec![
            section(".text", 0x1000_0000, text_size, text_size, false),
            section(".data", 0x2000_0000, 100, 100, true),
            section(".stack", 0x2008_0000, stack_size, 0, true),
        ],
        segments: vec![],
        top_symbols: vec![SymbolUsage {
            name: "demo::work".into(),
            size: symbol_size,
            address: 0x1000_0000,
        }],
        symbols_by_crate: vec![],
    }
}

#[test]
fn baseline_round_trip_and_regression_detection() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("baseline.json");

    let saved = report(elf(10_000, 8_192, 500));
    Baseline::from_report(&saved).save(&path).unwrap();
    let loaded = Baseline::load(&path).unwrap();
    assert_eq!(loaded.version, cargo_bin_health::baseline::BASELINE_VERSION);
    assert_eq!(loaded.profile_id, "rp2350");
    assert_eq!(loaded.flash_used_bytes, 10_100);
    assert_eq!(loaded.ram_used_bytes, 100 + 8_192);
    assert_eq!(loaded.ram_pools.get("rp2350_sram8"), Some(&4_096));
    assert_eq!(loaded.ram_pools.get("rp2350_sram9"), Some(&4_096));

    // Identical build: no regression.
    let same = report(elf(10_000, 8_192, 500));
    let comparison = compare(&same, &loaded, 0.0).unwrap();
    assert!(!comparison.has_regressions(), "{comparison:?}");

    // Flash + symbol growth beyond tolerance (0%): regressions.
    let grown = report(elf(12_000, 8_192, 900));
    let comparison = compare(&grown, &loaded, 0.0).unwrap();
    assert!(comparison.has_regressions());
    let names: Vec<&str> = comparison
        .regressions
        .iter()
        .map(|metric| metric.metric.as_str())
        .collect();
    assert!(names.contains(&"flash_used"), "{names:?}");
    assert!(names.contains(&"symbol:demo::work"), "{names:?}");
    assert!(!names.contains(&"ram_used"), "{names:?}");

    // Same growth within a generous tolerance: no regression.
    let comparison = compare(&grown, &loaded, 100.0).unwrap();
    assert!(!comparison.has_regressions(), "{comparison:?}");
}

#[test]
fn shrunk_build_is_not_a_regression() {
    let saved = report(elf(10_000, 8_192, 500));
    let baseline = Baseline::from_report(&saved);
    let shrunk = report(elf(5_000, 4_096, 100));
    let comparison = compare(&shrunk, &baseline, 0.0).unwrap();
    assert!(!comparison.has_regressions(), "{comparison:?}");
}

#[test]
fn invalid_tolerance_and_missing_baseline_fail_closed() {
    let current = report(elf(10_000, 8_192, 500));
    let baseline = Baseline::from_report(&current);
    assert!(compare(&current, &baseline, 101.0).is_err());
    assert!(compare(&current, &baseline, f64::NAN).is_err());
    assert!(Baseline::load(std::path::Path::new("/nonexistent/baseline.json")).is_err());
}
