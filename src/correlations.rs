use std::{collections::BTreeMap, fs::File, io, path::Path};

use anyhow::{Context, Result};

pub struct Observation {
    pub layout: &'static str,
    pub k: u32,
    pub l: u8,
    pub stage: &'static str,
    pub metric: String,
    pub value: Option<f64>,
}

pub fn write(path: &Path, observations: &[Observation]) -> Result<()> {
    let file = File::create(path).with_context(|| format!("{} の作成", path.display()))?;
    write_table(file, observations).with_context(|| format!("{} の書き出し", path.display()))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Slice<'a> {
    layout: &'a str,
    stage: &'a str,
    metric: &'a str,
    varying: &'a str,
    fixed_parameter: &'a str,
    fixed_value: u32,
}

fn write_table(output: impl io::Write, observations: &[Observation]) -> Result<()> {
    let mut slices = BTreeMap::new();
    for obs in observations {
        let (k, l) = (obs.k, u32::from(obs.l));
        for (varying, coordinate, fixed_parameter, fixed_value) in
            [("k", k, "l", l), ("l", l, "k", k)]
        {
            let key = Slice {
                layout: obs.layout,
                stage: obs.stage,
                metric: &obs.metric,
                varying,
                fixed_parameter,
                fixed_value,
            };
            // 全点欠測の系列も有効ペア数0で残す。
            let pairs = slices.entry(key).or_insert_with(Vec::new);
            if let Some(value) = obs.value.filter(|x| x.is_finite()) {
                pairs.push((f64::from(coordinate), value));
            }
        }
    }
    let mut writer = csv::Writer::from_writer(output);
    writer.write_record([
        "layout",
        "stage",
        "statistic",
        "varying",
        "fixed_parameter",
        "fixed_value",
        "valid_pairs",
        "pearson_r",
        "spearman_rho",
    ])?;
    for (key, pairs) in slices {
        let (x, y): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
        let r = pearson(&x, &y);
        let rho = r.and_then(|_| pearson(&average_ranks(&x), &average_ranks(&y)));
        writer.serialize((
            key.layout,
            key.stage,
            key.metric,
            key.varying,
            key.fixed_parameter,
            key.fixed_value,
            x.len(),
            r,
            rho,
        ))?;
    }
    writer.flush()?;
    Ok(())
}

// 加重統計の丸めだけで定数系列に相関や順位差を付けない。
fn numerically_equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= 64.0 * f64::EPSILON * a.abs().max(b.abs()).max(1.0)
}

fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    if x.len() < 2 {
        return None;
    }
    let normalize = |data: &[f64]| {
        let low = data.iter().copied().fold(f64::INFINITY, f64::min);
        let high = data.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if numerically_equal(low, high) {
            return None;
        }
        // 共通の大きな定数分を先に引くと、ほぼ同値な系列の分散計算で桁を失いにくい。
        let mut scaled: Vec<_> = data.iter().map(|&v| (v - low) / (high - low)).collect();
        let mean = scaled.iter().sum::<f64>() / scaled.len() as f64;
        for value in &mut scaled {
            *value -= mean;
        }
        Some(scaled)
    };
    let (x, y) = (normalize(x)?, normalize(y)?);
    let covariance: f64 = x.iter().zip(&y).map(|(a, b)| a * b).sum();
    let sum_x2: f64 = x.iter().map(|a| a * a).sum();
    let sum_y2: f64 = y.iter().map(|a| a * a).sum();
    Some((covariance / (sum_x2 * sum_y2).sqrt()).clamp(-1.0, 1.0))
}

/// 昇順の1始まり平均順位。同率の判定は各区間の最小値を基準にする。
fn average_ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_unstable_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0.0; order.len()];
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && numerically_equal(values[order[start]], values[order[end]]) {
            end += 1;
        }
        let mean_rank = (start + 1 + end) as f64 / 2.0;
        for &index in &order[start..end] {
            ranks[index] = mean_rank;
        }
        start = end;
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_mean_rank_for_ties() {
        let x = [1., 2., 3., 4.];
        let y = [3., 2., 2., 1.];
        let ranks = average_ranks(&y);
        assert_eq!(ranks, [4., 2.5, 2.5, 1.]);
        let rho = pearson(&average_ranks(&x), &ranks).unwrap();
        assert!((rho + (9.0_f64 / 10.0).sqrt()).abs() < 1e-12);
    }

    #[test]
    fn rejects_numerically_constant_series_and_inadequate_samples() {
        assert_eq!(pearson(&[], &[]), None);
        assert_eq!(pearson(&[1.], &[2.]), None);
        assert_eq!(pearson(&[1., 2.], &[42., 42. + 1e-13]), None);
        assert_eq!(average_ranks(&[42., 42. + 1e-13]), [1.5, 1.5]);
    }

    #[test]
    fn csv_conditions_on_each_parameter_and_counts_valid_pairs() {
        let obs = |k, l, value| Observation {
            layout: "town",
            k,
            l,
            stage: "published",
            metric: "mean".into(),
            value,
        };
        let input = [
            obs(1, 1, Some(10.)),
            obs(2, 1, None),
            obs(3, 1, Some(5.)),
            obs(1, 2, Some(20.)),
            obs(2, 2, Some(f64::NAN)),
            obs(3, 2, Some(5.)),
        ];
        let mut output = Vec::new();
        write_table(&mut output, &input).unwrap();
        let mut csv = csv::Reader::from_reader(output.as_slice());
        let rows: Vec<_> = csv.records().map(|r| r.unwrap()).collect();
        assert_eq!(rows.len(), 5);
        let row = |varying: &str, fixed: &str| {
            rows.iter()
                .find(|r| &r[3] == varying && &r[5] == fixed)
                .unwrap()
        };
        for (varying, fixed, n, correlation) in [
            ("k", "1", "2", "-1.0"),
            ("l", "1", "2", "1.0"),
            ("l", "2", "0", ""),
            ("l", "3", "2", ""),
        ] {
            let record = row(varying, fixed);
            assert_eq!(
                (&record[6], &record[7], &record[8]),
                (n, correlation, correlation)
            );
        }
    }
}
