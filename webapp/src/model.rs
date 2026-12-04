//! Monthly compartmental model: ports of `calculate_presence()` (actual
//! programme) and `calculate_absence()` (hypothetical programme).

use crate::waning::waning_ve;

pub const HOSP: usize = 0;
pub const NOHOSP: usize = 1;
pub const MAILL: usize = 2;
pub const DEATH: usize = 3;

/// One month of (possibly simulated) model inputs.
#[derive(Clone, Copy, Debug)]
pub struct Month {
    pub n: f64,
    pub hosp: f64,
    /// Proportion of the target group vaccinated this month.
    pub cov: f64,
    pub hnh: f64,
    pub ma: f64,
    pub dh: f64,
    pub ve_ill: f64,
    pub ve_hosp: f64,
}

/// VE-derived curves for one cohort's season, indexed by months since vaccination.
#[derive(Clone, Debug)]
pub struct Curves {
    /// Starting VE against illness (%), used to split effectively / not effectively vaccinated.
    pub sve: f64,
    /// Share of the vaccinated cohort returning to susceptible at each offset.
    pub ret: Vec<f64>,
    /// Residual protection against hospitalization among the not-effectively vaccinated.
    pub res: Vec<f64>,
}

impl Curves {
    pub fn new(ve_ill: f64, ve_hosp: f64, waning: bool, t: usize) -> Curves {
        if waning {
            let wi = waning_ve(ve_ill, t);
            let wh = waning_ve(ve_hosp, t);
            let ret = wi.diff.iter().map(|d| d / 100.0).collect();
            let res = (0..t)
                .map(|k| (1.0 - wh.months[k] / 100.0) / (1.0 - wi.months[k] / 100.0))
                .collect();
            Curves { sve: wi.start, ret, res }
        } else {
            let ret = (0..t).map(|k| if k == 8 { ve_ill } else { 0.0 }).collect();
            let res = (0..t)
                .map(|k| {
                    let (i, h) = if k < 8 { (ve_ill, ve_hosp) } else { (0.0, 0.0) };
                    (1.0 - h) / (1.0 - i)
                })
                .collect();
            Curves { sve: ve_ill * 100.0, ret, res }
        }
    }
}

/// Monthly burden in the absence and presence of vaccination.
pub struct Monthly {
    pub absence: [Vec<f64>; 4],
    pub presence: [Vec<f64>; 4],
    pub vax: Vec<f64>,
    /// Smallest susceptible pool encountered (negative means inconsistent inputs).
    pub min_susceptible: f64,
}

impl Monthly {
    pub fn avert(&self, o: usize, t: usize) -> f64 {
        self.absence[o][t] - self.presence[o][t]
    }
}

/// `year_of[t]` selects the `Curves` (per season) applying to month `t`'s cohort.
pub fn run(actual: bool, m: &[Month], year_of: &[usize], curves: &[Curves]) -> Monthly {
    if actual {
        presence(m, year_of, curves)
    } else {
        absence(m, year_of, curves)
    }
}

struct Common {
    eff: Vec<f64>,
    neff: Vec<f64>,
    ev_return: Vec<f64>,
}

fn common(m: &[Month], year_of: &[usize], curves: &[Curves]) -> Common {
    let t_len = m.len();
    let mut eff = vec![0.0; t_len];
    let mut neff = vec![0.0; t_len];
    for t in 0..t_len {
        let sve = curves[year_of[t]].sve;
        eff[t] = m[t].n * m[t].cov * sve / 100.0;
        neff[t] = m[t].n * m[t].cov * (1.0 - sve / 100.0);
    }
    let mut ev_return = vec![0.0; t_len];
    for (t, slot) in ev_return.iter_mut().enumerate() {
        let mut s = 0.0;
        for c in 0..=t {
            s += m[t].n * m[c].cov * curves[year_of[c]].ret[t - c];
        }
        *slot = s;
    }
    Common { eff, neff, ev_return }
}

