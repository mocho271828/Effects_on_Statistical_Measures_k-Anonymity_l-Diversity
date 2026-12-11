//! 参考実験の demography.rs、households.rs、population.rs の人口生成過程を流用する。
//! 年齢階級の人数を固定し、世帯員には同じ町域を割り当てる。

mod apportion;

use std::{array, ops::Range};

use chrono::NaiveDate;
use rand::{
    Rng, SeedableRng,
    distr::{Distribution, Uniform, weighted::WeightedIndex},
};
use rand_chacha::ChaCha8Rng;

use apportion::apportion;

pub const MIN_AGE: u8 = 15;
pub const MAX_AGE: u8 = 64;
pub const TOWNS_PER_MUNICIPALITY: u32 = 64;
pub const MUNICIPALITIES_PER_PREFECTURE: u32 = 32;
pub const TOWN_COUNT: u32 = 47 * MUNICIPALITIES_PER_PREFECTURE * TOWNS_PER_MUNICIPALITY;

// 参考実験の母集団。基準日・人口表は同実験の demography.rs に従う。
const REFERENCE_DATE: NaiveDate = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
const NATIONAL_POPULATION: u64 = 73_322_000;
const JAPANESE_POPULATION: u64 = 69_873_000;
const JAPANESE_THOUSANDS: [u32; 10] = [5311, 5520, 5876, 5915, 6250, 7135, 8043, 9540, 8680, 7605];
const FOREIGN_THOUSANDS: [u32; 10] = [169, 688, 719, 524, 382, 282, 219, 180, 160, 124];

// 2020年国勢調査の一般世帯数。7人以上は7人、15～64歳の世帯員比率は59.5%とする。
const CENSUS_HOUSEHOLDS: [u32; 7] = [
    21_151_042, 15_656_588, 9_229_513, 6_629_815, 2_126_291, 629_499, 282_201,
];
const ELIGIBLE_SHARE: f64 = 0.595;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Person {
    pub age: u8,
    pub sex: u8,
    pub town: u32,
    pub has_license: u8,
    pub email_count: u8,
}

struct Ages {
    remaining: [[u32; 10]; 2],
    total: u32,
    birth_ranges: [Range<i32>; 10],
}

impl Ages {
    fn new(people: u32) -> Self {
        let japanese = ((u64::from(people) * JAPANESE_POPULATION + NATIONAL_POPULATION / 2)
            / NATIONAL_POPULATION) as u32;
        let remaining = [
            apportion(japanese, &JAPANESE_THOUSANDS),
            apportion(people - japanese, &FOREIGN_THOUSANDS),
        ];
        let cutoff = |age: i32| {
            NaiveDate::from_ymd_opt(2026 - age, 5, 1)
                .unwrap()
                .to_epoch_days()
        };
        let birth_ranges = array::from_fn(|band| {
            let age = i32::from(MIN_AGE) + 5 * band as i32;
            (cutoff(age + 5) + 1)..(cutoff(age) + 1)
        });
        Self {
            remaining,
            total: people,
            birth_ranges,
        }
    }

    fn draw(&mut self, rng: &mut impl Rng) -> u8 {
        let mut ticket = rng.random_range(0..self.total);
        let (stratum, count) = self
            .remaining
            .iter_mut()
            .flatten()
            .enumerate()
            .find(|(_, count)| {
                if ticket < **count {
                    true
                } else {
                    ticket -= **count;
                    false
                }
            })
            .expect("remaining strata sum to total");
        *count -= 1;
        self.total -= 1;
        let days = rng.random_range(self.birth_ranges[stratum % 10].clone());
        let birthday = NaiveDate::from_epoch_days(days).unwrap();
        REFERENCE_DATE.years_since(birthday).unwrap() as u8
    }
}

fn stream(seed: u64, stream_id: u64) -> ChaCha8Rng {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(stream_id);
    rng
}

/// 1人ずつ渡すため、生成時のメモリ量は人数に依存しない。
pub fn generate<E>(
    people: u32,
    seed: u64,
    mut visit: impl FnMut(Person) -> Result<(), E>,
) -> Result<(), E> {
    let mut ages = Ages::new(people);
    let mut demographic_rng = stream(seed, 0);
    let mut household_rng = stream(seed, 1);
    // 既存の人口・機微属性と各追加属性の乱数列を分ける。
    let mut license_rng = stream(seed, 6);
    let mut email_rng = stream(seed, 7);
    let email_counts = Uniform::new_inclusive(0_u8, 4).expect("valid email count range");
    // 参考実験で世帯IDの初期値と増分を決めた2語を進め、町域列を一致させる。
    let _ = household_rng.random::<u32>();
    let _ = household_rng.random::<u32>();
    let sizes = WeightedIndex::new(CENSUS_HOUSEHOLDS).expect("positive census weights");
    while ages.total > 0 {
        let all_ages = 1 + sizes.sample(&mut household_rng);
        let eligible = (0..all_ages)
            .filter(|_| household_rng.random_bool(ELIGIBLE_SHARE))
            .count() as u32;
        if eligible == 0 {
            continue;
        }
        let town = household_rng.random_range(0..TOWN_COUNT);
        for _ in 0..eligible.min(ages.total) {
            let age = ages.draw(&mut demographic_rng);
            debug_assert!((MIN_AGE..=MAX_AGE).contains(&age));
            // 旧版の免許保有抽選と同じ1語を性別の独立した等確率抽選に使う。
            // これによりこの属性を追加しても後続の生年月日は一致する。
            let sex = u8::from(demographic_rng.random_bool(0.5));
            visit(Person {
                age,
                sex,
                town,
                has_license: u8::from(license_rng.random_bool(0.5)),
                email_count: email_counts.sample(&mut email_rng),
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_age_and_town_of_reference_hand_fixture() {
        // 参考実験 output/local-study/hand/population の年齢・町域（person_id順）。
        let mut rows = Vec::new();
        generate(3, 1, |person| {
            rows.push((person.age, person.town));
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(rows, [(52, 33164), (47, 33164), (58, 15258)]);
    }

    #[test]
    fn draws_each_age_band_to_its_quota() {
        // 参考実験の1万人のParquetから求めた実人数。抽選順によらず群の人数は同じ。
        let mut observed = [0_u32; 10];
        generate(10_000, 20, |person| {
            assert!(person.sex <= 1 && person.town < TOWN_COUNT);
            assert!(person.has_license <= 1 && person.email_count <= 4);
            observed[usize::from((person.age - MIN_AGE) / 5)] += 1;
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(
            observed,
            [747, 847, 899, 878, 905, 1011, 1127, 1326, 1206, 1054]
        );
    }

    #[test]
    fn generation_propagates_visitor_errors_immediately() {
        let mut visited = 0;
        let result = generate(20, 2, |_| {
            visited += 1;
            Err("stop")
        });
        assert_eq!(result, Err("stop"));
        assert_eq!(visited, 1);
    }
}
