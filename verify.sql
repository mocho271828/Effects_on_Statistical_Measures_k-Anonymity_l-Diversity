-- DuckDB CLI から duckdb -bail -f verify.sql で実行する。
-- 少数件の実行では -cmd "SET VARIABLE expected_people=10000" などで人数を指定する。
SET threads=2;
SET memory_limit='3GB';
CREATE MACRO result_file(name) AS coalesce(getvariable('result_dir'), 'results') || '/' || name;
CREATE MACRO matches_metric(x, y) AS (
  CASE WHEN x IS NULL OR y IS NULL THEN x IS NULL AND y IS NULL
       ELSE abs(x::DOUBLE - y::DOUBLE) <= greatest(1e-6, abs(x::DOUBLE) * 1e-10) END
);

CREATE TEMP TABLE exact AS
SELECT town, sex, age, count(*)::BIGINT AS n,
       count_if(health=0) AS n0, count_if(health=1) AS n1, count_if(health=2) AS n2,
       count_if(health=3) AS n3, count_if(health=4) AS n4, count_if(health=5) AS n5,
       count_if(has_license=0) AS lic0, count_if(has_license=1) AS lic1,
       count_if(email_count=0) AS em0, count_if(email_count=1) AS em1, count_if(email_count=2) AS em2,
       count_if(email_count=3) AS em3, count_if(email_count=4) AS em4
FROM read_csv(result_file('population.csv.zst'), header=true,
              columns={'age':'UTINYINT','sex':'UTINYINT','town':'UINTEGER','health':'UTINYINT',
                       'has_license':'UTINYINT','email_count':'UTINYINT'})
GROUP BY town, sex, age;

SELECT CASE WHEN sum(n) = coalesce(getvariable('expected_people'), 50000000)
                 AND bool_and(n=coalesce(n0+n1+n2+n3+n4+n5,0) AND town IS NOT NULL AND town<96256
                              AND sex IS NOT NULL AND sex<=1 AND age IS NOT NULL AND age BETWEEN 15 AND 64
                              AND n=coalesce(lic0+lic1,0) AND n=coalesce(em0+em1+em2+em3+em4,0))
            THEN sum(n) ELSE error('原表の行数、値域またはカテゴリ別人数が不一致') END AS verified_people
FROM exact;

