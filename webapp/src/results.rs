//! Yearly aggregation, derived indicators and summary statistics.

use crate::model::{Monthly, DEATH, HOSP, MAILL, NOHOSP};

pub const N_METRICS: usize = 25;
pub const GROUPS: [&str; 5] = ["absence", "presence", "avert", "pf", "nnv"];
pub const OUTCOMES: [&str; 5] = ["hosp", "nohosp", "maill", "death", "overall"];

pub fn metric_names() -> Vec<String> {
    GROUPS
        .iter()
        .flat_map(|g| OUTCOMES.iter().map(move |o| format!("{g}_{o}")))
        .collect()
}

pub fn idx(group: usize, outcome: usize) -> usize {
    group * 5 + outcome
}

/// Sum ignoring NaN (R's `sum(x, na.rm = TRUE)`).
fn nsum<I: Iterator<Item = f64>>(it: I) -> f64 {
    it.filter(|x| !x.is_nan()).sum()
}

#[derive(Clone, Copy, Default)]
pub struct Sums {
    pub absence: [f64; 4],
    pub presence: [f64; 4],
    pub avert: [f64; 4],
    pub vax: f64,
}

/// Sums over the months in `range`.
pub fn sums(mo: &Monthly, range: std::ops::Range<usize>) -> Sums {
    let mut s = Sums::default();
    for o in [HOSP, NOHOSP, MAILL, DEATH] {
        s.absence[o] = nsum(range.clone().map(|t| mo.absence[o][t]));
        s.presence[o] = nsum(range.clone().map(|t| mo.presence[o][t]));
        s.avert[o] = nsum(range.clone().map(|t| mo.avert(o, t)));
    }
    s.vax = nsum(range.map(|t| mo.vax[t]));
    s
}

/// Buckets in output order: [Overall (years >= 1), year 1, year 2, ...].
pub fn bucket_sums(mo: &Monthly) -> Vec<Sums> {
    let t_len = mo.vax.len();
    let n_years = (t_len + 11) / 12;
    let mut out = Vec::with_capacity(n_years);
    out.push(sums(mo, 12..t_len));
    for y in 1..n_years {
        out.push(sums(mo, (y * 12)..((y + 1) * 12).min(t_len)));
    }
    out
}

pub fn metrics(s: &Sums) -> [f64; N_METRICS] {
    let mut m = [0.0; N_METRICS];
    for o in 0..4 {
        m[idx(0, o)] = s.absence[o];
        m[idx(1, o)] = s.presence[o];
        m[idx(2, o)] = s.avert[o];
        m[idx(3, o)] = s.avert[o] / s.absence[o];
        m[idx(4, o)] = s.vax / s.avert[o];
    }
    m[idx(0, 4)] = s.absence[HOSP] + s.absence[NOHOSP];
    m[idx(1, 4)] = s.presence[HOSP] + s.presence[NOHOSP];
    m[idx(2, 4)] = s.avert[HOSP] + s.avert[NOHOSP];
    m[idx(3, 4)] = (s.avert[HOSP] + s.avert[NOHOSP]) / (s.absence[HOSP] + s.absence[NOHOSP]);
    m[idx(4, 4)] = s.vax / (s.avert[HOSP] + s.avert[NOHOSP]);
    m
}

/// R's `mean(x, na.rm = TRUE)`.
pub fn mean(xs: &[f64]) -> f64 {
    let v: Vec<f64> = xs.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.is_empty() {
        return f64::NAN;
    }
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    if !m.is_finite() {
        return m;
    }
    m + v.iter().map(|x| x - m).sum::<f64>() / n
}

/// R's `quantile(x, probs, na.rm = TRUE)` with the default type 7.
pub fn quantiles(xs: &[f64], probs: &[f64]) -> Vec<f64> {
    let mut v: Vec<f64> = xs.iter().copied().filter(|x| !x.is_nan()).collect();
    if v.is_empty() {
        return vec![f64::NAN; probs.len()];
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    probs
        .iter()
        .map(|&p| {
            let index = (n - 1) as f64 * p;
            let lo = index.floor() as usize;
            let hi = index.ceil() as usize;
            let qs = v[lo];
            let h = index - lo as f64;
            if h > 0.0 && v[hi] != qs {
                (1.0 - h) * qs + h * v[hi]
            } else {
                qs
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantile_type7() {
        let x = [3.0, 1.0, 4.0, 1.0, 5.0, 9.0, 2.0, 6.0];
        let q = quantiles(&x, &[0.025, 0.5, 0.975]);
        // R: quantile(c(3,1,4,1,5,9,2,6), c(.025,.5,.975)) -> 1.000 3.500 8.475
        assert!((q[0] - 1.0).abs() < 1e-12);
        assert!((q[1] - 3.5).abs() < 1e-12);
        assert!((q[2] - 8.475).abs() < 1e-12);
    }
}
