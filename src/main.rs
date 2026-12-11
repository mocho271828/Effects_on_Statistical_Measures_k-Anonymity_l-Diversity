mod attributes;
mod correlations;
mod evaluation;
mod output;
mod population;
mod utility;

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::Parser;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

#[derive(Parser)]
#[command(about = "架空人口を生成し、k匿名性・l多様性と統計値の関係を集計する")]
struct Args {
    #[arg(long, default_value_t = 50_000_000, value_parser = clap::value_parser!(u32).range(1..))]
    people: u32,
    #[arg(long, default_value_t = 2026)]
    seed: u64,
    /// 実験結果を保存する新しいディレクトリ
    #[arg(long)]
    output: PathBuf,
}

// 各行は年齢層ごとのコード1～5の百分率。コード0には残りを割り当てる。
const HEALTH_WEIGHTS: [[u8; 5]; 5] = [
    [10, 1, 7, 4, 2],
    [15, 2, 8, 5, 3],
    [20, 4, 9, 6, 3],
    [24, 6, 10, 6, 4],
    [26, 12, 10, 6, 4],
];

fn health_lookup() -> [[u8; 100]; 5] {
    HEALTH_WEIGHTS.map(|weights| {
        let mut codes = [0; 100];
        let mut start = 0;
        for (code, weight) in weights.into_iter().enumerate() {
            let end = start + usize::from(weight);
            codes[start..end].fill(code as u8 + 1);
            start = end;
        }
        codes
    })
}

fn age_band(age: u8) -> usize {
    match age {
        ..=29 => 0,
        30..=44 => 1,
        45..=59 => 2,
        60..=62 => 3,
        _ => 4,
    }
}

fn run(args: Args) -> Result<()> {
    let parent = args
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    ensure!(
        !args.output.try_exists()?,
        "出力先は既に存在します: {}",
        args.output.display()
    );
    let staging = tempfile::Builder::new()
        .prefix(".anonymization-")
        .tempdir_in(parent)?;
    let raw = File::create(staging.path().join("population.csv.zst"))?;
    let encoder = zstd::Encoder::new(raw, 1)?;
    let mut writer = BufWriter::with_capacity(1 << 20, encoder);
    writeln!(writer, "age,sex,town,health,has_license,email_count")?;
    let mut histogram =
        vec![evaluation::CellCounts::default(); population::TOWN_COUNT as usize * 100];
    let mut health_rng = ChaCha8Rng::seed_from_u64(args.seed);
    health_rng.set_stream(5);
    let codes = health_lookup();
    let mut original = utility::Utility::default();
    let mut original_attributes = attributes::AttributeCounts::default();
    let mut age_counts = [[0u32; 6]; 50];
    eprintln!("架空人口 {} 人を生成中", args.people);
    population::generate(args.people, args.seed, |p| -> std::io::Result<()> {
        let health = codes[age_band(p.age)][health_rng.random_range(0..100)];
        writeln!(
            writer,
            "{},{},{},{},{},{}",
            p.age, p.sex, p.town, health, p.has_license, p.email_count
        )?;
        let age_offset = usize::from(p.age - population::MIN_AGE);
        let cell = p.town as usize * 100 + age_offset * 2 + usize::from(p.sex);
        histogram[cell].observe(health, p.has_license, p.email_count);
        original_attributes.observe(p.has_license, p.email_count);
        age_counts[age_offset][usize::from(health)] += 1;
        Ok(())
    })?;
    writer.into_inner().map_err(|e| e.into_error())?.finish()?;
    for (offset, counts) in age_counts.into_iter().enumerate() {
        let age = population::MIN_AGE + offset as u8;
        original.observe(age, age, counts);
    }
    let baseline = original.finish();
    ensure!(
        baseline.people == u64::from(args.people),
        "生成件数が一致しません"
    );
    eprintln!("同じ人口を用いて匿名化条件を比較中");
    let results = evaluation::evaluate(&histogram);
    output::write(
        staging.path(),
        &results,
        &baseline,
        args.seed,
        &original_attributes,
    )?;
    // 同名の既存結果を置き換えず、計算が完了してから成果物を配置する。
    fs::create_dir(&args.output).context("結果ディレクトリを確保できません")?;
    for entry in fs::read_dir(staging.path())? {
        let entry = entry?;
        fs::rename(entry.path(), args.output.join(entry.file_name()))?;
    }
    eprintln!(
        "{} 条件の結果を保存: {}",
        results.len(),
        args.output.display()
    );
    Ok(())
}

fn main() -> Result<()> {
    run(Args::parse())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_probabilities_and_age_boundaries_match_model() {
        let codes = health_lookup();
        assert_eq!(
            [15, 29, 30, 44, 45, 59, 60, 62, 63, 64].map(age_band),
            [0, 0, 1, 1, 2, 2, 3, 3, 4, 4]
        );
        for (band, row) in codes.iter().enumerate() {
            for code in 1..=5 {
                assert_eq!(
                    row.iter().filter(|&&c| c == code).count(),
                    HEALTH_WEIGHTS[band][usize::from(code - 1)] as usize
                );
            }
        }
    }
}
