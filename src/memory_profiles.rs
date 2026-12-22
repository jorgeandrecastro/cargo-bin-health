use crate::{cli::MemoryProfileArg, memory_x::MemoryRegions};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryClass {
    Flash,
    Ram,
    Reserved,
    Unknown,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryWindow {
    pub name: String,
    pub start: u64,
    pub end: u64,
    pub class: MemoryClass,
    #[serde(default)]
    pub pool_id: Option<String>,
    /// False for address mirrors whose physical alias transform is not modeled.
    #[serde(default = "default_true")]
    pub supported_for_capacity: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryPoolSpec {
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// Fixed hardware capacity, when the target datasheet defines one.
    #[serde(default)]
    pub fixed_capacity_bytes: Option<u64>,
    /// Linker regions that contribute to the pool capacity.
    #[serde(default)]
    pub capacity_regions: Vec<String>,
    /// Linker regions whose allocated sections consume this pool.
    /// This differs from capacity_regions on targets such as ESP32-C3.
    #[serde(default)]
    pub usage_regions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryProfile {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub windows: Vec<MemoryWindow>,
    #[serde(default)]
    pub ram_pools: Vec<MemoryPoolSpec>,
    /// Linker-region names used to determine Flash capacity. Capacity is the
    /// largest declared window, not the sum of address aliases.
    #[serde(default)]
    pub flash_capacity_regions: Vec<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

impl MemoryProfile {
    /// Load a user-defined profile from a `.toml` or `.json` file (chosen
    /// by extension). A JSON profile can be copied from the `profile`
    /// object of a `--json` report and edited.
    pub fn load_from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("reading memory profile from {}", path.display()))?;
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut profile: Self = match extension.as_str() {
            "toml" => toml::from_str(&content)
                .with_context(|| format!("parsing TOML memory profile at {}", path.display()))?,
            "json" => serde_json::from_str(&content)
                .with_context(|| format!("parsing JSON memory profile at {}", path.display()))?,
            other => bail!(
                "unsupported memory profile extension '.{other}' at {} (expected .toml or .json)",
                path.display()
            ),
        };
        profile
            .validate()
            .with_context(|| format!("invalid memory profile at {}", path.display()))?;
        Ok(profile)
    }

    /// Validate a profile and fill in display fallbacks (empty display
    /// name / pool label fall back to the id).
    pub fn validate(&mut self) -> Result<()> {
        if self.id.trim().is_empty() {
            bail!("profile id must not be empty");
        }
        if self.display_name.trim().is_empty() {
            self.display_name = self.id.clone();
        }

        let mut window_names = HashSet::new();
        for window in &self.windows {
            if window.end <= window.start {
                bail!(
                    "window '{}' has end {:#x} not greater than start {:#x}",
                    window.name,
                    window.end,
                    window.start
                );
            }
            if !window_names.insert(window.name.clone()) {
                bail!("duplicate window name '{}'", window.name);
            }
        }

        let mut pool_ids = HashSet::new();
        for pool in &mut self.ram_pools {
            if pool.id.trim().is_empty() {
                bail!("RAM pool id must not be empty");
            }
            if !pool_ids.insert(pool.id.clone()) {
                bail!("duplicate RAM pool id '{}'", pool.id);
            }
            if pool.label.trim().is_empty() {
                pool.label = pool.id.clone();
            }
        }
        Ok(())
    }
}

impl MemoryWindow {
    pub fn contains(&self, address: u64, size: u64) -> bool {
        let Some(end) = address.checked_add(size) else {
            return false;
        };
        address >= self.start && end <= self.end
    }
}

impl MemoryProfile {
    pub fn find_window(&self, address: u64, size: u64) -> Option<&MemoryWindow> {
        self.windows
            .iter()
            .filter(|window| window.contains(address, size))
            .min_by_key(|window| window.end.saturating_sub(window.start))
    }

    pub fn classify_linker_region(&self, name: &str) -> Option<(MemoryClass, String)> {
        let upper = name.to_ascii_uppercase();
        match self.id.as_str() {
            "esp32c3" => match upper.as_str() {
                "IRAM" | "DRAM" | "DRAM2_SEG" => {
                    Some((MemoryClass::Ram, "esp32c3_internal_sram".into()))
                }
                "RTC_FAST" => Some((MemoryClass::Ram, "esp32c3_rtc_fast".into())),
                "IROM" | "DROM" | "FLASH" => Some((MemoryClass::Flash, "external_flash".into())),
                "ICACHE" => Some((MemoryClass::Reserved, "icache_reserved".into())),
                _ => None,
            },
            "rp2040" => match upper.as_str() {
                "FLASH" | "XIP" | "ROM" => Some((MemoryClass::Flash, "external_flash".into())),
                "RAM" | "SRAM" => Some((MemoryClass::Ram, "rp2040_sram".into())),
                "USB_DPRAM" | "USB_DPRAM0" => Some((MemoryClass::Ram, "rp2040_usb_dpram".into())),
                _ => None,
            },
            "rp2350" => match upper.as_str() {
                "FLASH" | "XIP" | "ROM" => Some((MemoryClass::Flash, "external_flash".into())),
                "SRAM0_3" => Some((MemoryClass::Ram, "rp2350_sram0_3".into())),
                "SRAM4_7" => Some((MemoryClass::Ram, "rp2350_sram4_7".into())),
                "SRAM8" => Some((MemoryClass::Ram, "rp2350_sram8".into())),
                "SRAM9" => Some((MemoryClass::Ram, "rp2350_sram9".into())),
                "RAM" | "SRAM" => Some((MemoryClass::Ram, "rp2350_sram".into())),
                _ => None,
            },
            _ => generic_region_class(name).map(|class| {
                let pool = match class {
                    MemoryClass::Ram => format!("ram:{}", upper),
                    MemoryClass::Flash => "external_flash".into(),
                    MemoryClass::Reserved => format!("reserved:{}", upper),
                    MemoryClass::Unknown => format!("unknown:{}", upper),
                };
                (class, pool)
            }),
        }
    }

    /// Applies address-level bank selection when a linker declares one broad
    /// RAM region spanning several physical bank windows (for example a
    /// single 520 KiB RAM region over the RP2350 SRAM banks), and routes
    /// linker regions into the pool of the profile window containing them.
    /// The latter keeps custom profiles from growing a duplicate generic
    /// `ram:<REGION>` pool next to their declared pool.
    pub fn classify_linker_region_at(
        &self,
        name: &str,
        address: u64,
        _size: u64,
    ) -> Option<(MemoryClass, String)> {
        if generic_region_class(name) == Some(MemoryClass::Ram) {
            // Route by the smallest RAM window containing the start
            // address. Whole-region containment is too strict here: a
            // linker region may legitimately extend past a profile
            // window (per-section byte splitting still uses overlaps).
            let window = self
                .windows
                .iter()
                .filter(|window| {
                    window.class == MemoryClass::Ram
                        && address >= window.start
                        && address < window.end
                })
                .min_by_key(|window| window.end.saturating_sub(window.start));
            if let Some(window) = window {
                return Some((window.class, window.pool_id.clone().unwrap_or_default()));
            }
        }
        self.classify_linker_region(name)
    }
}

pub(crate) fn generic_region_class(name: &str) -> Option<MemoryClass> {
    let upper = name.to_ascii_uppercase();
    if upper.contains("CACHE") || upper.contains("RESERVED") {
        Some(MemoryClass::Reserved)
    } else if upper.contains("FLASH")
        || matches!(
            upper.as_str(),
            "IROM" | "DROM" | "ROM" | "XIP" | "REGION_TEXT" | "REGION_RODATA"
        )
    {
        // REGION_TEXT / REGION_RODATA are the Flash partitions declared by
        // the RP2350 RISC-V linker script (rp2350-riscv-linker).
        Some(MemoryClass::Flash)
    } else if upper.contains("RAM")
        || upper.contains("STACK")
        || upper.contains("HEAP")
        || upper.contains("BSS")
        || matches!(
            upper.as_str(),
            "SRAM" | "IRAM" | "DRAM" | "DTCM" | "ITCM" | "CCM" | "REGION_DATA"
        )
    {
        // REGION_DATA / REGION_BSS / REGION_HEAP / REGION_STACK are the
        // RAM partitions declared by the RP2350 RISC-V linker script.
        Some(MemoryClass::Ram)
    } else {
        None
    }
}

fn has_region_named(map: &MemoryRegions, name: &str) -> bool {
    map.regions
        .iter()
        .any(|region| region.name.eq_ignore_ascii_case(name))
}

fn has_region_at(map: &MemoryRegions, origin: u64) -> bool {
    map.regions
        .iter()
        .any(|region| region.origin == Some(origin))
}

/// RP2350 maps are recognizable without the target triple: its Rust
/// triples (`thumbv8m.main-*`, `riscv32imac-*`) are shared with other
/// chips, but SRAM8 starts at 0x2008_0000 and the main SRAM is 520 KiB.
fn is_rp2350_map(map: &MemoryRegions) -> bool {
    ["SRAM0_3", "SRAM4_7", "SRAM8", "SRAM9"]
        .iter()
        .any(|name| has_region_named(map, name))
        || map
            .regions
            .iter()
            .any(|region| region.origin == Some(0x2000_0000) && region.length == Some(520 * 1024))
        || (has_region_at(map, 0x2008_0000)
            && (has_region_at(map, 0x1000_0000) || has_region_at(map, 0x2000_0000)))
}

fn is_rp2040_map(map: &MemoryRegions) -> bool {
    has_region_named(map, "USB_DPRAM")
        || has_region_named(map, "USB_DPRAM0")
        || (map
            .regions
            .iter()
            .any(|region| region.origin == Some(0x2000_0000) && region.length == Some(264 * 1024))
            && has_region_at(map, 0x1000_0000))
}

pub fn resolve_profile(
    requested: MemoryProfileArg,
    target_triple: Option<&str>,
    linker_map: Option<&MemoryRegions>,
) -> MemoryProfile {
    let selected = match requested {
        MemoryProfileArg::Esp32c3 => "esp32c3",
        MemoryProfileArg::Rp2040 => "rp2040",
        MemoryProfileArg::Rp2350 => "rp2350",
        MemoryProfileArg::CortexM => "cortex-m",
        MemoryProfileArg::Generic => "generic",
        MemoryProfileArg::Auto => {
            let is_esp32c3_map = linker_map.is_some_and(|map| {
                ["ICACHE", "IRAM", "DRAM", "IROM", "DROM"]
                    .iter()
                    .all(|wanted| {
                        map.regions
                            .iter()
                            .any(|region| region.name.eq_ignore_ascii_case(wanted))
                    })
            });
            let is_rp2350_map = linker_map.is_some_and(is_rp2350_map);
            let is_rp2040_map = linker_map.is_some_and(is_rp2040_map);
            let triple = target_triple.unwrap_or_default().to_ascii_lowercase();
            if is_esp32c3_map {
                "esp32c3"
            } else if is_rp2350_map || triple.contains("rp2350") {
                "rp2350"
            } else if is_rp2040_map || triple.contains("rp2040") {
                "rp2040"
            } else if triple.starts_with("thumb") {
                "cortex-m"
            } else {
                "generic"
            }
        }
    };

    match selected {
        "esp32c3" => esp32c3_profile(),
        "rp2040" => rp2040_profile(),
        "rp2350" => rp2350_profile(),
        "cortex-m" => cortex_m_profile(),
        _ => generic_profile(),
    }
}

fn window(
    name: &str,
    start: u64,
    end: u64,
    class: MemoryClass,
    pool: Option<&str>,
) -> MemoryWindow {
    MemoryWindow {
        name: name.into(),
        start,
        end,
        class,
        pool_id: pool.map(str::to_string),
        supported_for_capacity: true,
    }
}

fn pool(
    id: &str,
    label: &str,
    fixed_capacity_bytes: Option<u64>,
    capacity_regions: &[&str],
    usage_regions: &[&str],
) -> MemoryPoolSpec {
    MemoryPoolSpec {
        id: id.into(),
        label: label.into(),
        fixed_capacity_bytes,
        capacity_regions: capacity_regions.iter().map(|name| (*name).into()).collect(),
        usage_regions: usage_regions.iter().map(|name| (*name).into()).collect(),
    }
}

pub fn esp32c3_profile() -> MemoryProfile {
    MemoryProfile {
        id: "esp32c3".into(),
        display_name: "Espressif ESP32-C3".into(),
        description: "ESP32-C3 linker windows with a shared IRAM/DRAM allocation budget.".into(),
        windows: vec![
            window("IRAM", 0x4038_0000, 0x403e_0000, MemoryClass::Ram, Some("esp32c3_internal_sram")),
            window("DRAM", 0x3fc8_0000, 0x3fce_0000, MemoryClass::Ram, Some("esp32c3_internal_sram")),
            window("IROM", 0x4200_0000, 0x4280_0000, MemoryClass::Flash, Some("external_flash")),
            window("DROM", 0x3c00_0000, 0x3c80_0000, MemoryClass::Flash, Some("external_flash")),
            window("RTC_FAST", 0x5000_0000, 0x5000_2000, MemoryClass::Ram, Some("esp32c3_rtc_fast")),
        ],
        ram_pools: vec![
            pool(
                "esp32c3_internal_sram",
                "ESP32-C3 internal SRAM budget",
                None,
                &["DRAM", "dram2_seg"],
                &["IRAM", "DRAM", "dram2_seg"],
            ),
            pool(
                "esp32c3_rtc_fast",
                "ESP32-C3 RTC_FAST",
                None,
                &["RTC_FAST"],
                &["RTC_FAST"],
            ),
        ],
        flash_capacity_regions: vec!["IROM".into(), "DROM".into(), "FLASH".into()],
        notes: vec![
            "IRAM consumes the shared internal SRAM allocation budget; it is counted as usage but does not add a second capacity window.".into(),
            "DRAM plus dram2_seg define the linker-derived internal SRAM budget; RTC_FAST is separate.".into(),
            "IROM and DROM are address windows into external Flash; capacity uses the largest declared linker window, not their sum.".into(),
        ],
    }
}

pub fn rp2040_profile() -> MemoryProfile {
    MemoryProfile {
        id: "rp2040".into(),
        display_name: "Raspberry Pi RP2040".into(),
        description: "RP2040 main SRAM, USB DPRAM, and XIP address window.".into(),
        windows: vec![
            window("SRAM", 0x2000_0000, 0x2004_2000, MemoryClass::Ram, Some("rp2040_sram")),
            window("USB_DPRAM", 0x5010_0000, 0x5010_1000, MemoryClass::Ram, Some("rp2040_usb_dpram")),
            window("XIP", 0x1000_0000, 0x1100_0000, MemoryClass::Flash, Some("external_flash")),
            // Non-striped bank mirrors require bank-aware section splitting.
            // The profile intentionally does not claim their physical usage yet.
        ],
        ram_pools: vec![
            pool("rp2040_sram", "RP2040 main SRAM", Some(264 * 1024), &["RAM", "SRAM"], &["RAM", "SRAM"]),
        ],
        flash_capacity_regions: vec!["FLASH".into()],
        notes: vec![
            "RP2040 main SRAM is 264 KiB at 0x20000000; the address range is contiguous in the standard striped mapping.".into(),
            "The 16 MiB XIP window is an address aperture, not the physical Flash capacity of the board.".into(),
            "Non-striped SRAM bank mirrors at 0x21000000 are not yet mapped to canonical bank offsets; use the standard SRAM window for authoritative accounting.".into(),
            "USB DPRAM (4 KiB) and XIP cache-as-SRAM (16 KiB when XIP caching is disabled) are optional and are counted only when explicitly declared by the linker map.".into(),
        ],
    }
}

pub fn rp2350_profile() -> MemoryProfile {
    MemoryProfile {
        id: "rp2350".into(),
        display_name: "Raspberry Pi RP2350".into(),
        description: "RP2350 520 KiB SRAM split into the documented bank address windows.".into(),
        windows: vec![
            window("SRAM0_3", 0x2000_0000, 0x2004_0000, MemoryClass::Ram, Some("rp2350_sram0_3")),
            window("SRAM4_7", 0x2004_0000, 0x2008_0000, MemoryClass::Ram, Some("rp2350_sram4_7")),
            window("SRAM8", 0x2008_0000, 0x2008_1000, MemoryClass::Ram, Some("rp2350_sram8")),
            window("SRAM9", 0x2008_1000, 0x2008_2000, MemoryClass::Ram, Some("rp2350_sram9")),
            window("XIP", 0x1000_0000, 0x1100_0000, MemoryClass::Flash, Some("external_flash")),
        ],
        ram_pools: vec![
            pool("rp2350_sram0_3", "RP2350 SRAM0-3", Some(256 * 1024), &["SRAM0_3"], &["SRAM0_3"]),
            pool("rp2350_sram4_7", "RP2350 SRAM4-7", Some(256 * 1024), &["SRAM4_7"], &["SRAM4_7"]),
            pool("rp2350_sram8", "RP2350 SRAM8", Some(4 * 1024), &["SRAM8"], &["SRAM8"]),
            pool("rp2350_sram9", "RP2350 SRAM9", Some(4 * 1024), &["SRAM9"], &["SRAM9"]),
        ],
        flash_capacity_regions: vec!["FLASH".into()],
        notes: vec![
            "RP2350 contains 520 KiB SRAM: two 256 KiB striped regions plus SRAM8 and SRAM9 at 4 KiB each.".into(),
            "The 16 MiB XIP window is an address aperture, not the physical Flash capacity of the board.".into(),
            "The XIP cache is not reported as general-purpose SRAM.".into(),
        ],
    }
}

pub fn cortex_m_profile() -> MemoryProfile {
    MemoryProfile {
        id: "cortex-m".into(),
        display_name: "Generic ARM Cortex-M".into(),
        description: "No silicon capacities are assumed; the linker MEMORY map is authoritative.".into(),
        windows: Vec::new(),
        ram_pools: Vec::new(),
        flash_capacity_regions: Vec::new(),
        notes: vec![
            "Cortex-M identifies an instruction-set family, not a specific MCU memory configuration.".into(),
            "Flash and RAM capacities are taken from the project's linker MEMORY declarations.".into(),
        ],
    }
}

pub fn generic_profile() -> MemoryProfile {
    MemoryProfile {
        id: "generic".into(),
        display_name: "Generic ELF".into(),
        description: "Generic linker-map-driven memory accounting.".into(),
        windows: Vec::new(),
        ram_pools: Vec::new(),
        flash_capacity_regions: Vec::new(),
        notes: vec!["No target-specific silicon capacity is assumed.".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory_x::parse_memory_x;

    #[test]
    fn rp2040_profile_uses_264_kib_main_sram_and_does_not_assume_flash_size() {
        let profile = resolve_profile(MemoryProfileArg::Rp2040, None, None);
        assert_eq!(profile.id, "rp2040");
        assert_eq!(profile.ram_pools[0].fixed_capacity_bytes, Some(264 * 1024));
        assert_eq!(profile.flash_capacity_regions, vec!["FLASH"]);
    }

    #[test]
    fn rp2350_profile_exposes_520_kib_as_four_address_pools() {
        let profile = resolve_profile(MemoryProfileArg::Rp2350, None, None);
        let total: u64 = profile
            .ram_pools
            .iter()
            .filter_map(|pool| pool.fixed_capacity_bytes)
            .sum();
        assert_eq!(total, 520 * 1024);
        assert_eq!(profile.ram_pools.len(), 4);
    }

    #[test]
    fn auto_detects_esp32c3_from_its_memory_regions() {
        let linker = parse_memory_x(
            "MEMORY {\nICACHE : ORIGIN=0x4037c000, LENGTH=16K\nIRAM : ORIGIN=0x40380000, LENGTH=296K\nDRAM : ORIGIN=0x3fc80000, LENGTH=313K\nIROM : ORIGIN=0x42000020, LENGTH=4M\nDROM : ORIGIN=0x3c000020, LENGTH=4M\n}",
        );
        let profile = resolve_profile(
            MemoryProfileArg::Auto,
            Some("riscv32imc-unknown-none-elf"),
            Some(&linker),
        );
        assert_eq!(profile.id, "esp32c3");
    }

    #[test]
    fn auto_detects_rp2350_from_riscv_linker_regions() {
        // Real rp2350-riscv-linker memory.x: the target triple
        // (riscv32imac-*) is shared with other chips, so auto-detection
        // must rely on the linker map (REGION_STACK at the SRAM8 base).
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
    }

    #[test]
    fn auto_detects_rp2350_and_rp2040_from_their_ram_sizes() {
        let rp2350 = parse_memory_x(
            "MEMORY {\nFLASH : ORIGIN = 0x10000000, LENGTH = 8M\nRAM : ORIGIN = 0x20000000, LENGTH = 520K\n}",
        );
        let profile = resolve_profile(
            MemoryProfileArg::Auto,
            Some("thumbv8m.main-none-eabihf"),
            Some(&rp2350),
        );
        assert_eq!(profile.id, "rp2350");

        let rp2040 = parse_memory_x(
            "MEMORY {\nFLASH : ORIGIN = 0x10000000, LENGTH = 2M\nRAM : ORIGIN = 0x20000000, LENGTH = 264K\n}",
        );
        let profile = resolve_profile(
            MemoryProfileArg::Auto,
            Some("thumbv6m-none-eabi"),
            Some(&rp2040),
        );
        assert_eq!(profile.id, "rp2040");
    }

    #[test]
    fn auto_generic_cortex_m_map_stays_cortex_m() {
        let linker = parse_memory_x(
            "MEMORY {\nFLASH : ORIGIN = 0x08000000, LENGTH = 1M\nRAM : ORIGIN = 0x20000000, LENGTH = 256K\n}",
        );
        let profile = resolve_profile(
            MemoryProfileArg::Auto,
            Some("thumbv7em-none-eabihf"),
            Some(&linker),
        );
        assert_eq!(profile.id, "cortex-m");
    }

    #[test]
    fn generic_region_class_recognizes_rp2350_riscv_region_names() {
        assert_eq!(generic_region_class("REGION_STACK"), Some(MemoryClass::Ram));
        assert_eq!(generic_region_class("REGION_HEAP"), Some(MemoryClass::Ram));
        assert_eq!(generic_region_class("REGION_BSS"), Some(MemoryClass::Ram));
        assert_eq!(generic_region_class("REGION_DATA"), Some(MemoryClass::Ram));
        assert_eq!(
            generic_region_class("REGION_TEXT"),
            Some(MemoryClass::Flash)
        );
        assert_eq!(
            generic_region_class("REGION_RODATA"),
            Some(MemoryClass::Flash)
        );
    }

    fn write_profile_file(dir: &std::path::Path, name: &str, content: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn loads_custom_toml_profile() {
        let temp = tempfile::tempdir().unwrap();
        let path = write_profile_file(
            temp.path(),
            "stm32f407.toml",
            r#"
id = "stm32f407-custom"
display_name = "STM32F407 (custom)"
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
        );
        let profile = MemoryProfile::load_from_file(&path).unwrap();
        assert_eq!(profile.id, "stm32f407-custom");
        assert_eq!(profile.display_name, "STM32F407 (custom)");
        assert_eq!(profile.windows.len(), 2);
        assert_eq!(profile.windows[0].start, 0x0800_0000);
        assert_eq!(profile.windows[0].class, MemoryClass::Flash);
        assert!(profile.windows[0].supported_for_capacity);
        assert_eq!(
            profile.windows[1].pool_id.as_deref(),
            Some("stm32f407_sram")
        );
        assert_eq!(profile.ram_pools.len(), 1);
        assert_eq!(profile.ram_pools[0].fixed_capacity_bytes, Some(131072));
        // Empty label falls back to the pool id during validation.
        assert_eq!(profile.ram_pools[0].label, "stm32f407_sram");
    }

    #[test]
    fn loads_custom_json_profile_with_defaults() {
        let temp = tempfile::tempdir().unwrap();
        let path = write_profile_file(
            temp.path(),
            "custom.json",
            r#"{
                "id": "my-chip",
                "windows": [
                    {"name": "RAM", "start": 536870912, "end": 537133056, "class": "ram", "pool_id": "main_sram"}
                ],
                "ram_pools": [
                    {"id": "main_sram", "fixed_capacity_bytes": 262144, "capacity_regions": ["RAM"], "usage_regions": ["RAM"]}
                ],
                "flash_capacity_regions": ["FLASH"]
            }"#,
        );
        let profile = MemoryProfile::load_from_file(&path).unwrap();
        assert_eq!(profile.id, "my-chip");
        assert_eq!(profile.display_name, "my-chip");
        assert_eq!(profile.windows[0].start, 0x2000_0000);
        assert_eq!(profile.windows[0].end, 0x2004_0000);
        assert!(profile.windows[0].supported_for_capacity);
    }

    #[test]
    fn custom_profile_rejects_invalid_definitions() {
        let temp = tempfile::tempdir().unwrap();

        let bad_window = write_profile_file(
            temp.path(),
            "bad-window.toml",
            r#"
id = "bad"
[[windows]]
name = "RAM"
start = 0x2000_0000
end = 0x2000_0000
class = "ram"
"#,
        );
        assert!(MemoryProfile::load_from_file(&bad_window).is_err());

        let dup_pool = write_profile_file(
            temp.path(),
            "dup-pool.toml",
            r#"
id = "dup"
[[ram_pools]]
id = "sram"
[[ram_pools]]
id = "sram"
"#,
        );
        assert!(MemoryProfile::load_from_file(&dup_pool).is_err());

        let empty_id = write_profile_file(temp.path(), "empty.json", r#"{"id": " "}"#);
        assert!(MemoryProfile::load_from_file(&empty_id).is_err());

        let wrong_ext = write_profile_file(temp.path(), "profile.txt", "id = \"x\"\n");
        assert!(MemoryProfile::load_from_file(&wrong_ext).is_err());

        assert!(MemoryProfile::load_from_file(&temp.path().join("missing.toml")).is_err());
    }

    #[test]
    fn generic_cortex_m_does_not_invent_hardware_capacities() {
        let profile = resolve_profile(
            MemoryProfileArg::CortexM,
            Some("thumbv7em-none-eabihf"),
            None,
        );
        assert!(profile.ram_pools.is_empty());
        assert!(profile.windows.is_empty());
    }
}
