//! JSON request/response API shared by the WebAssembly module and the CLI.

use serde::Deserialize;
use serde_json::{json, Value};

use crate::engine::{monte_carlo, point};
use crate::inputs::{prepare, Inputs, Issue, Prepared};
use crate::model::Monthly;
use crate::results::{bucket_sums, metric_names, metrics};
use crate::scenarios::{self, ScenarioInput};

pub const MAX_NSIM: usize = 50_000;

fn default_nsim() -> usize {
    5000
}
fn default_seed() -> u64 {
    123
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    /// Point estimates plus Monte Carlo uncertainty intervals.
    Run {
        inputs: Inputs,
        #[serde(default = "default_nsim")]
        nsim: usize,
        #[serde(default = "default_seed")]
        seed: u64,
    },
    /// Point estimates only.
    Point { inputs: Inputs },
    /// Coverage / deployment scenarios (point estimates).
    Scenarios { inputs: Inputs, scenarios: ScenarioInput },
}

fn fail(errors: Vec<Issue>) -> Value {
    json!({ "ok": false, "errors": errors })
}

fn bucket_labels(n_years: usize) -> Vec<String> {
    std::iter::once("Overall".to_string())
        .chain((1..n_years).map(|y| y.to_string()))
        .collect()
}

/// Whether any month in each bucket has a hospital death multiplier.
fn has_deaths(p: &Prepared) -> Vec<bool> {
    let t_len = p.rows.len();
    let any = |r: std::ops::Range<usize>| p.rows[r].iter().any(|row| !row.mult_deathhosp.is_nan());
    std::iter::once(any(12..t_len))
        .chain((1..p.n_years()).map(|y| any(y * 12..((y + 1) * 12).min(t_len))))
        .collect()
}

fn monthly_json(mo: &Monthly) -> Value {
    let names = ["hosp", "nohosp", "maill", "death"];
    let mut m = serde_json::Map::new();
    for (o, n) in names.iter().enumerate() {
        m.insert(format!("absence_{n}"), json!(mo.absence[o]));
        m.insert(format!("presence_{n}"), json!(mo.presence[o]));
    }
    m.insert("vaccinated".into(), json!(mo.vax));
    Value::Object(m)
}

fn susceptible_warning(mo: &Monthly, warnings: &mut Vec<Issue>) {
    if mo.min_susceptible < 0.0 {
        warnings.push(Issue {
            field: String::new(),
            msg: "The susceptible population became negative during the simulation; inputs (hospitalizations, multipliers or coverage) are inconsistent with the target group size and results are invalid.".into(),
        });
    }
}

pub fn handle_request(req: Request, progress: &mut dyn FnMut(usize, usize)) -> Value {
    match req {
        Request::Point { inputs } => match prepare(&inputs) {
            Err(e) => fail(e),
            Ok(p) => {
                let mo = point(&p);
                let mut warnings = p.warnings.clone();
                susceptible_warning(&mo, &mut warnings);
                let pts: Vec<_> = bucket_sums(&mo).iter().map(metrics).collect();
                json!({
                    "ok": true,
                    "warnings": warnings,
                    "metrics": metric_names(),
                    "labels": bucket_labels(p.n_years()),
                    "has_deaths": has_deaths(&p),
                    "point": pts,
                    "monthly": monthly_json(&mo),
                    "table": p.rows,
                })
            }
        },
        Request::Run { inputs, nsim, seed } => {
            if nsim == 0 || nsim > MAX_NSIM {
                return fail(vec![Issue {
                    field: "nsim".into(),
                    msg: format!("Number of simulations must be between 1 and {MAX_NSIM}."),
                }]);
            }
            match prepare(&inputs) {
                Err(e) => fail(e),
                Ok(p) => {
                    let mo = point(&p);
                    let mut warnings = p.warnings.clone();
                    susceptible_warning(&mo, &mut warnings);
                    let pts: Vec<_> = bucket_sums(&mo).iter().map(metrics).collect();
                    let mc = monte_carlo(&p, nsim, seed, progress);
                    json!({
                        "ok": true,
                        "warnings": warnings,
                        "metrics": metric_names(),
                        "labels": bucket_labels(p.n_years()),
                        "has_deaths": has_deaths(&p),
                        "point": pts,
                        "mean": mc.mean,
                        "lcl": mc.lcl,
                        "ucl": mc.ucl,
                        "nsim": nsim,
                        "seed": seed,
                        "monthly": monthly_json(&mo),
                        "table": p.rows,
                    })
                }
            }
        }
        Request::Scenarios { inputs, scenarios: sc } => match prepare(&inputs) {
            Err(e) => fail(e),
            Ok(p) => match scenarios::run(&p, &sc) {
                Err(e) => fail(e),
                Ok(out) => json!({
                    "ok": true,
                    "warnings": p.warnings,
                    "metrics": metric_names(),
                    "labels": bucket_labels(p.n_years()),
                    "has_deaths": has_deaths(&p),
                    "levels": out.levels,
                    "strategies": out.strategies,
                    "runs": out.runs,
                }),
            },
        },
    }
}

/// Parse a JSON request and return a JSON response string.
pub fn handle(request: &str, progress: &mut dyn FnMut(usize, usize)) -> String {
    let value = match serde_json::from_str::<Request>(request) {
        Ok(req) => handle_request(req, progress),
        Err(e) => fail(vec![Issue { field: String::new(), msg: format!("Invalid request: {e}") }]),
    };
    value.to_string()
}
