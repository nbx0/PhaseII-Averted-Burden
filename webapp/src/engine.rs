//! Point estimates (inputs as entered) and Monte Carlo uncertainty intervals;
//! port of R/Avert_Illness_Calculation.R.

use crate::inputs::{Prepared, Program, Row};
use crate::model::{self, Curves, Month, Monthly};
use crate::results::{bucket_sums, mean, metrics, quantiles, N_METRICS};
use crate::rng::Rng;

/// Hospital death ratio as used by the R script.
pub fn dh_ratio(r: &Row) -> f64 {
    if r.death_overall.is_nan() {
        r.mult_deathhosp
    } else {
        r.mult_deathhosp * 1.0 / r.death_overall
    }
}

pub fn year_index(t_len: usize) -> Vec<usize> {
    (0..t_len).map(Row::year).collect()
}

/// Deterministic months from the prepared table, optionally overriding the
/// hospitalization and coverage series (used by scenarios).
pub fn param_months(p: &Prepared, hosp: Option<&[f64]>, cov: Option<&[f64]>) -> Vec<Month> {
    p.rows
        .iter()
        .enumerate()
        .map(|(t, r)| Month {
            n: r.target_pop_size,
            hosp: hosp.map_or(r.mnth_hosp, |h| h[t]),
            cov: cov.map_or(r.mnth_coverage, |c| c[t]),
            hnh: r.mult_nonhosp,
            ma: r.mult_ma,
            dh: dh_ratio(r),
            ve_ill: r.adjve_ill[0],
            ve_hosp: r.adjve_hosp[0],
        })
        .collect()
}

/// Per-season curves for deterministic inputs (VE is constant within a season).
pub fn param_curves(p: &Prepared, months: &[Month]) -> Vec<Curves> {
    let t_len = months.len();
    (0..p.n_years())
        .map(|y| {
            let m = &months[y * 12];
            Curves::new(m.ve_ill, m.ve_hosp, p.waning, t_len)
        })
        .collect()
}

pub fn run_months(p: &Prepared, months: &[Month]) -> Monthly {
    let curves = param_curves(p, months);
    model::run(p.program == Program::Actual, months, &year_index(months.len()), &curves)
}

pub fn point(p: &Prepared) -> Monthly {
    run_months(p, &param_months(p, None, None))
}

fn beta_pert(rng: &mut Rng, most_likely: f64, lower: f64, upper: f64) -> f64 {
    let mean_pert = (lower + 4.0 * most_likely + upper) / 6.0;
    let alpha = 1.0 + 4.0 * (mean_pert - lower) / (upper - lower);
    let beta = 1.0 + 4.0 * (upper - mean_pert) / (upper - lower);
    lower + rng.beta(alpha, beta) * (upper - lower)
}

struct YearParams {
    total_hosp: f64,
    total_cov: f64,
    nonhosp: f64,
    ma: f64,
    deathhosp: f64,
    death_overall: f64,
    ill: [f64; 3],
    hosp: [f64; 3],
    same_ve: bool,
}

pub struct McSummary {
    /// [bucket][metric]
    pub mean: Vec<[f64; N_METRICS]>,
    pub lcl: Vec<[f64; N_METRICS]>,
    pub ucl: Vec<[f64; N_METRICS]>,
}