fn presence(m: &[Month], year_of: &[usize], curves: &[Curves]) -> Monthly {
    let t_len = m.len();
    let Common { eff, neff, ev_return } = common(m, year_of, curves);
    let z = || vec![0.0; t_len];
    let (mut unv_s, mut unv_h, mut unv_n, mut unv_ma, mut unv_d) = (z(), z(), z(), z(), z());
    let (mut nev_h, mut nev_n, mut nev_ma, mut nev_d) = (z(), z(), z(), z());
    let (mut hyp_s, mut hyp_h, mut hyp_n, mut hyp_ma, mut hyp_d) = (z(), z(), z(), z(), z());
    let mut rem_nev = neff.clone();

    let m0 = &m[0];
    unv_s[0] = m0.n - m0.hosp - m0.hosp * m0.hnh - eff[0] - neff[0];
    unv_h[0] = m0.hosp;
    unv_n[0] = m0.hosp * m0.hnh;
    unv_ma[0] = (unv_h[0] + unv_n[0]) * m0.ma;
    unv_d[0] = unv_h[0] * m0.dh;
    hyp_s[0] = m0.n - m0.hosp - m0.hosp * m0.hnh;
    hyp_h[0] = m0.hosp;
    hyp_n[0] = m0.hosp * m0.hnh;
    hyp_ma[0] = (hyp_h[0] + hyp_n[0]) * m0.ma;
    hyp_d[0] = hyp_h[0] * m0.dh;
    let mut min_s = unv_s[0].min(hyp_s[0]);

    for t in 1..t_len {
        let mt = &m[t];
        let mut denom = unv_s[t - 1];
        for c in 0..t {
            denom += rem_nev[c] * curves[year_of[c]].res[t - c - 1];
        }
        let rate = mt.hosp / denom;

        let (mut sh, mut sn, mut sma, mut sd) = (0.0, 0.0, 0.0, 0.0);
        for c in 0..t {
            let h = rem_nev[c] * rate * curves[year_of[c]].res[t - c - 1];
            let n = rem_nev[c] * (rate * mt.hnh);
            sh += h;
            sn += n;
            sma += (h + n) * mt.ma;
            sd += h * mt.dh;
            rem_nev[c] = rem_nev[c] - h - n;
        }
        nev_h[t] = sh;
        nev_n[t] = sn;
        nev_ma[t] = sma;
        nev_d[t] = sd;

        unv_h[t] = unv_s[t - 1] * rate;
        unv_n[t] = unv_s[t - 1] * (rate * mt.hnh);
        unv_ma[t] = (unv_h[t] + unv_n[t]) * mt.ma;
        unv_d[t] = unv_h[t] * mt.dh;
        let natural = if t >= 8 {
            unv_h[t - 8] + unv_n[t - 8] + nev_h[t - 8] + nev_n[t - 8]
        } else {
            0.0
        };
        unv_s[t] = unv_s[t - 1] - unv_h[t] - unv_n[t] - eff[t] - neff[t] + ev_return[t] + natural;

        hyp_h[t] = rate * hyp_s[t - 1];
        hyp_n[t] = (rate * mt.hnh) * hyp_s[t - 1];
        hyp_ma[t] = (hyp_h[t] + hyp_n[t]) * mt.ma;
        hyp_d[t] = hyp_h[t] * mt.dh;
        let natural_h = if t >= 8 { hyp_h[t - 8] + hyp_n[t - 8] } else { 0.0 };
        hyp_s[t] = hyp_s[t - 1] - hyp_h[t] - hyp_n[t] + natural_h;
        min_s = min_s.min(unv_s[t]).min(hyp_s[t]);
    }

    let add = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x + y).collect::<Vec<f64>>();
    Monthly {
        presence: [add(&unv_h, &nev_h), add(&unv_n, &nev_n), add(&unv_ma, &nev_ma), add(&unv_d, &nev_d)],
        absence: [hyp_h, hyp_n, hyp_ma, hyp_d],
        vax: add(&eff, &neff),
        min_susceptible: min_s,
    }
}

