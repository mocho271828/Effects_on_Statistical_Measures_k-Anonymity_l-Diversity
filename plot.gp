# プロジェクトのルートで gnuplot plot.gp を実行する。
set encoding utf8
set datafile separator comma
summary_file = "results/summary.csv"
age_file = "results/age_statistics.csv"
layout = "town_age1"
selected(g) = strcol("layout") eq g
original(g) = selected(g) && column("k")==1 && column("l")==1
age_selected(id) = selected(layout) && strcol("stage") eq "published" && strcol("statistic") eq id
stats summary_file using (original(layout) ? column("released_people") : 1/0) nooutput
population = STATS_min
array metric[6] = ["", "mean", "median", "sd", "iqr", "variance"]
array title_text[6] = ["公開された人数の割合", "平均年齢", "中央値", "標準偏差", "四分位範囲", "分散"]
array baseline[6]
array extent[6]
# 統計ごとに対称な色域を選び、元データとの差がゼロの色を一定にする。
do for [m=2:6] {
    stats age_file using ((original(layout) && age_selected(metric[m])) ? column("value") : 1/0) nooutput
    baseline[m] = STATS_min
    stats age_file using (age_selected(metric[m]) ? column("delta_from_original") : 1/0) nooutput
    span = (abs(STATS_min)>abs(STATS_max) ? abs(STATS_min) : abs(STATS_max))
    unit = (span>0 ? 10.0**floor(log10(span)) : 1)
    extent[m] = (span>0 ? ceil(span/unit)*unit : 1)
}

set terminal pngcairo size 1740,1120 font "Hiragino Sans,15" background rgb "white" noenhanced
set output "results/統計値の比較.png"
ink = "#19343E"
muted = "#425E69"
empty_color = "#BEC1C0"
set multiplot
unset key
set border 0
set style fill solid 1.0 noborder
set tics out nomirror scale 0 textcolor rgb muted font ",13"
set xrange [0.5:25.5]
set yrange [0.5:6.5]
set xtics ("1" 1, "5" 5, "10" 10, "15" 15, "20" 20, "25" 25)
set ytics 1,1,6
set object 1 rectangle from graph 0,0 to graph 1,1 behind fillcolor rgb empty_color fillstyle solid 1 noborder
set label 1 "k と l を変えると、公開される人の年齢分布はどう変わるか" at screen 0.048,0.948 front tc rgb ink font ",31"
set label 2 sprintf("架空人口 %.0f 万人　｜　町域・各歳・性別が同じグループを作り、両基準を満たすグループを残した。",population/10000) at screen 0.049,0.898 front tc rgb muted font ",18"
set label 3 "各マスは1条件。横軸 k はグループの最低人数、縦軸 l は機微属性に必要な種類数。" at screen 0.048,0.083 front tc rgb ink font ",15"
set label 4 "灰色は公開人数が0人。中央に点のある条件は、残った人数が1〜99人。年齢統計の色は公開値と元データの差を示す。" at screen 0.048,0.050 front tc rgb muted font ",14"
set ylabel "l" rotate by 0 offset 1.5,0 tc rgb ink font ",16"

do for [m=1:6] {
    left = (m%2==1 ? 0.081 : 0.563)
    right = left+0.335
    top = 0.796-0.242*floor((m-1)/2)
    bottom = top-0.122
    set lmargin at screen left
    set rmargin at screen right
    set tmargin at screen top
    set bmargin at screen bottom
    set colorbox user vertical origin screen right+0.012,bottom size screen 0.009,top-bottom noborder
    set cbtics out nomirror scale 0 textcolor rgb muted font ",12" offset 0,0
    set xlabel "k" offset 0,0.5 tc rgb ink font ",15"
    if (m==1) {
        set label 10 title_text[m]."（%）" at graph 0,1.24 front textcolor rgb ink font ",19"
        # 対数軸により、同じ色の違いが同じ割合の倍率を表す。
        set palette defined (0 "#EDF5ED", 0.45 "#94C7B6", 0.72 "#3E9694", 1 "#00546B")
        set cbrange [log10(100.0/population):2]
        set cbtics ("0.0001" -4, "0.01" -2, "1" 0, "100" 2)
        plot summary_file using (selected(layout) && column("released_people")>0 ? column("k") : 1/0):(column("l")):(0.50):(0.50):(log10(100*column("released_people")/population)) with boxxyerror lc palette, \
             summary_file using (selected(layout) && column("released_people")>0 && column("released_people")<100 ? column("k") : 1/0):(column("l")) with points pt 7 ps 0.25 lc rgb "#172B33"
        unset label 1
        unset label 2
        unset label 3
        unset label 4
    } else {
        units = (m==6 ? "歳²" : "歳")
        set label 10 sprintf("%sの差　（元 %.2f %s）",title_text[m],baseline[m],units) at graph 0,1.24 front textcolor rgb ink font ",19"
        set palette defined (0 "#195B83", 0.25 "#88B6CF", 0.5 "#FBF8EB", 0.75 "#EAAB70", 1 "#A63A21")
        set cbrange [-extent[m]:extent[m]]
        set cbtics -extent[m],extent[m],extent[m]
        set format cb "%g"
        plot age_file using (age_selected(metric[m]) ? column("k") : 1/0):(column("l")):(0.50):(0.50):(column("delta_from_original")) with boxxyerror lc palette, \
             summary_file using (selected(layout) && column("released_people")>0 && column("released_people")<100 ? column("k") : 1/0):(column("l")) with points pt 7 ps 0.25 lc rgb "#172B33"
    }
}
unset multiplot
unset output

