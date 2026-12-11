use crate::attributes::AttributeCounts;
use crate::population::{MAX_AGE, MIN_AGE, TOWNS_PER_MUNICIPALITY};
use crate::utility::{Utility, UtilityResult};

const AGES: usize = (MAX_AGE - MIN_AGE + 1) as usize;
const SEXES: usize = 2;
const CELLS_PER_TOWN: usize = AGES * SEXES;
const MAX_K: usize = 25;
const CATEGORIES: usize = 6;
type Counts = [u32; CATEGORIES];

#[derive(Clone, Copy, Default)]
pub struct CellCounts {
    health: Counts,
    attributes: AttributeCounts,
}

impl CellCounts {
    pub fn observe(&mut self, health: u8, has_license: u8, email_count: u8) {
        self.health[usize::from(health)] += 1;
        self.attributes.observe(has_license, email_count);
    }

    fn merge(&mut self, other: &Self) {
        add_counts(&mut self.health, other.health);
        self.attributes.merge(&other.attributes);
    }
}

pub struct Evaluation {
    pub layout: &'static str,
    pub k: u32,
    pub l: u8,
    pub released_groups: u64,
    pub suppressed_people: u64,
    pub min_group_size: Option<u32>,
    pub min_diversity: Option<u8>,
    pub published: UtilityResult,
    pub retained_exact: UtilityResult,
    pub attributes: AttributeCounts,
}

// 同値類を (人数の上限25, 機微属性の種類数) の組で分類する。
// 閾値ごとの集計時は、この区分を丸ごと採用または除外できる。
struct Bucket {
    groups: u64,
    people: u64,
    min_group_size: u32,
    min_diversity: u8,
    counts_by_age: [Counts; AGES],
    attributes: AttributeCounts,
}

impl Bucket {
    fn empty() -> Self {
        Self {
            groups: 0,
            people: 0,
            min_group_size: u32::MAX,
            min_diversity: u8::MAX,
            counts_by_age: [[0; CATEGORIES]; AGES],
            attributes: AttributeCounts::default(),
        }
    }

    fn merge(&mut self, other: &Self) {
        self.groups += other.groups;
        self.people += other.people;
        self.min_group_size = self.min_group_size.min(other.min_group_size);
        self.min_diversity = self.min_diversity.min(other.min_diversity);
        self.attributes.merge(&other.attributes);
        for (sum, &counts) in self.counts_by_age.iter_mut().zip(&other.counts_by_age) {
            add_counts(sum, counts);
        }
    }

    fn finish(
        &self,
        layout: &'static str,
        age_width: usize,
        k: usize,
        l: usize,
        total: u64,
    ) -> Evaluation {
        let mut published = Utility::default();
        let mut retained_exact = Utility::default();
        // 採用された同値類の構成員だけを用い、同じ母数を公開年齢と元の各歳で評価する。
        for (band, counts) in self.counts_by_age.chunks_exact(age_width).enumerate() {
            let low = MIN_AGE + (band * age_width) as u8;
            let mut band_counts = [0; CATEGORIES];
            for (offset, &exact_counts) in counts.iter().enumerate() {
                let age = low + offset as u8;
                retained_exact.observe(age, age, exact_counts);
                add_counts(&mut band_counts, exact_counts);
            }
            published.observe(low, low + age_width as u8 - 1, band_counts);
        }
        Evaluation {
            layout,
            k: k as u32,
            l: l as u8,
            released_groups: self.groups,
            suppressed_people: total - self.people,
            min_group_size: (self.groups > 0).then_some(self.min_group_size),
            min_diversity: (self.groups > 0).then_some(self.min_diversity),
            published: published.finish(),
            retained_exact: retained_exact.finish(),
            attributes: self.attributes,
        }
    }
}

fn add_counts(total: &mut Counts, counts: Counts) {
    for (sum, count) in total.iter_mut().zip(counts) {
        *sum += count;
    }
}

fn classify_groups(
    histogram: &[CellCounts],
    towns_per_region: usize,
    age_width: usize,
) -> Vec<Bucket> {
    let mut buckets: Vec<_> = (0..MAX_K * CATEGORIES).map(|_| Bucket::empty()).collect();
    for region in histogram.chunks(CELLS_PER_TOWN * towns_per_region) {
        let mut region_counts = [CellCounts::default(); CELLS_PER_TOWN];
        for town in region.as_chunks::<CELLS_PER_TOWN>().0 {
            for (sum, counts) in region_counts.iter_mut().zip(town) {
                sum.merge(counts);
            }
        }
        for (band_index, band) in region_counts.chunks_exact(age_width * SEXES).enumerate() {
            for sex in 0..SEXES {
                let counts_by_age = band[sex..].iter().step_by(SEXES);
                let mut totals = [0; CATEGORIES];
                for counts in counts_by_age.clone() {
                    add_counts(&mut totals, counts.health);
                }
                let size: u32 = totals.iter().sum();
                if size == 0 {
                    continue;
                }
                let diversity = totals.iter().filter(|&&n| n > 0).count();
                let size_band = (size as usize).min(MAX_K);
                let bucket = &mut buckets[(size_band - 1) * CATEGORIES + diversity - 1];
                bucket.groups += 1;
                bucket.people += u64::from(size);
                bucket.min_group_size = bucket.min_group_size.min(size);
                bucket.min_diversity = diversity as u8;
                let first = band_index * age_width;
                for (sum, counts) in bucket.counts_by_age[first..].iter_mut().zip(counts_by_age) {
                    add_counts(sum, counts.health);
                    bucket.attributes.merge(&counts.attributes);
                }
            }
        }
    }
    buckets
}

