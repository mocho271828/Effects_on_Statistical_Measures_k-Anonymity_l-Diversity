use serde::Serialize;

const OLDER_AGE: u8 = 63;
const MIDPOINT_BINS: usize = 2 * u8::MAX as usize + 1;

pub struct Utility {
    category_counts: [u64; 6],
    // 中点を2倍にすれば、偶数幅の区間も半端を落とさず整数で集計できる。
    midpoint_counts: [u64; MIDPOINT_BINS],
    older_people: f64,
    older_rare: f64,
}

impl Default for Utility {
    fn default() -> Self {
        Self {
            category_counts: [0; 6],
            midpoint_counts: [0; MIDPOINT_BINS],
            older_people: 0.0,
            older_rare: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct NumericStats {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub range: Option<f64>,
    pub mode: Option<f64>,
    pub mean: Option<f64>,
    pub variance: Option<f64>,
    pub sd: Option<f64>,
    pub q1: Option<f64>,
    pub median: Option<f64>,
    pub q3: Option<f64>,
    pub iqr: Option<f64>,
    pub quartile_deviation: Option<f64>,
    pub p01: Option<f64>,
    pub p05: Option<f64>,
    pub p10: Option<f64>,
    pub p90: Option<f64>,
    pub p95: Option<f64>,
    pub p99: Option<f64>,
    pub p90_p10: Option<f64>,
    pub mad: Option<f64>,
    pub mean_abs_dev: Option<f64>,
    pub cv_pct: Option<f64>,
    pub skewness: Option<f64>,
    pub excess_kurtosis: Option<f64>,
    pub entropy_bits: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct UtilityResult {
    pub people: u64,
    pub category_counts: [u64; 6],
    pub mean_age: Option<f64>,
    pub age_sd: Option<f64>,
    pub age_stats: NumericStats,
    pub rare_pct: Option<f64>,
    pub age63plus_people: f64,
    pub age63plus_rare_pct: Option<f64>,
}

impl Utility {
    /// 公開年齢区間の両端は含む。counts は各機微カテゴリの人数。
    pub fn observe(&mut self, age_low: u8, age_high: u8, counts: [u32; 6]) {
        assert!(age_low <= age_high, "年齢区間の順序が不正です");
        let counts = counts.map(u64::from);
        let people: u64 = counts.iter().sum();
        for (total, count) in self.category_counts.iter_mut().zip(counts) {
            *total += count;
        }
        self.midpoint_counts[usize::from(age_low) + usize::from(age_high)] += people;

        if age_high >= OLDER_AGE {
            // 境界をまたぐ区間では、各機微カテゴリの中で各歳を等確率とする。
            let eligible_ages = f64::from(age_high - age_low.max(OLDER_AGE)) + 1.0;
            let interval_ages = f64::from(age_high - age_low) + 1.0;
            let fraction = eligible_ages / interval_ages;
            self.older_people += people as f64 * fraction;
            self.older_rare += counts[2] as f64 * fraction;
        }
    }

    pub fn finish(&self) -> UtilityResult {
        let people: u64 = self.category_counts.iter().sum();
        let age_stats = NumericStats::from_histogram(self.midpoint_counts.iter().copied(), 0.5);
        UtilityResult {
            people,
            category_counts: self.category_counts,
            mean_age: age_stats.mean,
            age_sd: age_stats.sd,
            age_stats,
            rare_pct: (people > 0).then(|| 100.0 * self.category_counts[2] as f64 / people as f64),
            age63plus_people: self.older_people,
            age63plus_rare_pct: (self.older_people > 0.0)
                .then(|| 100.0 * self.older_rare / self.older_people),
        }
    }
}

impl NumericStats {
    /// 各要素をその添字（整数値）の度数として扱う。
    pub fn from_integer_counts(counts: &[u32]) -> Self {
        Self::from_histogram(counts.iter().copied().map(u64::from), 1.0)
    }

    fn from_histogram(counts: impl Iterator<Item = u64>, bin_width: f64) -> Self {
        let values: Vec<(f64, u64)> = counts
            .enumerate()
            .filter(|&(_, count)| count > 0)
            .map(|(index, count)| (index as f64 * bin_width, count))
            .collect();
        if values.is_empty() {
            return Self::default();
        }
        let people: u64 = values.iter().map(|&(_, count)| count).sum();
        let min = values[0].0;
        let max = values[values.len() - 1].0;
        // 同率の最頻値には小さい値を採用する。
        let mode = values.iter().rev().max_by_key(|entry| entry.1).unwrap().0;
        let n = people as f64;
        let mean = values
            .iter()
            .map(|&(value, count)| value * count as f64)
            .sum::<f64>()
            / n;
        let quantile = |percent| weighted_quantile(&values, people, percent);
        let (q1, median, q3) = (quantile(25), quantile(50), quantile(75));
        let (p10, p90) = (quantile(10), quantile(90));

        let mut abs_deviations = Vec::with_capacity(values.len());
        let (mut mean_abs_dev, mut variance, mut moment3, mut moment4) = (0.0, 0.0, 0.0, 0.0);
        let mut entropy_bits = 0.0;
        for &(value, count) in &values {
            let weight = count as f64 / n;
            let delta = value - mean;
            let delta2 = delta * delta;
            mean_abs_dev += weight * delta.abs();
            variance += weight * delta2;
            moment3 += weight * delta2 * delta;
            moment4 += weight * delta2 * delta2;
            entropy_bits -= weight * weight.log2();
            abs_deviations.push(((value - median).abs(), count));
        }
        abs_deviations.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let sd = variance.sqrt();
        Self {
            min: Some(min),
            max: Some(max),
            range: Some(max - min),
            mode: Some(mode),
            mean: Some(mean),
            variance: Some(variance),
            sd: Some(sd),
            q1: Some(q1),
            median: Some(median),
            q3: Some(q3),
            iqr: Some(q3 - q1),
            quartile_deviation: Some((q3 - q1) / 2.0),
            p01: Some(quantile(1)),
            p05: Some(quantile(5)),
            p10: Some(p10),
            p90: Some(p90),
            p95: Some(quantile(95)),
            p99: Some(quantile(99)),
            p90_p10: Some(p90 - p10),
            mad: Some(weighted_quantile(&abs_deviations, people, 50)),
            mean_abs_dev: Some(mean_abs_dev),
            cv_pct: (mean != 0.0).then(|| 100.0 * sd / mean),
            skewness: (sd > 0.0).then(|| moment3 / (variance * sd)),
            excess_kurtosis: (sd > 0.0).then(|| moment4 / (variance * variance) - 3.0),
            entropy_bits: Some(entropy_bits),
        }
    }
}

/// R-7 のゼロ起点順位 (N−1)p の前後2人を度数から引き、線形補間する。
fn weighted_quantile(sorted: &[(f64, u64)], people: u64, percent: u8) -> f64 {
    let rank_times_100 = u128::from(people - 1) * u128::from(percent);
    let lower_rank = (rank_times_100 / 100) as u64;
    let upper_rank = rank_times_100.div_ceil(100) as u64;
    let fraction = (rank_times_100 % 100) as f64 / 100.0;
    let mut cumulative = 0;
    let mut lower_value = sorted[0].0;
    for &(value, count) in sorted {
        let next = cumulative + count;
        if cumulative <= lower_rank && lower_rank < next {
            lower_value = value;
        }
        if upper_rank < next {
            return lower_value + (value - lower_value) * fraction;
        }
        cumulative = next;
    }
    unreachable!("度数分布に要求順位が存在しません");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-10, "{actual} != {expected}");
    }

    #[test]
    fn binary_and_email_histograms_use_the_integer_values_and_people_as_weights() {
        let binary = NumericStats::from_integer_counts(&[1, 3]);
        assert_eq!(binary.mean, Some(0.75));
        assert_eq!(binary.variance, Some(0.1875));
        assert_eq!(binary.mode, Some(1.0));
        assert_eq!(binary.q1, Some(0.75));
        let email = NumericStats::from_integer_counts(&[1, 0, 2, 0, 1]);
        assert_eq!(email.mean, Some(2.0));
        assert_eq!(email.variance, Some(2.0));
        assert_eq!(email.q1, Some(1.5));
        assert_eq!(email.q3, Some(2.5));
        assert_eq!(email.entropy_bits, Some(1.5));
    }

    #[test]
    fn integer_histograms_handle_mode_ties_and_undefined_metrics() {
        let tie = NumericStats::from_integer_counts(&[1, 1]);
        assert_eq!(tie.mode, Some(0.0));
        assert_eq!(tie.median, Some(0.5));
        let zero = NumericStats::from_integer_counts(&[3, 0, 0, 0, 0]);
        assert_eq!(zero.variance, Some(0.0));
        assert_eq!(zero.cv_pct, None);
        assert_eq!(zero.skewness, None);
        assert_eq!(zero.excess_kurtosis, None);
        let empty = NumericStats::from_integer_counts(&[0; 5]);
        assert_eq!(empty.mean, None);
        assert_eq!(empty.median, None);
    }

    #[test]
    fn exact_ages_are_weighted_by_people() {
        let mut utility = Utility::default();
        utility.observe(61, 61, [1, 0, 1, 0, 0, 0]);
        utility.observe(65, 65, [0, 1, 1, 1, 1, 2]);
        let result = utility.finish();
        assert_eq!(result.people, 8);
        assert_eq!(result.category_counts, [1, 1, 2, 1, 1, 2]);
        close(result.mean_age.unwrap(), 64.0);
        close(result.age_sd.unwrap(), 3.0_f64.sqrt());
        close(result.rare_pct.unwrap(), 25.0);
        close(result.age63plus_people, 6.0);
        close(result.age63plus_rare_pct.unwrap(), 100.0 / 6.0);
    }

    #[test]
    fn boundary_class_splits_each_category_evenly_over_integer_ages() {
        let mut utility = Utility::default();
        utility.observe(55, 59, [0, 0, 7, 0, 0, 0]);
        utility.observe(60, 64, [4, 2, 1, 0, 0, 0]);
        let result = utility.finish();
        close(result.mean_age.unwrap(), 59.5);
        close(result.age_sd.unwrap(), 2.5);
        close(result.age63plus_people, 2.8);
        close(result.age63plus_rare_pct.unwrap(), 100.0 / 7.0);
    }

    #[test]
    fn empty_denominators_remain_undefined() {
        let mut utility = Utility::default();
        let empty = utility.finish();
        assert_eq!(empty.people, 0);
        assert_eq!(empty.mean_age, None);
        assert_eq!(empty.age_sd, None);
        assert_eq!(empty.rare_pct, None);
        assert_eq!(empty.age63plus_rare_pct, None);
        utility.observe(57, 58, [1, 1, 0, 0, 0, 0]);
        let young = utility.finish();
        assert_eq!(young.mean_age, Some(57.5));
        assert_eq!(young.age_sd, Some(0.0));
        assert_eq!(young.rare_pct, Some(0.0));
        assert_eq!(young.age63plus_people, 0.0);
        assert_eq!(young.age63plus_rare_pct, None);
        assert_eq!(empty.age_stats.median, None);
        assert_eq!(young.age_stats.skewness, None);
        assert_eq!(young.age_stats.excess_kurtosis, None);
        assert_eq!(young.age_stats.cv_pct, Some(0.0));
        assert_eq!(young.age_stats.entropy_bits, Some(0.0));
    }

    #[test]
    fn ordered_four_person_example_matches_all_age_statistics() {
        // 並べた年齢は 20, 21, 21, 23。中心モーメントは順に 19/16, 27/32, 757/256。
        let mut utility = Utility::default();
        utility.observe(23, 23, [1, 0, 0, 0, 0, 0]);
        utility.observe(21, 21, [0, 0, 0, 0, 2, 0]);
        utility.observe(20, 20, [0, 1, 0, 0, 0, 0]);
        let stats = utility.finish().age_stats;
        let variance: f64 = 19.0 / 16.0;
        let sd = variance.sqrt();
        for (actual, expected) in [
            (stats.min, 20.0),
            (stats.max, 23.0),
            (stats.range, 3.0),
            (stats.mode, 21.0),
            (stats.mean, 21.25),
            (stats.variance, variance),
            (stats.sd, sd),
            (stats.q1, 20.75),
            (stats.median, 21.0),
            (stats.q3, 21.5),
            (stats.iqr, 0.75),
            (stats.quartile_deviation, 0.375),
            (stats.p01, 20.03),
            (stats.p05, 20.15),
            (stats.p10, 20.3),
            (stats.p90, 22.4),
            (stats.p95, 22.7),
            (stats.p99, 22.94),
            (stats.p90_p10, 2.1),
            (stats.mad, 0.5),
            (stats.mean_abs_dev, 0.875),
            (stats.cv_pct, sd / 21.25 * 100.0),
            (stats.skewness, (27.0 / 32.0) / sd.powi(3)),
            (
                stats.excess_kurtosis,
                (757.0 / 256.0) / variance.powi(2) - 3.0,
            ),
            (stats.entropy_bits, 1.5),
        ] {
            close(actual.unwrap(), expected);
        }
    }

    #[test]
    fn half_year_midpoints_are_preserved_and_mode_ties_choose_youngest() {
        let mut utility = Utility::default();
        utility.observe(62, 63, [0, 0, 0, 0, 1, 0]);
        utility.observe(15, 15, [0, 0, 0, 0, 1, 0]);
        let stats = utility.finish().age_stats;
        assert_eq!(stats.mode, Some(15.0));
        assert_eq!(stats.max, Some(62.5));
        assert_eq!(stats.mean, Some(38.75));
        assert_eq!(stats.median, Some(38.75));
        assert_eq!(stats.mad, Some(23.75));
    }
}