-- 等価クラスを達成可能な(k,l)の上限で束ね、全450条件に対する公開件数と最小値を検算する。
CREATE TEMP TABLE buckets AS
WITH groups AS (
  SELECT 'town_age1' AS layout, n, n0,n1,n2,n3,n4,n5, lic0,lic1, em0,em1,em2,em3,em4 FROM exact
  UNION ALL
  SELECT 'town_age5', sum(n), sum(n0),sum(n1),sum(n2),sum(n3),sum(n4),sum(n5),
         sum(lic0),sum(lic1),sum(em0),sum(em1),sum(em2),sum(em3),sum(em4)
  FROM exact GROUP BY town,sex,((age-15)//5)
  UNION ALL
  SELECT 'municipality_age5', sum(n), sum(n0),sum(n1),sum(n2),sum(n3),sum(n4),sum(n5),
         sum(lic0),sum(lic1),sum(em0),sum(em1),sum(em2),sum(em3),sum(em4)
  FROM exact GROUP BY (town//64),sex,((age-15)//5)
)
SELECT layout, least(n,25) AS k_cap,
       (n0>0)::INT+(n1>0)::INT+(n2>0)::INT+(n3>0)::INT+(n4>0)::INT+(n5>0)::INT AS l_cap,
       min(n) AS min_size, count(*) AS group_count, sum(n) AS people,
       sum(n0) AS c0,sum(n1) AS c1,sum(n2) AS c2,sum(n3) AS c3,sum(n4) AS c4,sum(n5) AS c5,
       sum(lic0) AS lic0,sum(lic1) AS lic1,
       sum(em0) AS em0,sum(em1) AS em1,sum(em2) AS em2,sum(em3) AS em3,sum(em4) AS em4
FROM groups GROUP BY layout,k_cap,l_cap;

CREATE TEMP TABLE expected_counts AS
WITH conditions AS (
  SELECT layout,k,l FROM (VALUES ('town_age1'),('town_age5'),('municipality_age5')) x(layout),
                         range(1,26) a(k), range(1,7) b(l)
)
  SELECT x.layout,x.k,x.l, min(b.min_size) AS size_floor, min(b.l_cap) AS diversity_floor,
         coalesce(sum(b.group_count),0) AS groups, coalesce(sum(b.people),0) AS n,
         coalesce(sum(b.c0),0) AS c0,coalesce(sum(b.c1),0) AS c1,coalesce(sum(b.c2),0) AS c2,
         coalesce(sum(b.c3),0) AS c3,coalesce(sum(b.c4),0) AS c4,coalesce(sum(b.c5),0) AS c5,
         coalesce(sum(b.lic0),0) AS lic0, coalesce(sum(b.lic1),0) AS lic1,
         coalesce(sum(b.em0),0) AS em0,coalesce(sum(b.em1),0) AS em1,coalesce(sum(b.em2),0) AS em2,
         coalesce(sum(b.em3),0) AS em3,coalesce(sum(b.em4),0) AS em4
  FROM conditions x LEFT JOIN buckets b ON x.layout=b.layout AND x.k<=b.k_cap AND x.l<=b.l_cap
  GROUP BY x.layout,x.k,x.l;

CREATE TEMP TABLE checked_counts AS
SELECT e.layout,e.k,e.l,
       e.size_floor IS NOT DISTINCT FROM s.min_group_size AND e.diversity_floor IS NOT DISTINCT FROM s.min_diversity
       AND e.n=s.released_people AND (SELECT sum(n) FROM exact)-e.n=s.suppressed_people
       AND e.groups=s.released_groups AND e.c0=s.category0 AND e.c1=s.category1 AND e.c2=s.category2
       AND e.c3=s.category3 AND e.c4=s.category4 AND e.c5=s.category5 AS ok
FROM expected_counts e FULL JOIN read_csv_auto(result_file('summary.csv')) s USING(layout,k,l);

SELECT CASE WHEN count(*)=450 AND count_if(ok)=450 THEN count(*)
            ELSE error('summary.csv の全450条件の件数検算に失敗') END AS verified_count_rows
FROM checked_counts;

-- 各歳の件数から再集約し、k=5、異なるカテゴリ3種類の両条件を満たす組だけを残す。
CREATE TEMP TABLE retained AS
WITH singles AS (
  SELECT *, n*age AS age_sum, n*age::BIGINT*age AS age_sq,
         IF(age>=63,n,0) AS old_n, IF(age>=63,n2,0) AS old_rare
  FROM exact
), cells AS (
  SELECT 'town_age1' AS layout, age AS lo, 1 AS width, n, n0, n1, n2, n3, n4, n5, age_sum, age_sq, old_n, old_rare
  FROM singles
  UNION ALL
  SELECT 'town_age5', 15+5*((age-15)//5) AS lo, 5, sum(n), sum(n0), sum(n1), sum(n2), sum(n3), sum(n4), sum(n5),
         sum(age_sum), sum(age_sq), sum(old_n), sum(old_rare)
  FROM singles GROUP BY town, sex, lo
)
SELECT *, lo+(width-1)//2 AS midpoint, greatest(0,least(width,lo+width-63)) AS old_years,
       (n0>0)::INT + (n1>0)::INT + (n2>0)::INT + (n3>0)::INT + (n4>0)::INT + (n5>0)::INT AS diversity
FROM cells WHERE n>=5 AND diversity>=3;

CREATE TEMP TABLE checked_summary AS
WITH totals AS (
  SELECT layout, count(*) AS groups, min(n) AS min_size, min(diversity) AS min_div,
         sum(n) AS n, sum(n0) AS n0, sum(n1) AS n1, sum(n2) AS n2,
         sum(n3) AS n3, sum(n4) AS n4, sum(n5) AS n5,
         sum(n*midpoint)/sum(n) AS mean_age, sum(n*midpoint*midpoint)/sum(n) AS second_moment,
         sum(n2)*100.0/sum(n) AS rare_rate,
         sum(n*old_years)/max(width) AS old_n,
         sum(n2*old_years)*100.0/nullif(sum(n*old_years),0) AS old_rate,
         sum(age_sum)/sum(n) AS exact_mean, sum(age_sq)/sum(n) AS exact_second_moment,
         sum(old_n) AS exact_old_n, sum(old_rare)*100.0/nullif(sum(old_n),0) AS exact_old_rate
  FROM retained GROUP BY layout
), expected AS (
  SELECT * FROM read_csv_auto(result_file('summary.csv')) WHERE k=5 AND l=3
)
SELECT x.layout,
       coalesce(t.n,0)=e.released_people
       AND (SELECT sum(n) FROM exact)-coalesce(t.n,0)=e.suppressed_people
       AND coalesce(t.groups,0)=e.released_groups
       AND t.min_size IS NOT DISTINCT FROM e.min_group_size
       AND t.min_div IS NOT DISTINCT FROM e.min_diversity
       AND coalesce(t.n0,0)=e.category0 AND coalesce(t.n1,0)=e.category1 AND coalesce(t.n2,0)=e.category2
       AND coalesce(t.n3,0)=e.category3 AND coalesce(t.n4,0)=e.category4 AND coalesce(t.n5,0)=e.category5
       AND matches_metric(t.mean_age,e.mean_age)
       AND matches_metric(sqrt(t.second_moment-t.mean_age*t.mean_age),e.age_sd)
       AND matches_metric(t.rare_rate,e.rare_pct)
       AND matches_metric(coalesce(t.old_n,0),e.age63plus_people)
       AND matches_metric(t.old_rate,e.age63plus_rare_pct)
       AND matches_metric(t.exact_mean,e.retained_mean_age)
       AND matches_metric(sqrt(t.exact_second_moment-t.exact_mean*t.exact_mean),e.retained_age_sd)
       AND matches_metric(coalesce(t.exact_old_n,0),e.retained_age63plus_people)
       AND matches_metric(t.exact_old_rate,e.retained_age63plus_rare_pct) AS ok
FROM (VALUES ('town_age1'),('town_age5')) AS x(layout)
LEFT JOIN totals t ON t.layout=x.layout LEFT JOIN expected e ON e.layout=x.layout;

SELECT CASE WHEN count(*)=2 AND count_if(ok)=2 THEN count(*)
            ELSE error('k=5, l=3 の summary.csv 検算に失敗') END AS verified_summary_rows
FROM checked_summary;

-- 度数を人数分に展開し、DuckDB標準の母分散・連続分位点関数で再計算する。
CREATE TEMP TABLE checked_statistics AS
WITH age_counts AS (
  SELECT 'town_age1' AS layout, 1 AS k, 1 AS l, age, sum(n)::BIGINT AS people
  FROM exact GROUP BY age
  UNION ALL
  SELECT 'town_age5', 5, 3, midpoint, sum(n)::BIGINT
  FROM retained WHERE layout='town_age5' GROUP BY midpoint
), stats AS (
  SELECT layout,k,l,var_pop(age) AS variance, quantile_cont(age,[0.25,0.5,0.75]) AS q
  FROM age_counts, LATERAL range(people) GROUP BY layout,k,l
), per_metric AS (
  SELECT x.layout,x.k,x.l,metric.statistic,metric.v
  FROM (VALUES ('town_age1',1,1),('town_age5',5,3)) x(layout,k,l)
  LEFT JOIN stats USING(layout,k,l),
  LATERAL (VALUES ('variance',variance),('q1',q[1]),('median',q[2]),('q3',q[3]),
                  ('iqr',q[3]-q[1]),('quartile_deviation',(q[3]-q[1])/2)) metric(statistic,v)
), exported AS (
  SELECT *, true AS present FROM read_csv_auto(result_file('age_statistics.csv')) WHERE stage='published'
)
SELECT d.layout,d.statistic, coalesce(e.present,false) AND matches_metric(d.v,e.value) AS ok
FROM per_metric d LEFT JOIN exported e USING(layout,k,l,statistic);

SELECT CASE WHEN count(*)=12 AND count_if(ok)=12 THEN count(*)
            ELSE error('age_statistics.csv の母分散または四分位統計の検算に失敗') END AS verified_age_statistics
FROM checked_statistics;

-- 元個票から再集計した各条件の周辺度数。元の全員は無抑制条件から得られる。
CREATE TEMP TABLE expected_distribution AS
SELECT layout,k,l,n AS people,attribute,category,freq::BIGINT AS freq,
       100.0*freq/nullif(n,0) AS pct
FROM expected_counts, LATERAL (VALUES
  ('has_license',0,lic0),('has_license',1,lic1),
  ('email_count',0,em0),('email_count',1,em1),('email_count',2,em2),
  ('email_count',3,em3),('email_count',4,em4)
) v(attribute,category,freq);

WITH baseline AS (
  SELECT * FROM expected_distribution WHERE layout='town_age1' AND k=1 AND l=1
), expected AS (
  SELECT e.*,b.freq AS orig_freq,b.pct AS orig_pct FROM expected_distribution e
  JOIN baseline b USING(attribute,category)
), exported AS (
  SELECT * FROM read_csv_auto(result_file('attribute_distribution.csv'))
)
SELECT CASE WHEN count(*)=3150 AND count_if(
  e.people=s.released_people AND e.freq=s.count AND e.orig_freq=s.original_count
  AND matches_metric(e.pct,s.percent) AND matches_metric(e.orig_pct,s.original_percent)
  AND matches_metric(e.pct-e.orig_pct,s.delta_pp)
)=3150 THEN count(*) ELSE error('追加2属性のカテゴリ別人数・割合・差が不一致') END AS verified_distribution_rows
FROM expected e FULL JOIN exported s USING(layout,k,l,attribute,category);

-- 分位点は累積度数でローワー順位とアッパー順位の値を検索し、R-7の重みで補間する。
CREATE MACRO r7(v,n,cumulative,p) AS (
  min(v) FILTER (WHERE n>0 AND cumulative>((n-1)*p)//100)
  + ((max(n)-1)*p % 100)/100.0 * (
    min(v) FILTER (WHERE n>0 AND cumulative>((n-1)*p+99)//100)
    - min(v) FILTER (WHERE n>0 AND cumulative>((n-1)*p)//100))
);

CREATE TEMP TABLE expected_attribute_statistics AS
WITH distribution AS (
  SELECT *,sum(freq) OVER (
    PARTITION BY layout,k,l,attribute ORDER BY category
  ) AS cumulative
  FROM expected_distribution
), quantiles AS (
  SELECT layout,k,l,attribute,sum(category*freq)::DOUBLE/nullif(sum(freq),0) AS mean,
         min(category) FILTER (WHERE freq>0) AS lo,max(category) FILTER (WHERE freq>0) AS hi,
         first(category ORDER BY freq DESC,category) FILTER (WHERE freq>0) AS mode,
         r7(category,people,cumulative,1) AS p01,r7(category,people,cumulative,5) AS p05,
         r7(category,people,cumulative,10) AS p10,r7(category,people,cumulative,25) AS q1,
         r7(category,people,cumulative,50) AS median,r7(category,people,cumulative,75) AS q3,
         r7(category,people,cumulative,90) AS p90,r7(category,people,cumulative,95) AS p95,
         r7(category,people,cumulative,99) AS p99
  FROM distribution GROUP BY layout,k,l,attribute
), deviations AS (
  SELECT d.*,freq/nullif(people,0) AS weight, category-mean AS deviation,
         abs(category-median) AS distance,
         sum(freq) OVER (
           PARTITION BY layout,k,l,attribute ORDER BY abs(category-median),category
         ) AS distance_cumulative
  FROM distribution d JOIN quantiles USING(layout,k,l,attribute)
), moments AS (
  SELECT layout,k,l,attribute,sum(weight*deviation**2) AS variance,sqrt(variance) AS sd,
         sum(weight*deviation**3)/nullif(sd**3,0) AS skewness,
         sum(weight*deviation**4)/nullif(variance**2,0)-3 AS excess_kurtosis,
         sum(weight*abs(deviation)) AS mean_abs_dev,
         -sum(weight*log2(nullif(weight,0))) AS entropy_bits,
         r7(distance,people,distance_cumulative,50) AS mad
  FROM deviations GROUP BY layout,k,l,attribute
)
SELECT layout,k,l,attribute,statistic,v
FROM quantiles JOIN moments USING(layout,k,l,attribute),
LATERAL (VALUES
  ('mean',mean),('median',median),('mode',mode),('variance',variance),('sd',sd),
  ('q1',q1),('q3',q3),('iqr',q3-q1),('quartile_deviation',(q3-q1)/2),
  ('min',lo),('max',hi),('range',hi-lo),('p01',p01),('p05',p05),('p10',p10),
  ('p90',p90),('p95',p95),('p99',p99),('p90_p10',p90-p10),('mad',mad),
  ('mean_abs_dev',mean_abs_dev),('cv_pct',100*sd/nullif(mean,0)),
  ('skewness',skewness),('excess_kurtosis',excess_kurtosis),('entropy_bits',entropy_bits)
) metrics(statistic,v);

WITH baseline AS (
  SELECT attribute,statistic,v AS original FROM expected_attribute_statistics
  WHERE layout='town_age1' AND k=1 AND l=1
), expected AS (
  SELECT * FROM expected_attribute_statistics JOIN baseline USING(attribute,statistic)
), exported AS (
  SELECT * FROM read_csv_auto(result_file('attribute_statistics.csv'))
)
SELECT CASE WHEN count(*)=22500 AND count_if(
  e.layout IS NOT NULL AND s.layout IS NOT NULL
  AND matches_metric(e.v,s.value) AND matches_metric(e.original,s.original_value)
  AND matches_metric(e.v-e.original,s.delta_from_original)
)=22500 THEN count(*) ELSE error('追加2属性の統計量・基準値・差が不一致') END AS verified_attribute_statistics_rows
FROM expected e FULL JOIN exported s USING(layout,k,l,attribute,statistic);
