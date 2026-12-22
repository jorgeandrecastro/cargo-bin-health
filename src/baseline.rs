use crate::report::Report;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub const BASELINE_VERSION: u32 = 1;

/// A snapshot of the metrics worth regression-tracking between builds.
///
/// The file format is deterministic (sorted pool map, no timestamps or
/// absolute paths) so it can be committed to version control and diffed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Baseline {
    pub version: u32,
    pub package: String,
    pub target: String,
    pub profile_id: String,
    pub flash_used_bytes: u64,
    pub ram_used_bytes: u64,
    pub ram_pools: BTreeMap<String, u64>,
    pub top_symbols: Vec<BaselineSymbol>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineSymbol {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricComparison {
    pub metric: String,
    pub baseline_bytes: u64,
    pub current_bytes: u64,
    /// Growth relative to the baseline, or `None` when the baseline was 0
    /// and the current value is not.
    pub growth_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineComparison {
    pub tolerance_pct: f64,
    pub metrics: Vec<MetricComparison>,
    pub regressions: Vec<MetricComparison>,
    pub notes: Vec<String>,
}

impl BaselineComparison {
    pub fn has_regressions(&self) -> bool {
        !self.regressions.is_empty()
    }
}

impl Baseline {
    pub fn from_report(report: &Report) -> Self {
        Self {
            version: BASELINE_VERSION,
            package: report.context.package.clone(),
            target: report.context.target.clone(),
            profile_id: report.accounting.profile_id.clone(),
            flash_used_bytes: report.accounting.flash_used_bytes,
            ram_used_bytes: report.accounting.ram_used_bytes,
            ram_pools: report
                .accounting
                .ram_pools
                .iter()
                .map(|pool| (pool.id.clone(), pool.used_bytes))
                .collect(),
            top_symbols: report
                .elf
                .top_symbols
                .iter()
                .map(|symbol| BaselineSymbol {
                    name: symbol.name.clone(),
                    size: symbol.size,
                })
                .collect(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, format!("{json}\n"))
            .with_context(|| format!("writing baseline to {}", path.display()))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("reading baseline from {}", path.display()))?;
        let baseline: Self = serde_json::from_str(&content)
            .with_context(|| format!("parsing baseline at {}", path.display()))?;
        if baseline.version != BASELINE_VERSION {
            bail!(
                "unsupported baseline version {} at {} (expected {})",
                baseline.version,
                path.display(),
                BASELINE_VERSION
            );
        }
        Ok(baseline)
    }
}

fn is_regression(baseline_bytes: u64, current_bytes: u64, tolerance_pct: f64) -> bool {
    if current_bytes <= baseline_bytes {
        return false;
    }
    if baseline_bytes == 0 {
        return true;
    }
    let growth_pct = (current_bytes - baseline_bytes) as f64 * 100.0 / baseline_bytes as f64;
    growth_pct > tolerance_pct
}

fn growth_pct(baseline_bytes: u64, current_bytes: u64) -> Option<f64> {
    if baseline_bytes == 0 {
        return (current_bytes == 0).then_some(0.0);
    }
    Some((current_bytes as f64 - baseline_bytes as f64) * 100.0 / baseline_bytes as f64)
}

fn check_metric(
    metrics: &mut Vec<MetricComparison>,
    regressions: &mut Vec<MetricComparison>,
    name: &str,
    baseline_bytes: u64,
    current_bytes: u64,
    tolerance_pct: f64,
) {
    let metric = MetricComparison {
        metric: name.to_string(),
        baseline_bytes,
        current_bytes,
        growth_pct: growth_pct(baseline_bytes, current_bytes),
    };
    if is_regression(baseline_bytes, current_bytes, tolerance_pct) {
        regressions.push(metric.clone());
    }
    metrics.push(metric);
}

/// Compare the current report against a baseline. A metric regresses when
/// it grows by strictly more than `tolerance_pct` percent over the baseline
/// (any growth from a zero baseline counts). Symbols that merely drop out
/// of the current top list are noted, not treated as regressions, because
/// the current report does not retain their size.
pub fn compare(
    report: &Report,
    baseline: &Baseline,
    tolerance_pct: f64,
) -> Result<BaselineComparison> {
    if !tolerance_pct.is_finite() || !(0.0..=100.0).contains(&tolerance_pct) {
        bail!("--baseline-tolerance-pct must be between 0 and 100, got {tolerance_pct}");
    }

    let mut notes = Vec::new();
    if baseline.package != report.context.package {
        notes.push(format!(
            "baseline was recorded for package '{}' but the current report is for '{}'",
            baseline.package, report.context.package
        ));
    }
    if baseline.profile_id != report.accounting.profile_id {
        notes.push(format!(
            "baseline profile '{}' differs from current profile '{}'; pool comparison may be misleading",
            baseline.profile_id, report.accounting.profile_id
        ));
    }

    let mut metrics = Vec::new();
    let mut regressions = Vec::new();

    check_metric(
        &mut metrics,
        &mut regressions,
        "flash_used",
        baseline.flash_used_bytes,
        report.accounting.flash_used_bytes,
        tolerance_pct,
    );
    check_metric(
        &mut metrics,
        &mut regressions,
        "ram_used",
        baseline.ram_used_bytes,
        report.accounting.ram_used_bytes,
        tolerance_pct,
    );

    for (pool_id, baseline_used) in &baseline.ram_pools {
        let current_used = report
            .accounting
            .ram_pools
            .iter()
            .find(|pool| &pool.id == pool_id)
            .map(|pool| pool.used_bytes)
            .unwrap_or(0);
        check_metric(
            &mut metrics,
            &mut regressions,
            &format!("ram_pool:{pool_id}"),
            *baseline_used,
            current_used,
            tolerance_pct,
        );
    }
    for pool in &report.accounting.ram_pools {
        if !baseline.ram_pools.contains_key(&pool.id) {
            notes.push(format!(
                "RAM pool '{}' was not present in the baseline",
                pool.id
            ));
            check_metric(
                &mut metrics,
                &mut regressions,
                &format!("ram_pool:{}", pool.id),
                0,
                pool.used_bytes,
                tolerance_pct,
            );
        }
    }

    for baseline_symbol in &baseline.top_symbols {
        match report
            .elf
            .top_symbols
            .iter()
            .find(|symbol| symbol.name == baseline_symbol.name)
        {
            Some(current_symbol) => check_metric(
                &mut metrics,
                &mut regressions,
                &format!("symbol:{}", baseline_symbol.name),
                baseline_symbol.size,
                current_symbol.size,
                tolerance_pct,
            ),
            None => notes.push(format!(
                "symbol '{}' is no longer in the current top symbols",
                baseline_symbol.name
            )),
        }
    }

    Ok(BaselineComparison {
        tolerance_pct,
        metrics,
        regressions,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_is_strictly_above_tolerance() {
        assert!(!is_regression(100, 100, 0.0));
        assert!(!is_regression(100, 90, 0.0));
        assert!(is_regression(100, 101, 0.0));
        assert!(!is_regression(100, 105, 5.0));
        assert!(is_regression(100, 106, 5.0));
        assert!(is_regression(0, 1, 100.0));
        assert!(!is_regression(0, 0, 0.0));
    }

    #[test]
    fn growth_pct_handles_zero_baseline() {
        assert_eq!(growth_pct(0, 0), Some(0.0));
        assert_eq!(growth_pct(0, 5), None);
        assert_eq!(growth_pct(100, 110), Some(10.0));
        assert_eq!(growth_pct(100, 50), Some(-50.0));
    }
}
