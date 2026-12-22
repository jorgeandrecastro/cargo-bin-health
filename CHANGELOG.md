# Changelog

All notable changes to `cargo-bin-health` are recorded in this file.
Entries are grouped under `Added:`, `Changed:` and `Fixed:` headings,
and each entry is written as a `Label: description` line.

## [0.7.0]: 2026-12-22

### Added:

Custom memory profiles: `--memory-profile-file PATH` loads user-defined
memory profiles from a `.toml` or `.json` file (selected by extension),
with validation on load (non-empty unique ids, window `end > start`);
invalid files fail with exit status 2 instead of falling back silently.
A JSON profile can be copied from the `profile` object of a `--json`
report and edited.

### Fixed:

Linker-region pool routing: now uses the smallest profile RAM window
containing the region origin for every profile (previously only
RP2040/RP2350), preventing duplicate generic pools next to custom
profile pools.

## [0.6.0]: 2026-12-22

### Added:

Per-crate function-size attribution: `elf.symbols_by_crate` in JSON
output (and a "Symbols by crate" section in human output), aggregated
over all function symbols before the top-N truncation and sorted by
total bytes. Attribution is heuristic: the first path segment of the
demangled name, with the demangler's crate hash suffix stripped.

## [0.5.0]: 2026-12-22

### Added:

Save baseline: `--save-baseline PATH` records total Flash, total RAM,
per-RAM-pool usage, and top function symbols as a deterministic JSON
file (no timestamps or absolute paths, suitable for committing to
version control).

Compare baseline: `--baseline PATH` with `--baseline-tolerance-pct N`
(default `0`) exits with status 1 when any tracked metric grew by
strictly more than the tolerance; any growth from a zero baseline
counts. Symbols that merely drop out of the top list are noted, not
failed.

Baseline reporting: the comparison appears in human output and under
`baseline_comparison` in `--json` output. A missing or
unsupported-version baseline file fails closed with exit status 2.

### Changed:

Dependencies: the yanked `serde 1.0.229` pin in `Cargo.lock` was
updated to `1.0.230`.

## [0.4.1]: 2026-12-22

### Added:

Continuous integration: `.github/workflows/ci.yml` enforces formatting,
`-D warnings` Clippy, build, and tests on every push and pull request.

### Fixed:

Auto-detection: RP2350 and RP2040 linker maps (including the RP2350
RISC-V `REGION_*` linker script) are now recognized, so the default
`--memory-profile auto` no longer falls back to the generic profile on
a shared `riscv32imac-*` / `thumbv*` triple.

Stack classification: the RP2350 `.stack` reservation spanning SRAM8
and SRAM9 (8 KiB at `0x20080000`) is classified in auto mode instead
of being reported as unclassified RAM; generic/Cortex-M accounting
also recognizes `REGION_STACK`, `REGION_HEAP`, `REGION_BSS`, and
`REGION_DATA` linker regions.

### Changed:

Duplicated helper removed: the generic region-classification helper
that existed in two modules is now a single implementation.
`cargo fmt` and `cargo clippy` are clean across the crate.

## [0.4.0]

Target-specific memory profiles and embedded validation: version 0.4
introduces explicit memory profiles and validates the analysis
workflow against real RP2350 and ESP32-C3 firmware ELF artifacts.

### Added:

CLI option: the `--memory-profile` flag selects a target-specific
memory profile.

RP2350 profile: explicit memory model for the Raspberry Pi RP2350.

ESP32-C3 profile: explicit memory model for the Espressif ESP32-C3,
including its shared internal SRAM budget.

Capacity and grouping policies: target-specific memory capacities and
pool grouping, integrated into ELF-based accounting.

Linker discovery: analysis of existing firmware ELF files without
rebuilding improved, with target-aware reporting in terminal and JSON
output.

CI thresholds: memory-group utilization (highest RAM group) is applied
to threshold checks.

Embedded validation: the RP2350 profile was tested against the
`pico2-riscv` firmware and the ESP32-C3 profile against the
`esp32c3mini` firmware.

Validation summary:

| Target   | Flash allocation | RAM allocation                 | Validation result                              |
|----------|-----------------:|--------------------------------|------------------------------------------------|
| RP2350   |      308,802 B   | 18,760 B + 8,192 B unclassified | Profile loaded; RAM mapping incomplete at 0.4.0 |
| ESP32-C3 |      477,420 B   | 386,048 B / 395,024 B          | Linker-aware accounting; no unclassified RAM   |

Validation scope: these tests validate the analysis workflow and its
accounting model, not runtime measurements on physical chips. In the
0.4.0 snapshot the RP2350 result explicitly exposed 8,192 unclassified
bytes (the `.stack` reservation) instead of silently treating the
memory as fully accounted for; that classification was fixed in 0.4.1.

## [0.3.0]

### Added:

ESP32-C3 linker-aware analysis: including support for generated
ESP32-C3 `memory.x` files and linker expression evaluation.

Memory-region JSON reporting: regions are included in JSON output,
with build-profile matching for linker files.

Section classification: address-based classification, with RAM
grouping for aliased regions and alias-aware RAM utilization for CI
thresholds.

### Changed:

Dummy reservations: improved handling of linker-only dummy sections.

Flash/RAM distinction: Flash-backed content is now distinguished from
runtime RAM allocations.

## [0.2.0]

### Added:

Program headers: `PT_LOAD` inspection with improved VMA/LMA handling.

NOBITS support: `SHT_NOBITS` sections are accounted as memory without
file content, with improved section flag interpretation.

Tests: fixture-based tests for the accounting model.

### Changed:

Double counting: avoided between sections and segments.

Section handling: improved linker section handling.

## [0.1.0]

### Added:

Initial release: Cargo subcommand with metadata inspection, ELF
inspection, basic Flash and RAM estimates, dependency diagnostics,
JSON output, `--no-build` support, and explicit `--binary` support.
