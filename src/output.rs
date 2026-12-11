use std::fs::File;
use std::path::Path;

use anyhow::{Result, ensure};
use csv::Writer;
use serde_json::json;

use crate::attributes::AttributeCounts;
use crate::correlations::{self, Observation};
use crate::evaluation::Evaluation;
use crate::utility::{NumericStats, UtilityResult};

mod attributes;

fn measures(s: &NumericStats) -> [(&'static str, Option<f64>); 25] {
    [
        ("mean", s.mean),
        ("median", s.median),
        ("mode", s.mode),
        ("variance", s.variance),
        ("sd", s.sd),
        ("q1", s.q1),
        ("q3", s.q3),
        ("iqr", s.iqr),
        ("quartile_deviation", s.quartile_deviation),
        ("min", s.min),
        ("max", s.max),
        ("range", s.range),
        ("p01", s.p01),
        ("p05", s.p05),
        ("p10", s.p10),
        ("p90", s.p90),
        ("p95", s.p95),
        ("p99", s.p99),
        ("p90_p10", s.p90_p10),
        ("mad", s.mad),
        ("mean_abs_dev", s.mean_abs_dev),
        ("cv_pct", s.cv_pct),
        ("skewness", s.skewness),
        ("excess_kurtosis", s.excess_kurtosis),
        ("entropy_bits", s.entropy_bits),
    ]
}

fn cell<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(String::new, |v| v.to_string())
}

fn validate(r: &Evaluation, original: &UtilityResult) -> Result<()> {
    let u = &r.published;
    ensure!(
        u.people + r.suppressed_people == original.people,
        "公開・抑制人数の合計が不一致"
    );
    ensure!(
        u.category_counts == r.retained_exact.category_counts,
        "区間化でカテゴリ度数が変化"
    );
    ensure!(
        u.category_counts.iter().sum::<u64>() == u.people,
        "カテゴリ別人数の合計が不一致"
    );
    ensure!(
        u.category_counts
            .iter()
            .zip(original.category_counts)
            .all(|(a, b)| *a <= b),
        "元データより多いカテゴリがあります"
    );
    if r.released_groups > 0 {
        ensure!(
            r.min_group_size.is_some_and(|n| n >= r.k) && r.min_diversity.is_some_and(|n| n >= r.l),
            "公開条件が未達"
        );
    } else {
        ensure!(
            u.people == 0 && r.min_group_size.is_none() && r.min_diversity.is_none(),
            "空の公開結果が不整合"
        );
    }
    if (r.k, r.l) == (1, 1) {
        ensure!(
            u.category_counts == original.category_counts,
            "無抑制条件で人数が不一致"
        );
    }
    if r.suppressed_people == 0 {
        ensure!(
            measures(&r.retained_exact.age_stats) == measures(&original.age_stats),
            "全員採用時の元年齢統計が不一致"
        );
    }
    Ok(())
}

pub fn write(
    dir: &Path,
    results: &[Evaluation],
    base: &UtilityResult,
    seed: u64,
    original_attributes: &AttributeCounts,
) -> Result<()> {
    let original_stats = measures(&base.age_stats);
    let mut summary = Writer::from_path(dir.join("summary.csv"))?;
    let mut header = vec![
        "layout",
        "k",
        "l",
        "released_people",
        "suppressed_people",
        "released_groups",
        "min_group_size",
        "min_diversity",
        "category0",
        "category1",
        "category2",
        "category3",
        "category4",
        "category5",
        "mean_age",
        "age_sd",
        "rare_pct",
        "age63plus_people",
        "age63plus_rare_pct",
        "retained_mean_age",
        "retained_age_sd",
        "retained_age63plus_people",
        "retained_age63plus_rare_pct",
        "retention_pct",
    ];
    header.extend(
        original_stats
            .iter()
            .map(|&(name, _)| name)
            .filter(|&name| name != "mean" && name != "sd"),
    );
    summary.write_record(header)?;
    let mut stats = Writer::from_path(dir.join("age_statistics.csv"))?;
    stats.write_record([
        "layout",
        "k",
        "l",
        "stage",
        "statistic",
        "value",
        "delta_from_original",
    ])?;
    let mut observations = Vec::new();
    for r in results {
        validate(r, base)?;
        let u = &r.published;
        let exact = &r.retained_exact;
        let retention = 100.0 * u.people as f64 / base.people as f64;
        let mut row = vec![
            r.layout.to_owned(),
            r.k.to_string(),
            r.l.to_string(),
            u.people.to_string(),
            r.suppressed_people.to_string(),
            r.released_groups.to_string(),
            cell(r.min_group_size),
            cell(r.min_diversity),
        ];
        row.extend(u.category_counts.map(|c| c.to_string()));
        row.extend(
            [
                u.mean_age,
                u.age_sd,
                u.rare_pct,
                Some(u.age63plus_people),
                u.age63plus_rare_pct,
                exact.mean_age,
                exact.age_sd,
                Some(exact.age63plus_people),
                exact.age63plus_rare_pct,
                Some(retention),
            ]
            .map(cell),
        );
        row.extend(
            measures(&u.age_stats)
                .into_iter()
                .filter(|&(name, _)| name != "mean" && name != "sd")
                .map(|(_, v)| cell(v)),
        );
        summary.write_record(row)?;
        for (stage, data) in [("published", u), ("retained_exact", exact)] {
            let mut record = |metric: &str, value: Option<f64>| {
                observations.push(Observation {
                    layout: r.layout,
                    k: r.k,
                    l: r.l,
                    stage,
                    metric: metric.to_owned(),
                    value,
                })
            };
            for ((name, value), (_, reference)) in
                measures(&data.age_stats).into_iter().zip(original_stats)
            {
                let delta = value.zip(reference).map(|(v, b)| v - b);
                stats.serialize((r.layout, r.k, r.l, stage, name, value, delta))?;
                record(name, value);
            }
            for (name, value) in [
                ("rare_pct", data.rare_pct),
                ("age63plus_people", Some(data.age63plus_people)),
                ("age63plus_rare_pct", data.age63plus_rare_pct),
            ] {
                record(name, value);
            }
            if stage == "published" {
                record("released_people", Some(data.people as f64));
                record("retention_pct", Some(retention));
                record("released_groups", Some(r.released_groups as f64));
            }
        }
    }
    summary.flush()?;
    stats.flush()?;
    attributes::write(
        dir,
        results,
        base.people,
        original_attributes,
        &mut observations,
    )?;
    correlations::write(&dir.join("correlations.csv"), &observations)?;
    let manifest = json!({
        "population_size":base.people, "seed":seed, "conditions":results.len(),
        "k":{"min":1,"max":25,"step":1}, "l":{"min":1,"max":6,"step":1},
        "layouts":["town_age1","town_age5","municipality_age5"],
        "original":base, "health_age_bands":[[15,29],[30,44],[45,59],[60,62],[63,64]],
        "percent_weights_codes_1_through_5":crate::HEALTH_WEIGHTS,
        "towns":crate::population::TOWN_COUNT,"towns_per_municipality":crate::population::TOWNS_PER_MUNICIPALITY,
        "rare_code":2, "age_statistics":original_stats.len(),
        "analysis_attributes": {
            "has_license": {"uniform_integers_inclusive":[0,1], "original_counts":original_attributes.license},
            "email_count": {"uniform_integers_inclusive":[0,4], "original_counts":original_attributes.email},
            "independent_draws":true, "used_for_grouping_or_diversity":false
        },
    });
    serde_json::to_writer_pretty(File::create(dir.join("manifest.json"))?, &manifest)?;
    Ok(())
}