/// 町域・各歳・性別順のセルを、機微属性の種類数と人数で採否判定する。
/// 生成器と同じく総人数は u32 の範囲内とする。
pub fn evaluate(histogram: &[CellCounts]) -> Vec<Evaluation> {
    assert!(histogram.len().is_multiple_of(CELLS_PER_TOWN));
    let layouts = [
        ("town_age1", 1, 1),
        ("town_age5", 1, 5),
        ("municipality_age5", TOWNS_PER_MUNICIPALITY as usize, 5),
    ];
    let mut results = Vec::with_capacity(layouts.len() * MAX_K * CATEGORIES);
    for (layout, towns_per_region, age_width) in layouts {
        let buckets = classify_groups(histogram, towns_per_region, age_width);
        let total = buckets.iter().map(|bucket| bucket.people).sum();
        for k in 1..=MAX_K {
            for l in 1..=CATEGORIES {
                let mut retained = Bucket::empty();
                for size_band in &buckets.as_chunks::<CATEGORIES>().0[k - 1..] {
                    for bucket in &size_band[l - 1..] {
                        if bucket.groups > 0 {
                            retained.merge(bucket);
                        }
                    }
                }
                results.push(retained.finish(layout, age_width, k, l, total));
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<CellCounts> {
        let mut hist = vec![CellCounts::default(); 65 * CELLS_PER_TOWN];
        for (town, age, sex, health, license, email, people) in [
            (0, 15, 0, 0, 1, 0, 4),
            (0, 19, 0, 1, 0, 4, 1),
            (0, 20, 0, 2, 0, 1, 5),
            (0, 19, 1, 2, 1, 2, 3),
            (63, 15, 0, 2, 1, 3, 5),
            (64, 15, 0, 2, 0, 4, 1),
        ] {
            let cell = &mut hist[town * CELLS_PER_TOWN + (age - MIN_AGE as usize) * SEXES + sex];
            for _ in 0..people {
                cell.observe(health, license, email);
            }
        }
        hist
    }

    #[test]
    fn distinguishes_age_sex_town_and_municipality_boundaries() {
        let results = evaluate(&fixture());
        let get = |layout, k, l| {
            results
                .iter()
                .find(|r| r.layout == layout && r.k == k && r.l == l)
                .unwrap()
        };
        assert_eq!(results.len(), 450);
        for (layout, k, l, groups, suppressed, min_size, min_diversity) in [
            ("town_age1", 1, 1, 6, 0, Some(1), Some(1)),
            ("town_age1", 5, 1, 2, 9, Some(5), Some(1)),
            ("town_age1", 5, 2, 0, 19, None, None),
            ("town_age5", 5, 2, 1, 14, Some(5), Some(2)),
            ("town_age5", 5, 3, 0, 19, None, None),
            ("municipality_age5", 10, 3, 1, 9, Some(10), Some(3)),
            ("municipality_age5", 20, 1, 0, 19, None, None),
        ] {
            let result = get(layout, k, l);
            assert_eq!(
                (
                    result.released_groups,
                    result.suppressed_people,
                    result.min_group_size,
                    result.min_diversity
                ),
                (groups, suppressed, min_size, min_diversity),
                "{layout} k={k} l={l}"
            );
        }
        for result in &results {
            assert_eq!(result.published.people + result.suppressed_people, 19);
            assert_eq!(
                u64::from(result.attributes.license.iter().sum::<u32>()),
                result.published.people
            );
            assert_eq!(
                u64::from(result.attributes.email.iter().sum::<u32>()),
                result.published.people
            );
            assert_eq!(
                result.published.category_counts,
                result.retained_exact.category_counts
            );
            assert!(result.min_group_size.is_none_or(|size| size >= result.k));
            assert!(result.min_diversity.is_none_or(|l| l >= result.l));
        }
        let band = get("town_age5", 5, 2);
        assert_eq!(band.published.category_counts, [4, 1, 0, 0, 0, 0]);
        assert_eq!(band.published.mean_age, Some(17.0));
        assert_eq!(band.retained_exact.mean_age, Some(15.8));
        for (layout, k, l, license, email) in [
            ("town_age1", 1, 1, [7, 12], [4, 5, 3, 5, 2]),
            ("town_age1", 5, 1, [5, 5], [0, 5, 0, 5, 0]),
            ("town_age1", 5, 2, [0; 2], [0; 5]),
            ("town_age5", 5, 2, [1, 4], [4, 0, 0, 0, 1]),
            ("municipality_age5", 10, 3, [1, 9], [4, 0, 0, 5, 1]),
        ] {
            let attributes = &get(layout, k, l).attributes;
            assert_eq!(attributes.license, license, "{layout} k={k} l={l}");
            assert_eq!(attributes.email, email, "{layout} k={k} l={l}");
        }
    }

    #[test]
    fn size_bucket_above_25_reports_actual_minimum_and_six_categories() {
        let mut hist = vec![CellCounts::default(); CELLS_PER_TOWN];
        for (cell, counts) in hist
            .iter_mut()
            .zip([[6, 5, 5, 5, 5, 5], [0, 4, 5, 6, 7, 8]])
        {
            for (health, count) in counts.into_iter().enumerate() {
                for _ in 0..count {
                    cell.observe(health as u8, 1, 2);
                }
            }
        }
        let results = evaluate(&hist);
        for r in results.iter().filter(|r| r.k == 25) {
            let (groups, min_size, people) = if r.l == 6 { (1, 31, 31) } else { (2, 30, 61) };
            assert_eq!(r.released_groups, groups);
            assert_eq!(r.min_group_size, Some(min_size));
            assert_eq!(r.published.people, people);
        }
    }
}
