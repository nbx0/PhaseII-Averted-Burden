//! Command-line driver used for validation against the original R scripts.
//!
//!   avb api     <request.json>                      raw JSON API call
//!   avb export  <inputs.json>                       monthly model table as CSV (R `Export` sheet)
//!   avb results <inputs.json> [nsim] [seed]         long-format results CSV

use std::process::ExitCode;

use avb_engine::api::{handle, handle_request, Request};
use avb_engine::inputs::{prepare, Inputs};
use serde_json::Value;

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("cannot read {path}: {e}");
        std::process::exit(2);
    })
}

fn csv_num(x: f64) -> String {
    if x.is_nan() {
        "NA".into()
    } else {
        format!("{x:.17e}")
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let usage = "usage: avb <api|export|results> <file.json> [nsim] [seed]";
    if args.len() < 3 {
        eprintln!("{usage}");
        return ExitCode::from(2);
    }
    let text = read(&args[2]);
    match args[1].as_str() {
        "api" => {
            println!("{}", handle(&text, &mut |_, _| {}));
        }
        "export" => {
            let inputs: Inputs = serde_json::from_str(&text).expect("invalid inputs JSON");
            let p = match prepare(&inputs) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{}", serde_json::to_string_pretty(&e).unwrap());
                    return ExitCode::FAILURE;
                }
            };
            let scen = if p.program == avb_engine::inputs::Program::Actual { 1 } else { 2 };
            let ve = if p.waning { "Waning VE, cubic function (default)" } else { "Constant VE for 8 months" };
            println!("scenario,mnth_coverage,mnth_hosp,adjve_ill,adjve_ill_lcl,adjve_ill_ucl,adjve_hosp,adjve_hosp_lcl,adjve_hosp_ucl,mult_ma,mult_deathhosp,mult_nonhosp,death_overall,target_pop_size,deployment,seasonality,VE_assumption");
            for r in &p.rows {
                let cols = [
                    r.mnth_coverage,
                    r.mnth_hosp,
                    r.adjve_ill[0],
                    r.adjve_ill[1],
                    r.adjve_ill[2],
                    r.adjve_hosp[0],
                    r.adjve_hosp[1],
                    r.adjve_hosp[2],
                    r.mult_ma,
                    r.mult_deathhosp,
                    r.mult_nonhosp,
                    r.death_overall,
                    r.target_pop_size,
                ];
                let body: Vec<String> = cols.iter().map(|&x| csv_num(x)).collect();
                println!("{scen},{},0,0,\"{ve}\"", body.join(","));
            }
        }
        "results" => {
            let inputs: Inputs = serde_json::from_str(&text).expect("invalid inputs JSON");
            let nsim = args.get(3).map_or(5000, |s| s.parse().expect("nsim"));
            let seed = args.get(4).map_or(123, |s| s.parse().expect("seed"));
            let v = handle_request(Request::Run { inputs, nsim, seed }, &mut |_, _| {});
            if v["ok"] != Value::Bool(true) {
                eprintln!("{}", serde_json::to_string_pretty(&v["errors"]).unwrap());
                return ExitCode::FAILURE;
            }
            let num = |x: &Value| x.as_f64().map_or("NA".to_string(), csv_num);
            println!("year,metric,mean,lcl,ucl,param");
            let metrics = v["metrics"].as_array().unwrap();
            for (b, label) in v["labels"].as_array().unwrap().iter().enumerate() {
                for (k, m) in metrics.iter().enumerate() {
                    println!(
                        "{},{},{},{},{},{}",
                        label.as_str().unwrap(),
                        m.as_str().unwrap(),
                        num(&v["mean"][b][k]),
                        num(&v["lcl"][b][k]),
                        num(&v["ucl"][b][k]),
                        num(&v["point"][b][k]),
                    );
                }
            }
        }
        _ => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
