//! User inputs, validation and construction of the monthly model table
//! (the workbook's hidden `Export` sheet: 12 year-0 rows + modelled months).

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, Default, Debug)]
pub struct Ci {
    pub est: Option<f64>,
    pub lcl: Option<f64>,
    pub ucl: Option<f64>,
}

impl Ci {
    fn all(&self) -> Option<[f64; 3]> {
        Some([self.est?, self.lcl?, self.ucl?])
    }
    fn any(&self) -> bool {
        self.est.is_some() || self.lcl.is_some() || self.ucl.is_some()
    }
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
pub struct SeasonParams {
    #[serde(default)]
    pub ve_hosp: Ci,
    #[serde(default)]
    pub ve_ill: Ci,
    pub mult_nonhosp: Option<f64>,
    pub mult_ma: Option<f64>,
    pub mult_deathhosp: Option<f64>,
    pub death_overall: Option<f64>,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Program {
    #[default]
    Actual,
    Hypothetical,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum VeAssumption {
    #[default]
    Waning,
    Constant,
}

#[derive(Deserialize, Serialize, Clone, Default, Debug)]
pub struct Year0Input {
    #[serde(default)]
    pub params: SeasonParams,
    #[serde(default)]
    pub coverage: Vec<Option<f64>>,
    #[serde(default)]
    pub hosp: Vec<Option<f64>>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Inputs {
    pub pop_size: Option<f64>,
    #[serde(default)]
    pub program: Program,
    pub months: Option<f64>,
    #[serde(default)]
    pub ve_assumption: VeAssumption,
    #[serde(default = "yes")]
    pub default_year0: bool,
    #[serde(default)]
    pub year0: Year0Input,
    #[serde(default)]
    pub seasons: Vec<SeasonParams>,
    #[serde(default)]
    pub coverage: Vec<Option<f64>>,
    #[serde(default)]
    pub hosp: Vec<Option<f64>>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Issue {
    pub field: String,
    pub msg: String,
}

/// One month of the model table (mirrors the workbook `Export` sheet columns).
#[derive(Serialize, Clone, Debug)]
pub struct Row {
    pub mnth_coverage: f64,
    pub mnth_hosp: f64,
    pub adjve_ill: [f64; 3],
    pub adjve_hosp: [f64; 3],
    pub mult_ma: f64,
    /// NaN when not provided.
    pub mult_deathhosp: f64,
    pub mult_nonhosp: f64,
    /// NaN when not provided.
    pub death_overall: f64,
    pub target_pop_size: f64,
}

impl Row {
    pub fn year(idx: usize) -> usize {
        idx / 12
    }
}

#[derive(Clone, Debug)]
pub struct Prepared {
    pub program: Program,
    pub waning: bool,
    pub months: usize,
    pub n_seasons: usize,
    pub rows: Vec<Row>,
    pub warnings: Vec<Issue>,
}

impl Prepared {
    /// Number of 12-month blocks including year 0.
    pub fn n_years(&self) -> usize {
        (self.rows.len() + 11) / 12
    }
}

struct Checker {
    errors: Vec<Issue>,
    warnings: Vec<Issue>,
}

impl Checker {
    fn err(&mut self, field: impl Into<String>, msg: impl Into<String>) {
        self.errors.push(Issue { field: field.into(), msg: msg.into() });
    }
    fn warn(&mut self, field: impl Into<String>, msg: impl Into<String>) {
        self.warnings.push(Issue { field: field.into(), msg: msg.into() });
    }

    fn check_ci(&mut self, prefix: &str, label: &str, ci: &Ci, required: bool, est_min: f64) {
        if !ci.any() {
            if required {
                self.err(format!("{prefix}.est"), format!("{label}: estimate, lower and upper CI are required."));
            }
            return;
        }
        let Some([est, lcl, ucl]) = ci.all() else {
            for (k, v) in [("est", ci.est), ("lcl", ci.lcl), ("ucl", ci.ucl)] {
                if v.is_none() {
                    self.err(format!("{prefix}.{k}"), format!("{label}: enter the estimate, lower and upper CI together."));
                }
            }
            return;
        };
        if !(est_min..=1.0).contains(&est) {
            self.err(format!("{prefix}.est"), format!("{label}: estimate must be between {}% and 100%.", est_min * 100.0));
        }
        if !(lcl < est && lcl >= -1.0) {
            self.err(format!("{prefix}.lcl"), format!("{label}: lower CI must be below the estimate and at least -100%."));
        }
        if !(ucl > est && ucl <= 1.0) {
            self.err(format!("{prefix}.ucl"), format!("{label}: upper CI must be above the estimate and at most 100%."));
        }
    }

    fn check_mults(&mut self, prefix: &str, label: &str, p: &SeasonParams, required: bool) {
        match p.mult_nonhosp {
            None if required => self.err(format!("{prefix}.mult_nonhosp"), format!("{label}: non-hospitalized per hospitalized ratio is required.")),
            Some(v) if !(v > 1.0) => self.err(format!("{prefix}.mult_nonhosp"), format!("{label}: non-hospitalized per hospitalized ratio must be greater than 1.")),
            _ => {}
        }
        match p.mult_ma {
            None if required => self.err(format!("{prefix}.mult_ma"), format!("{label}: proportion medically attended is required.")),
            Some(v) if !(0.0..=1.0).contains(&v) => self.err(format!("{prefix}.mult_ma"), format!("{label}: proportion medically attended must be between 0% and 100%.")),
            _ => {}
        }
        if let Some(v) = p.mult_deathhosp {
            if !(0.0..=1.0).contains(&v) {
                self.err(format!("{prefix}.mult_deathhosp"), format!("{label}: proportion of hospitalizations resulting in death must be between 0% and 100%."));
            }
        }
        if let Some(v) = p.death_overall {
            if !(v > 0.0 && v <= 1.0) {
                self.err(format!("{prefix}.death_overall"), format!("{label}: proportion of deaths occurring in hospital must be above 0% and at most 100%."));
            }
        }
    }

    fn check_months(&mut self, prefix: &str, label: &str, cov: &[Option<f64>], hosp: &[Option<f64>], range: std::ops::Range<usize>) {
        for j in range {
            match cov.get(j).copied().flatten() {
                None => self.err(format!("{prefix}coverage.{j}"), format!("{label} month {}: vaccine coverage is required (enter 0 if none).", j + 1)),
                Some(v) if !(0.0..=1.0).contains(&v) => self.err(format!("{prefix}coverage.{j}"), format!("{label} month {}: coverage must be between 0% and 100%.", j + 1)),
                _ => {}
            }
            match hosp.get(j).copied().flatten() {
                None => self.err(format!("{prefix}hosp.{j}"), format!("{label} month {}: number of hospitalizations is required.", j + 1)),
                Some(v) if !(v >= 0.0) => self.err(format!("{prefix}hosp.{j}"), format!("{label} month {}: hospitalizations cannot be negative.", j + 1)),
                _ => {}
            }
        }
    }
}

/// The workbook's rule: if VE against hospitalization is below VE against
/// illness, hospitalization VE (estimate and CI) is set equal to illness VE.
fn harmonise_ve(p: &mut SeasonParams, label: &str, c: &mut Checker, field: &str) {
    if let (Some(h), Some(i)) = (p.ve_hosp.all(), p.ve_ill.all()) {
        if h[0] < i[0] {
            p.ve_hosp = p.ve_ill;
            c.warn(
                format!("{field}.ve_hosp.est"),
                format!("{label}: VE against hospitalization is assumed to be equal to or higher than VE against illness; it has been set equal to VE against illness."),
            );
        }
    }
}

fn mean_of(vals: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let v: Vec<f64> = vals.flatten().collect();
    if v.is_empty() {
        None
    } else {
        Some(v.iter().sum::<f64>() / v.len() as f64)
    }
}

/// First non-missing value walking back from season `s` to season 1.
fn fallback<F: Fn(&SeasonParams) -> Option<f64>>(seasons: &[SeasonParams], s: usize, f: F) -> Option<f64> {
    (0..=s).rev().find_map(|k| seasons.get(k).and_then(&f))
}

pub fn prepare(input: &Inputs) -> Result<Prepared, Vec<Issue>> {
    let mut c = Checker { errors: Vec::new(), warnings: Vec::new() };

    let pop = match input.pop_size {
        Some(v) if v >= 1.0 && v.is_finite() => v,
        _ => {
            c.err("pop_size", "Size of target group must be a positive number (at least 1).");
            0.0
        }
    };
    let months = match input.months {
        Some(m) if m.fract() == 0.0 && (12.0..=48.0).contains(&m) => m as usize,
        _ => {
            c.err("months", "Number of months must be a whole number between 12 and 48.");
            return Err(c.errors);
        }
    };
    let n_seasons = (months + 11) / 12;

    let mut seasons: Vec<SeasonParams> = input.seasons.iter().take(n_seasons).cloned().collect();
    seasons.resize(n_seasons, SeasonParams::default());
    for (s, p) in seasons.iter_mut().enumerate() {
        harmonise_ve(p, &format!("Season {}", s + 1), &mut c, &format!("seasons.{s}"));
    }
    let mut y0 = input.year0.params.clone();
    if !input.default_year0 {
        harmonise_ve(&mut y0, "Season 0", &mut c, "year0.params");
    }

    for (s, p) in seasons.iter().enumerate() {
        let pre = format!("seasons.{s}");
        let label = format!("Season {}", s + 1);
        let req = s == 0;
        c.check_ci(&format!("{pre}.ve_hosp"), &format!("{label} VE against hospitalization"), &p.ve_hosp, req, if req { 0.0 } else { -1.0 });
        c.check_ci(&format!("{pre}.ve_ill"), &format!("{label} VE against mild illness"), &p.ve_ill, req, -1.0);
        c.check_mults(&pre, &label, p, req);
        if p.death_overall.is_some() && fallback(&seasons, s, |q| q.mult_deathhosp).is_none() {
            c.err(format!("{pre}.death_overall"), format!("{label}: enter the proportion of hospitalizations resulting in death before the proportion of deaths occurring in hospital."));
        }
    }
    c.check_months("", "Season", &input.coverage, &input.hosp, 0..months);

    if !input.default_year0 {
        c.check_ci("year0.params.ve_hosp", "Season 0 VE against hospitalization", &y0.ve_hosp, true, -1.0);
        c.check_ci("year0.params.ve_ill", "Season 0 VE against mild illness", &y0.ve_ill, true, -1.0);
        c.check_mults("year0.params", "Season 0", &y0, true);
        if y0.death_overall.is_some() && y0.mult_deathhosp.is_none() {
            c.err("year0.params.death_overall", "Season 0: enter the proportion of hospitalizations resulting in death before the proportion of deaths occurring in hospital.");
        }
        c.check_months("year0.", "Season 0", &input.year0.coverage, &input.year0.hosp, 0..12);
    }

    if !c.errors.is_empty() {
        return Err(c.errors);
    }

    let cov: Vec<f64> = (0..months).map(|j| input.coverage[j].unwrap()).collect();
    let hosp: Vec<f64> = (0..months).map(|j| input.hosp[j].unwrap()).collect();
    let season_range = |s: usize| (s * 12)..((s + 1) * 12).min(months);
    let cov_tot: Vec<f64> = (0..n_seasons).map(|s| cov[season_range(s)].iter().sum()).collect();
    let hosp_tot: Vec<f64> = (0..n_seasons).map(|s| hosp[season_range(s)].iter().sum()).collect();

    for s in 0..n_seasons {
        if cov_tot[s] > 1.0 + 1e-9 {
            c.err(format!("season_total.{s}"), format!("Season {} total vaccine coverage exceeds 100%.", s + 1));
        }
        let ratio = fallback(&seasons, s, |q| q.mult_nonhosp).unwrap_or(0.0);
        if hosp_tot[s] * (1.0 + ratio) > pop {
            c.warn(format!("season_hosp_total.{s}"), format!("Season {}: annual infections (hospitalizations x (1 + non-hospitalized ratio)) exceed the target population; results will be invalid. Check the multiplier and monthly hospitalizations.", s + 1));
        }
    }
    if !c.errors.is_empty() {
        return Err(c.errors);
    }

    // Year 0: default = monthly shape averaged across seasons x average season total.
    let (y0_cov, y0_hosp, y0p): (Vec<f64>, Vec<f64>, SeasonParams) = if input.default_year0 {
        let shape = |vals: &[f64], tot: &[f64]| -> Vec<f64> {
            if n_seasons == 1 {
                return vals[0..12].to_vec();
            }
            let avg_tot = tot.iter().sum::<f64>() / n_seasons as f64;
            (0..12)
                .map(|k| {
                    let props: Vec<f64> = (0..n_seasons)
                        .filter(|&s| s * 12 + k < months && tot[s] > 0.0)
                        .map(|s| vals[s * 12 + k] / tot[s])
                        .collect();
                    if props.is_empty() {
                        0.0
                    } else {
                        props.iter().sum::<f64>() / props.len() as f64 * avg_tot
                    }
                })
                .collect()
        };
        let yc = if input.program == Program::Actual { shape(&cov, &cov_tot) } else { vec![0.0; 12] };
        let yh = shape(&hosp, &hosp_tot);
        let avg = |f: &dyn Fn(&SeasonParams) -> Option<f64>| mean_of(seasons.iter().map(f));
        let p = SeasonParams {
            ve_hosp: Ci { est: avg(&|q| q.ve_hosp.est), lcl: avg(&|q| q.ve_hosp.lcl), ucl: avg(&|q| q.ve_hosp.ucl) },
            ve_ill: Ci { est: avg(&|q| q.ve_ill.est), lcl: avg(&|q| q.ve_ill.lcl), ucl: avg(&|q| q.ve_ill.ucl) },
            mult_nonhosp: avg(&|q| q.mult_nonhosp),
            mult_ma: avg(&|q| q.mult_ma),
            mult_deathhosp: avg(&|q| q.mult_deathhosp),
            death_overall: avg(&|q| q.death_overall),
        };
        (yc, yh, p)
    } else {
        (
            input.year0.coverage[..12].iter().map(|v| v.unwrap()).collect(),
            input.year0.hosp[..12].iter().map(|v| v.unwrap()).collect(),
            y0,
        )
    };

    let nan = f64::NAN;
    let mk = |cov: f64, hosp: f64, ill: [f64; 3], hos: [f64; 3], p: (f64, f64, f64, f64)| Row {
        mnth_coverage: cov,
        mnth_hosp: hosp,
        adjve_ill: ill,
        adjve_hosp: hos,
        mult_ma: p.0,
        mult_deathhosp: p.1,
        mult_nonhosp: p.2,
        death_overall: p.3,
        target_pop_size: pop,
    };

    let mut rows = Vec::with_capacity(12 + months);
    let y0_ill = y0p.ve_ill.all().unwrap();
    let y0_hos = y0p.ve_hosp.all().unwrap();
    let y0_mult = (
        y0p.mult_ma.unwrap(),
        y0p.mult_deathhosp.unwrap_or(nan),
        y0p.mult_nonhosp.unwrap(),
        y0p.death_overall.unwrap_or(nan),
    );
    for k in 0..12 {
        rows.push(mk(y0_cov[k], y0_hosp[k], y0_ill, y0_hos, y0_mult));
    }
    for j in 0..months {
        let s = j / 12;
        let ci = |g: &dyn Fn(&SeasonParams) -> Ci| -> [f64; 3] {
            [
                fallback(&seasons, s, |q| g(q).est).unwrap(),
                fallback(&seasons, s, |q| g(q).lcl).unwrap(),
                fallback(&seasons, s, |q| g(q).ucl).unwrap(),
            ]
        };
        let mult = (
            fallback(&seasons, s, |q| q.mult_ma).unwrap(),
            fallback(&seasons, s, |q| q.mult_deathhosp).unwrap_or(nan),
            fallback(&seasons, s, |q| q.mult_nonhosp).unwrap(),
            fallback(&seasons, s, |q| q.death_overall).unwrap_or(nan),
        );
        rows.push(mk(cov[j], hosp[j], ci(&|q| q.ve_ill), ci(&|q| q.ve_hosp), mult));
    }

    Ok(Prepared {
        program: input.program,
        waning: input.ve_assumption == VeAssumption::Waning,
        months,
        n_seasons,
        rows,
        warnings: c.warnings,
    })
}