# 免許証とメールの値は公開時にも保持する。公開人数と同じ横軸で構成の変化を示す。
reset
set encoding utf8
set datafile separator comma
set terminal pngcairo size 1440,1100 font "Hiragino Sans,16" background rgb "white" noenhanced
set output "results/追加属性の比較.png"
distribution_file = "results/attribute_distribution.csv"
attribute_file = "results/attribute_statistics.csv"
town(lval) = strcol("layout") eq "town_age1" && column("l")==lval
license_row(lval) = town(lval) && strcol("attribute") eq "has_license" && column("category")==1
email_row(lval) = town(lval) && strcol("attribute") eq "email_count" && strcol("statistic") eq "mean"
stats distribution_file using (license_row(1) && column("k")==1 ? column("original_percent") : 1/0) nooutput
license_base = STATS_min
stats attribute_file using (email_row(1) && column("k")==1 ? column("original_value") : 1/0) nooutput
email_base = STATS_min
array diversity_levels[3] = [1,3,6]
set style line 1 pt 6 ps 1.30 lc rgb "#006894"
set style line 2 pt 4 ps 1.22 lc rgb "#BD5A1F"
set style line 3 pt 8 ps 1.35 lc rgb "#29745D"
set style line 4 lw 1.7 dt (7,4) lc rgb "#667681"

set multiplot
set border 3 lc rgb "#81919A"
set tics out nomirror scale 0.35 textcolor rgb "#3B525D" font ",14"
set grid ytics back lc rgb "#DCE4E5" lw 1
set xrange [0.45:25.55]
set xtics 5
set lmargin at screen 0.125
set rmargin at screen 0.947
set label 1 "免許証保有率とメールの平均保有数は、公開人数が減るとどう変わるか" at screen 0.05,0.953 front tc rgb "#19343E" font ",26"
set label 2 "町域・各歳・性別が同じ人をまとめ、人数が k 以上、機微属性が l 種類以上のグループを公開した。" at screen 0.05,0.905 front tc rgb "#425E69" font ",16"
set key at screen 0.94,0.855 right center horizontal samplen 2 width 1.8 spacing 1 font ",15" tc rgb "#19343E"
set tmargin at screen 0.79
set bmargin at screen 0.62
set label 10 "公開人数（人・対数目盛）" at graph 0,1.17 left font ",19" tc rgb "#19343E"
set format x ""
set logscale y
set yrange [0.7:population*1.7]
set ytics ("1" 1, "100" 100, "1万" 10000, "100万" 1e6, "5000万" 5e7)
# 一致した値も判別できるよう、同じ k の記号を左右にわずかにずらす。
xpos(i) = column("k") + (i-2)*0.21
plot for [i=1:3] summary_file using (town(diversity_levels[i]) && column("released_people")>0 ? xpos(i) : 1/0):(column("released_people")) with points ls i title sprintf("l = %d",diversity_levels[i]), \
     population with lines ls 4 title "元の全員"
unset label 1
unset label 2
unset key
unset logscale y
set yrange [*:*]
set ytics autofreq
set tmargin at screen 0.54
set bmargin at screen 0.37
set label 10 sprintf("免許証保有率（%%）　　元の全員 %.4f%%",license_base) at graph 0,1.17
plot license_base with lines ls 4, \
     for [i=1:3] distribution_file using (license_row(diversity_levels[i]) && column("released_people")>0 ? xpos(i) : 1/0):(column("percent")) with points ls i
set tmargin at screen 0.29
set bmargin at screen 0.12
set format x "%g"
set xtics ("1" 1,"5" 5,"10" 10,"15" 15,"20" 20,"25" 25)
set xlabel "k（グループの最低人数）" tc rgb "#19343E" offset 0,0.2
set label 10 sprintf("1人あたりのメールアドレス保有数（個）　　元の全員 %.5f個",email_base) at graph 0,1.17
set label 3 "各点は1条件の公開値。公開人数が0人の条件は空欄とした。" at screen 0.05,0.032 tc rgb "#425E69" font ",14"
plot email_base with lines ls 4, \
     for [i=1:3] attribute_file using (email_row(diversity_levels[i]) ? xpos(i) : 1/0):(column("value")) with points ls i
unset multiplot
unset output