fn absence(m: &[Month], year_of: &[usize], curves: &[Curves]) -> Monthly {
    let t_len = m.len();
    let Common { eff, neff, ev_return } = common(m, year_of, curves);
    let z = || vec![0.0; t_len];
    let (mut rem_s, mut obs_n, mut obs_ma, mut obs_d) = (z(), z(), z(), z());
    let (mut hu_s, mut hu_h, mut hu_n, mut hu_ma, mut hu_d) = (z(), z(), z(), z(), z());
    let (mut hn_h, mut hn_n, mut hn_ma, mut hn_d) = (z(), z(), z(), z());
    let mut rem_nev = neff.clone();
    let obs_h: Vec<f64> = m.iter().map(|x| x.hosp).collect();

    let m0 = &m[0];
    rem_s[0] = m0.n - m0.hosp - m0.hosp * m0.hnh;
    obs_n[0] = m0.hosp * m0.hnh;
    obs_ma[0] = (m0.hosp + obs_n[0]) * m0.ma;
    obs_d[0] = m0.hosp * m0.dh;
    hu_s[0] = m0.n - m0.hosp - obs_n[0] - eff[0] - neff[0];
    hu_h[0] = m0.hosp;
    hu_n[0] = obs_n[0];
    hu_ma[0] = (hu_h[0] + hu_n[0]) * m0.ma;
    hu_d[0] = m0.hosp * m0.dh;
    let mut min_s = rem_s[0].min(hu_s[0]);

    for t in 1..t_len {
        let mt = &m[t];
        let rate = mt.hosp / rem_s[t - 1];
        obs_n[t] = (rate * mt.hnh) * rem_s[t - 1];
        obs_ma[t] = (mt.hosp + obs_n[t]) * mt.ma;
        obs_d[t] = mt.hosp * mt.dh;
        let natural_o = if t >= 8 { obs_h[t - 8] + obs_n[t - 8] } else { 0.0 };
        rem_s[t] = rem_s[t - 1] - mt.hosp - obs_n[t] + natural_o;

        let (mut sh, mut sn, mut sma, mut sd) = (0.0, 0.0, 0.0, 0.0);
        for c in 0..t {
            let h = rem_nev[c] * rate * curves[year_of[c]].res[t - c - 1];
            let n = rem_nev[c] * (rate * mt.hnh);
            sh += h;
            sn += n;
            sma += (h + n) * mt.ma;
            sd += h * mt.dh;
            rem_nev[c] = rem_nev[c] - h - n;
        }
        hn_h[t] = sh;
        hn_n[t] = sn;
        hn_ma[t] = sma;
        hn_d[t] = sd;

        hu_h[t] = hu_s[t - 1] * rate;
        hu_n[t] = hu_s[t - 1] * (rate * mt.hnh);
        hu_ma[t] = (hu_h[t] + hu_n[t]) * mt.ma;
        hu_d[t] = hu_h[t] * mt.dh;
        let natural = if t >= 8 {
            hu_h[t - 8] + hu_n[t - 8] + hn_h[t - 8] + hn_n[t - 8]
        } else {
            0.0
        };
        hu_s[t] = hu_s[t - 1] - hu_h[t] - hu_n[t] - eff[t] - neff[t] + ev_return[t] + natural;
        min_s = min_s.min(rem_s[t]).min(hu_s[t]);
    }

    let add = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x + y).collect::<Vec<f64>>();
    Monthly {
        presence: [add(&hu_h, &hn_h), add(&hu_n, &hn_n), add(&hu_ma, &hn_ma), add(&hu_d, &hn_d)],
        absence: [obs_h, obs_n, obs_ma, obs_d],
        vax: add(&eff, &neff),
        min_susceptible: min_s,
    }
}
