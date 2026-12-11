use std::path::Path;

use anyhow::{Result, ensure};
use csv::Writer;

use super::measures;
use crate::attributes::AttributeCounts;
use crate::correlations::Observation;
use crate::evaluation::Evaluation;
use crate::utility::NumericStats;

pub(super) fn write(
    dir: &Path,
    results: &[Evaluation],
    population: u64,
    original: &AttributeCounts,
    observations: &mut Vec<Observation>,
) -> Result<()> {
    let mut distribution = Writer::from_path(dir.join("attribute_distribution.csv"))?;
    distribution.write_record([
        "layout",
        "k",
        "l",
        "attribute",
        "category",
        "released_people",
        "count",
        "percent",
        "original_count",
        "original_percent",
        "delta_pp",
    ])?;
    let mut statistics = Writer::from_path(dir.join("attribute_statistics.csv"))?;
    statistics.write_record([
        "layout",
        "k",
        "l",
        "attribute",
        "statistic",
        "value",
        "original_value",
        "delta_from_original",
    ])?;
    let original_license = measures(&NumericStats::from_integer_counts(&original.license));
    let original_email = measures(&NumericStats::from_integer_counts(&original.email));
    for r in results {
        let released = r.published.people;
        for (attribute, counts, baseline, original_stats) in [
            (
                "has_license",
                r.attributes.license.as_slice(),
                original.license.as_slice(),
                &original_license,
            ),
            (
                "email_count",
                r.attributes.email.as_slice(),
                original.email.as_slice(),
                &original_email,
            ),
        ] {
            ensure!(
                baseline.iter().copied().map(u64::from).sum::<u64>() == population
                    && counts.iter().copied().map(u64::from).sum::<u64>() == released,
                "{attribute} の度数と人数が不一致"
            );
            for (category, (&count, &original_count)) in counts.iter().zip(baseline).enumerate() {
                ensure!(
                    count <= original_count,
                    "{attribute} の公開人数が元の度数を超過"
                );
                let percent = (released > 0).then(|| 100.0 * f64::from(count) / released as f64);
                let original_percent = 100.0 * f64::from(original_count) / population as f64;
                distribution.serialize((
                    r.layout,
                    r.k,
                    r.l,
                    attribute,
                    category,
                    released,
                    count,
                    percent,
                    original_count,
                    original_percent,
                    percent.map(|p| p - original_percent),
                ))?;
            }
            for ((name, value), &(_, reference)) in
                measures(&NumericStats::from_integer_counts(counts))
                    .into_iter()
                    .zip(original_stats)
            {
                statistics.serialize((
                    r.layout,
                    r.k,
                    r.l,
                    attribute,
                    name,
                    value,
                    reference,
                    value.zip(reference).map(|(v, b)| v - b),
                ))?;
                observations.push(Observation {
                    layout: r.layout,
                    k: r.k,
                    l: r.l,
                    stage: "published",
                    metric: format!("{attribute}_{name}"),
                    value,
                });
            }
        }
    }
    distribution.flush()?;
    statistics.flush()?;
    Ok(())
}