pub fn monte_carlo(p: &Prepared, nsim: usize, seed: u64, progress: &mut dyn FnMut(usize, usize)) -> McSummary {
    let t_len = p.rows.len();
    let n_years = p.n_years();
    let year_of = year_index(t_len);
    let n_int = p.rows[0].target_pop_size.trunc();

    let years: Vec<YearParams> = (0..n_years)
        .map(|y| {
            let rows = &p.rows[y * 12..((y + 1) * 12).min(t_len)];
            let r0 = &rows[0];
            YearParams {
                total_hosp: rows.iter().map(|r| r.mnth_hosp).sum(),
                total_cov: rows.iter().map(|r| r.mnth_coverage).sum(),
                nonhosp: r0.mult_nonhosp,
                ma: r0.mult_ma,
                deathhosp: r0.mult_deathhosp,
                death_overall: r0.death_overall,
                ill: r0.adjve_ill,
                hosp: r0.adjve_hosp,
                same_ve: rows.iter().all(|r| r.adjve_ill[0] == r.adjve_hosp[0]),
            }
        })
        .collect();

    let mut rng = Rng::new(seed);
    let n_buckets = n_years;
    let mut samples: Vec<Vec<[f64; N_METRICS]>> = vec![Vec::with_capacity(nsim); n_buckets];
    let mut months = vec![
        Month { n: 0.0, hosp: 0.0, cov: 0.0, hnh: 0.0, ma: 0.0, dh: 0.0, ve_ill: 0.0, ve_hosp: 0.0 };
        t_len
    ];
    let mut curves: Vec<Curves> = Vec::with_capacity(n_years);

    for sim in 0..nsim {
        curves.clear();
        for (y, yp) in years.iter().enumerate() {
            // Burden ratios (Poisson draws on seasonal totals).
            let th = yp.total_hosp;
            let s_hosp = rng.poisson(th);
            let s_nohosp = rng.poisson(th * yp.nonhosp);
            let s_ma = rng.poisson((th + th * yp.nonhosp) * yp.ma);
            let s_death = if yp.death_overall.is_nan() {
                rng.poisson(th * yp.deathhosp)
            } else {
                rng.poisson(th * yp.deathhosp * 1.0 / yp.death_overall)
            };
            let hnh = if s_hosp < 1.0 { s_nohosp } else { s_nohosp / s_hosp };
            let ma = s_ma / (s_hosp + s_nohosp);
            let dh = s_death / s_hosp;

            // Seasonal coverage (binomial on the integer target group size).
            let adj_vc = rng.binomial(n_int, yp.total_cov.clamp(0.0, 1.0)) / n_int;

            // VE (beta-PERT); hospitalization VE must exceed illness VE.
            let (ve_ill, ve_hosp) = if yp.same_ve {
                let v = beta_pert(&mut rng, yp.ill[0], yp.ill[1], yp.ill[2]);
                (v, v)
            } else {
                let mut pair = None;
                for _ in 0..100_000 {
                    let i = beta_pert(&mut rng, yp.ill[0], yp.ill[1], yp.ill[2]);
                    let h = beta_pert(&mut rng, yp.hosp[0], yp.hosp[1], yp.hosp[2]);
                    if h > i {
                        pair = Some((i.max(0.0), h.max(0.0)));
                        break;
                    }
                }
                pair.unwrap_or_else(|| {
                    let i = yp.ill[0].max(0.0);
                    (i, yp.hosp[0].max(i))
                })
            };
            curves.push(Curves::new(ve_ill, ve_hosp, p.waning, t_len));

            for t in (y * 12)..((y + 1) * 12).min(t_len) {
                let r = &p.rows[t];
                let propcases = if th > 0.0 { r.mnth_hosp / th } else { 0.0 };
                let propvax = r.mnth_coverage / yp.total_cov;
                let propvax = if propvax.is_nan() { 0.0 } else { propvax };
                months[t] = Month {
                    n: n_int,
                    hosp: s_hosp * propcases,
                    cov: adj_vc * propvax,
                    hnh,
                    ma,
                    dh,
                    ve_ill,
                    ve_hosp,
                };
            }
        }
        let mo = model::run(p.program == Program::Actual, &months, &year_of, &curves);
        for (b, s) in bucket_sums(&mo).iter().enumerate() {
            samples[b].push(metrics(s));
        }
        if (sim + 1) % 100 == 0 || sim + 1 == nsim {
            progress(sim + 1, nsim);
        }
    }

    let mut out = McSummary { mean: Vec::new(), lcl: Vec::new(), ucl: Vec::new() };
    let mut col = vec![0.0; nsim];
    for bucket in &samples {
        let (mut mn, mut lo, mut hi) = ([0.0; N_METRICS], [0.0; N_METRICS], [0.0; N_METRICS]);
        for k in 0..N_METRICS {
            for (i, s) in bucket.iter().enumerate() {
                col[i] = s[k];
            }
            mn[k] = mean(&col);
            let q = quantiles(&col, &[0.025, 0.975]);
            lo[k] = q[0];
            hi[k] = q[1];
        }
        out.mean.push(mn);
        out.lcl.push(lo);
        out.ucl.push(hi);
    }
    out
}
