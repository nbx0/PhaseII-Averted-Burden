//! Coverage / deployment scenarios (port of the workbook's `Run_Scenarios`
//! macro and the "Scen Hypothetical vaccine model" sheet).

use serde::{Deserialize, Serialize};

use crate::engine::{param_curves, param_months, point, year_index};
use crate::inputs::{Issue, Prepared, Program};
use crate::model::{self, HOSP};
use crate::results::{bucket_sums, metrics, N_METRICS};

#[derive(Deserialize, Serialize, Default, Clone, Debug)]
pub struct ScenarioInput {
    /// Alternative seasonal (cumulative) coverage levels: [level][season].
    #[serde(default)]
    pub coverage: Vec<Vec<Option<f64>>>,
    /// Alternative deployment strategies: [strategy][season][month] as a share
    /// of the seasonal coverage achieved in that month.
    #[serde(default)]
    pub strategies: Vec<Vec<Vec<Option<f64>>>>,
}

#[derive(Serialize)]
pub struct ScenarioRun {
    pub level: usize,
    pub strategy: usize,
    /// [bucket][metric]; buckets are Overall, year 1, year 2, ...
    pub buckets: Vec<[f64; N_METRICS]>,
}

#[derive(Serialize)]
pub struct ScenarioOutput {
    /// Coverage per season for each level (index 0 = base); `None` when not used.
    pub levels: Vec<Option<Vec<f64>>>,
    /// Monthly shares per season for each strategy (index 0 = base).
    pub strategies: Vec<Option<Vec<Vec<f64>>>>,
    pub runs: Vec<ScenarioRun>,
}

const TOL: f64 = 1e-6;

pub fn run(p: &Prepared, sc: &ScenarioInput) -> Result<ScenarioOutput, Vec<Issue>> {
    let months = p.months;
    let n_seasons = p.n_seasons;
    let season_len = |s: usize| ((s + 1) * 12).min(months) - s * 12;
    let cov = |s: usize, k: usize| p.rows[12 + s * 12 + k].mnth_coverage;
    let mut errors = Vec::new();
    let mut err = |f: String, m: String| errors.push(Issue { field: f, msg: m });

    let base_cov: Vec<f64> = (0..n_seasons).map(|s| (0..season_len(s)).map(|k| cov(s, k)).sum()).collect();
    let mut levels: Vec<Option<Vec<f64>>> = vec![Some(base_cov.clone())];
    for i in 0..4 {
        let vals: Vec<Option<f64>> = (0..n_seasons)
            .map(|s| sc.coverage.get(i).and_then(|v| v.get(s)).copied().flatten())
            .collect();
        if vals.iter().all(|v| v.is_none()) {
            levels.push(None);
            continue;
        }
        let mut ok = true;
        for (s, v) in vals.iter().enumerate() {
            match v {
                None => {
                    ok = false;
                    err(format!("scen.coverage.{i}.{s}"), format!("Coverage {}: enter a value for season {}.", i + 1, s + 1));
                }
                Some(x) if !(0.0..=1.0).contains(x) => {
                    ok = false;
                    err(format!("scen.coverage.{i}.{s}"), format!("Coverage {}, season {}: must be between 0% and 100%.", i + 1, s + 1));
                }
                _ => {}
            }
        }
        levels.push(if ok { Some(vals.iter().map(|v| v.unwrap()).collect()) } else { None });
    }

    let base_shares: Vec<Vec<f64>> = (0..n_seasons)
        .map(|s| {
            (0..season_len(s))
                .map(|k| if base_cov[s] > 0.0 { cov(s, k) / base_cov[s] } else { 0.0 })
                .collect()
        })
        .collect();
    let mut strategies: Vec<Option<Vec<Vec<f64>>>> = vec![Some(base_shares)];
    for j in 0..4 {
        let get = |s: usize, k: usize| {
            sc.strategies.get(j).and_then(|v| v.get(s)).and_then(|v| v.get(k)).copied().flatten()
        };
        let any = (0..n_seasons).any(|s| (0..season_len(s)).any(|k| get(s, k).is_some()));
        if !any {
            strategies.push(None);
            continue;
        }
        let mut ok = true;
        let mut shares = Vec::with_capacity(n_seasons);
        for s in 0..n_seasons {
            let v: Vec<f64> = (0..season_len(s)).map(|k| get(s, k).unwrap_or(0.0)).collect();
            if let Some(k) = v.iter().position(|x| !(0.0..=1.0).contains(x)) {
                ok = false;
                err(format!("scen.strategies.{j}.{s}.{k}"), format!("Strategy {}, season {}: monthly shares must be between 0% and 100%.", j + 1, s + 1));
            }
            let total: f64 = v.iter().sum();
            if (total - 1.0).abs() > TOL {
                ok = false;
                err(
                    format!("scen.strategy_total.{j}.{s}"),
                    format!("Strategy {}, season {}: monthly shares must sum to 100% (currently {:.1}%).", j + 1, s + 1, total * 100.0),
                );
            }
            shares.push(v);
        }
        strategies.push(if ok { Some(shares) } else { None });
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    // Baseline burden without vaccination: for an actual programme, the
    // counterfactual hospitalizations estimated by the main model.
    let baseline: Vec<f64> = if p.program == Program::Actual {
        point(p).absence[HOSP].clone()
    } else {
        p.rows.iter().map(|r| r.mnth_hosp).collect()
    };
    let t_len = p.rows.len();
    let year_of = year_index(t_len);

    let mut runs = Vec::new();
    for (li, level) in levels.iter().enumerate() {
        let Some(level) = level else { continue };
        for (si, strat) in strategies.iter().enumerate() {
            let Some(strat) = strat else { continue };
            let mut c: Vec<f64> = p.rows[..12].iter().map(|r| r.mnth_coverage).collect();
            for s in 0..n_seasons {
                for k in 0..season_len(s) {
                    c.push(level[s] * strat[s][k]);
                }
            }
            let months_in = param_months(p, Some(&baseline), Some(&c));
            let curves = param_curves(p, &months_in);
            let mo = model::run(false, &months_in, &year_of, &curves);
            runs.push(ScenarioRun {
                level: li,
                strategy: si,
                buckets: bucket_sums(&mo).iter().map(metrics).collect(),
            });
        }
    }
    Ok(ScenarioOutput { levels, strategies, runs })
}
