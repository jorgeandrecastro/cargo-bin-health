use anyhow::{Context, Result};
use cargo_bin_health::{
    accounting, baseline, cargo_info, cli::Cli, elf, health, memory_profiles, memory_x, report,
};
use clap::Parser;

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error:#}");
        std::process::exit(2);
    }
}

fn run() -> Result<()> {
    // Cargo invokes subcommands as: cargo-bin-health bin-health [OPTIONS].
    let mut args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|argument| argument == "bin-health") {
        args.remove(1);
    }
    let cli = Cli::parse_from(args);
    let context = cargo_info::inspect(&cli).context("Cargo project inspection failed")?;

    let linker_map = memory_x::find_and_parse(
        &context.workspace_root,
        &context.manifest_dir,
        context.metadata.target_directory.as_std_path(),
        &context.binary,
    );
    let profile = match &cli.memory_profile_file {
        Some(path) => memory_profiles::MemoryProfile::load_from_file(path)
            .context("loading custom memory profile failed")?,
        None => memory_profiles::resolve_profile(
            cli.memory_profile,
            cli.target.as_deref(),
            linker_map.as_ref(),
        ),
    };
    let elf_report = elf::inspect(&context.binary, cli.top).context("ELF inspection failed")?;
    let memory_accounting = accounting::analyze(&elf_report, &profile, linker_map.as_ref());
    let diagnostics = health::analyze(&context, &elf_report);

    let mut report = report::Report::new(
        context,
        elf_report,
        profile,
        linker_map,
        memory_accounting,
        diagnostics,
    );

    if let Some(path) = &cli.save_baseline {
        baseline::Baseline::from_report(&report).save(path)?;
        if !cli.json {
            eprintln!("Baseline saved to {}", path.display());
        }
    }
    if let Some(path) = &cli.baseline {
        let saved_baseline = baseline::Baseline::load(path)?;
        report.baseline_comparison = Some(baseline::compare(
            &report,
            &saved_baseline,
            cli.baseline_tolerance_pct,
        )?);
    }

    report::render(&report, &cli)?;

    let baseline_failed = report
        .baseline_comparison
        .as_ref()
        .is_some_and(|comparison| comparison.has_regressions());
    if baseline_failed || (cli.ci && report::thresholds_exceeded(&report, &cli)) {
        std::process::exit(1);
    }
    Ok(())
}
