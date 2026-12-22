use cargo_bin_health::{
    accounting::analyze,
    cli::MemoryProfileArg,
    elf::{ElfReport, SectionUsage},
    memory_profiles::resolve_profile,
    memory_x::parse_memory_x,
};

fn elf_with_sections(sections: Vec<SectionUsage>) -> ElfReport {
    ElfReport {
        path: "fixture.elf".into(),
        machine: 0,
        elf_class: 1,
        little_endian: true,
        entry: 0,
        sections,
        segments: vec![],
        top_symbols: vec![],
        symbols_by_crate: vec![],
    }
}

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

#[test]
fn rp2040_uses_264_kib_sram_and_linker_flash_capacity() {
    let linker = parse_memory_x(include_str!("fixtures/rp2040-memory.x"));
    let profile = resolve_profile(
        MemoryProfileArg::Rp2040,
        Some("thumbv6m-none-eabi"),
        Some(&linker),
    );
    let elf = elf_with_sections(vec![
        section(".text", 0x1000_0000, 20_000, 20_000, false),
        section(".data", 0x2000_0000, 1_024, 1_024, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(report.profile_id, "rp2040");
    assert_eq!(report.flash_capacity_bytes, Some(2 * 1024 * 1024));
    assert_eq!(report.ram_capacity_bytes, Some(264 * 1024));
    assert_eq!(report.ram_used_bytes, 1_024);
}

#[test]
fn rp2350_uses_520_kib_across_four_address_pools() {
    let linker = parse_memory_x(include_str!("fixtures/rp2350-memory.x"));
    let profile = resolve_profile(
        MemoryProfileArg::Rp2350,
        Some("thumbv8m.main-none-eabihf"),
        Some(&linker),
    );
    let elf = elf_with_sections(vec![
        section(".text", 0x1000_0000, 30_000, 30_000, false),
        section(".data", 0x2000_0000, 4_096, 4_096, true),
        section(".bss", 0x2008_1000, 512, 0, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(report.ram_capacity_bytes, Some(520 * 1024));
    assert_eq!(report.ram_used_bytes, 4_608);
    assert_eq!(report.ram_pools.len(), 4);
    assert!(
        report
            .ram_pools
            .iter()
            .any(|pool| pool.id == "rp2350_sram9" && pool.used_bytes == 512)
    );
}

#[test]
fn cortex_m_capacity_is_derived_from_linker_memory_regions() {
    let linker = parse_memory_x(include_str!("fixtures/arm-cortex-m-memory.x"));
    let profile = resolve_profile(
        MemoryProfileArg::CortexM,
        Some("thumbv7em-none-eabihf"),
        Some(&linker),
    );
    let elf = elf_with_sections(vec![
        section(".text", 0x0800_0000, 32_000, 32_000, false),
        section(".data", 0x2000_0000, 2_000, 2_000, true),
        section(".ccm", 0x1000_0000, 4_000, 0, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(profile.id, "cortex-m");
    assert_eq!(report.flash_capacity_bytes, Some(1024 * 1024));
    assert_eq!(report.ram_capacity_bytes, Some(320 * 1024));
    assert_eq!(report.ram_used_bytes, 6_000);
}

#[test]
fn rp2350_riscv_auto_classifies_stack_spanning_sram8_and_sram9() {
    // Real rp2350-riscv-linker memory.x (REGION_* names) and the
    // section layout of a pico2-riscv release ELF. Regression test:
    // in auto mode the shared riscv32imac triple resolved to the
    // generic profile and the 8 KiB .stack at 0x2008_0000 (SRAM8+SRAM9)
    // was reported as unclassified RAM.
    let linker = parse_memory_x(
        "MEMORY {\n\
         REGION_TEXT : ORIGIN = 0x10000000, LENGTH = 3072K\n\
         REGION_RODATA : ORIGIN = 0x10300000, LENGTH = 1024K\n\
         REGION_DATA : ORIGIN = 0x20000000, LENGTH = 64K\n\
         REGION_BSS : ORIGIN = 0x20010000, LENGTH = 320K\n\
         REGION_HEAP : ORIGIN = 0x20060000, LENGTH = 128K\n\
         REGION_STACK : ORIGIN = 0x20080000, LENGTH = 8K\n\
         }",
    );
    let profile = resolve_profile(
        MemoryProfileArg::Auto,
        Some("riscv32imac-unknown-none-elf"),
        Some(&linker),
    );
    assert_eq!(profile.id, "rp2350");

    let elf = elf_with_sections(vec![
        section(".data", 0x2000_0000, 0x50, 0x50, true),
        section(".bss", 0x2001_0000, 0x788, 0, true),
        section(".uninit", 0x2001_0788, 0x400, 0, true),
        section(".stack", 0x2008_0000, 0x2000, 0, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(report.unclassified_ram_bytes, 0);
    assert!(report.ram_capacity_complete);
    assert_eq!(report.ram_capacity_bytes, Some(520 * 1024));
    assert_eq!(report.ram_used_bytes, 0x50 + 0x788 + 0x400 + 0x2000);
    assert!(
        report
            .ram_pools
            .iter()
            .any(|pool| pool.id == "rp2350_sram8" && pool.used_bytes == 4096)
    );
    assert!(
        report
            .ram_pools
            .iter()
            .any(|pool| pool.id == "rp2350_sram9" && pool.used_bytes == 4096)
    );
}

#[test]
fn generic_profile_classifies_region_stack_from_the_linker_map() {
    let linker = parse_memory_x(
        "MEMORY {\n\
         REGION_TEXT : ORIGIN = 0x10000000, LENGTH = 3072K\n\
         REGION_STACK : ORIGIN = 0x20080000, LENGTH = 8K\n\
         }",
    );
    let profile = resolve_profile(
        MemoryProfileArg::Generic,
        Some("riscv32imac-unknown-none-elf"),
        Some(&linker),
    );
    let elf = elf_with_sections(vec![section(".stack", 0x2008_0000, 0x2000, 0, true)]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(report.unclassified_ram_bytes, 0);
    assert_eq!(report.ram_used_bytes, 0x2000);
}

#[test]
fn custom_file_profile_drives_accounting() {
    use cargo_bin_health::memory_profiles::MemoryProfile;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("stm32f407.toml");
    std::fs::write(
        &path,
        r#"
id = "stm32f407-custom"
flash_capacity_regions = ["FLASH"]

[[windows]]
name = "FLASH"
start = 0x0800_0000
end = 0x0810_0000
class = "flash"
pool_id = "external_flash"

[[windows]]
name = "RAM"
start = 0x2000_0000
end = 0x2002_0000
class = "ram"
pool_id = "stm32f407_sram"

[[ram_pools]]
id = "stm32f407_sram"
fixed_capacity_bytes = 131072
capacity_regions = ["RAM"]
usage_regions = ["RAM"]
"#,
    )
    .unwrap();
    let profile = MemoryProfile::load_from_file(&path).unwrap();

    let linker = parse_memory_x(
        "MEMORY {\nFLASH : ORIGIN = 0x08000000, LENGTH = 1M\nRAM : ORIGIN = 0x20000000, LENGTH = 256K\n}",
    );
    let elf = elf_with_sections(vec![
        section(".text", 0x0800_0000, 50_000, 50_000, false),
        section(".data", 0x2000_0000, 2_000, 2_000, true),
        section(".bss", 0x2000_07d0, 4_000, 0, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(report.profile_id, "stm32f407-custom");
    assert_eq!(report.ram_capacity_bytes, Some(128 * 1024));
    assert_eq!(report.ram_used_bytes, 6_000);
    assert_eq!(report.unclassified_ram_bytes, 0);
    assert_eq!(report.flash_capacity_bytes, Some(1024 * 1024));
    assert!(
        report
            .ram_pools
            .iter()
            .any(|pool| pool.id == "stm32f407_sram" && pool.used_bytes == 6_000)
    );
}

#[test]
fn esp32c3_uses_one_budget_for_iram_dram_and_dram2() {
    let linker = parse_memory_x(include_str!("fixtures/esp32c3-memory.x"));
    let profile = resolve_profile(
        MemoryProfileArg::Auto,
        Some("riscv32imc-unknown-none-elf"),
        Some(&linker),
    );
    let elf = elf_with_sections(vec![
        section(".rwtext", 0x4038_0000, 40_712, 40_712, false),
        section(".data", 0x3fc8_0000, 6_920, 6_920, true),
        section(".bss", 0x3fc8_1b08, 200_000, 0, true),
        section(".dram2_uninit", 0x3fcc_e400, 65_536, 0, true),
    ]);
    let report = analyze(&elf, &profile, Some(&linker));

    assert_eq!(profile.id, "esp32c3");
    assert_eq!(report.ram_capacity_bytes, Some(395_024));
    assert_eq!(report.ram_used_bytes, 313_168);
    assert_eq!(report.flash_capacity_bytes, Some(0x400000 - 0x20));
}
