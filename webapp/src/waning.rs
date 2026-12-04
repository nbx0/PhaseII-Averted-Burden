//! Waning vaccine effectiveness (port of `waning_ve()` in R/HelperFunction.R).

/// Brent's one-dimensional minimiser; a direct port of R's `optimize()`
/// (`Brent_fmin` in src/library/stats/src/optimize.c).
pub fn brent_fmin<F: Fn(f64) -> f64>(ax: f64, bx: f64, f: F, tol: f64) -> f64 {
    let c = (3.0 - 5f64.sqrt()) * 0.5;
    let eps = f64::EPSILON.sqrt();

    let mut a = ax;
    let mut b = bx;
    let mut v = a + c * (b - a);
    let mut w = v;
    let mut x = v;
    let mut d: f64 = 0.0;
    let mut e: f64 = 0.0;
    let mut fx = f(x);
    let mut fv = fx;
    let mut fw = fx;
    let tol3 = tol / 3.0;

    loop {
        let xm = (a + b) * 0.5;
        let tol1 = eps * x.abs() + tol3;
        let t2 = tol1 * 2.0;
        if (x - xm).abs() <= t2 - (b - a) * 0.5 {
            break;
        }
        let mut p = 0.0;
        let mut q = 0.0;
        let mut r = 0.0;
        if e.abs() > tol1 {
            r = (x - w) * (fx - fv);
            q = (x - v) * (fx - fw);
            p = (x - v) * q - (x - w) * r;
            q = (q - r) * 2.0;
            if q > 0.0 {
                p = -p;
            } else {
                q = -q;
            }
            r = e;
            e = d;
        }
        if p.abs() >= (q * 0.5 * r).abs() || p <= q * (a - x) || p >= q * (b - x) {
            e = if x < xm { b - x } else { a - x };
            d = c * e;
        } else {
            d = p / q;
            let u = x + d;
            if u - a < t2 || b - u < t2 {
                d = tol1;
                if x >= xm {
                    d = -d;
                }
            }
        }
        let u = if d.abs() >= tol1 {
            x + d
        } else if d > 0.0 {
            x + tol1
        } else {
            x - tol1
        };
        let fu = f(u);
        if fu <= fx {
            if u < x {
                b = x;
            } else {
                a = x;
            }
            v = w;
            w = x;
            x = u;
            fv = fw;
            fw = fx;
            fx = fu;
        } else {
            if u < x {
                a = u;
            } else {
                b = u;
            }
            if fu <= fw || w == x {
                v = w;
                fv = fw;
                w = u;
                fw = fu;
            } else if fu <= fv || v == x || v == w {
                v = u;
                fv = fu;
            }
        }
    }
    x
}

/// Cubic decline of VE (in %) `months` after vaccination, floored at zero.
pub fn cubic_ve(starting_ve: f64, months: f64) -> f64 {
    let ve = starting_ve + (-1.37 * 2.0 * months) + (0.18 * 4.0 * (months * months))
        - (0.03 * 8.0 * (months * months * months));
    if ve < 0.0 {
        0.0
    } else {
        ve
    }
}

/// Mean VE over the first 8 months, using R's two-pass `mean()`.
fn average_ve(starting_ve: f64) -> f64 {
    let mut vals = [0.0; 8];
    for (m, v) in vals.iter_mut().enumerate() {
        *v = cubic_ve(starting_ve, m as f64);
    }
    let mean = vals.iter().sum::<f64>() / 8.0;
    if !mean.is_finite() {
        return mean;
    }
    let t: f64 = vals.iter().map(|x| x - mean).sum();
    mean + t / 8.0
}

pub struct Waning {
    /// Optimised starting VE (%).
    pub start: f64,
    /// VE (%) by months since vaccination, 0..num_months-1.
    pub months: Vec<f64>,
    /// Absolute month-on-month VE drop (%), first element 0.
    pub diff: Vec<f64>,
}

/// Starting VE whose 8-month average equals `report_ve`, plus the monthly curve.
pub fn waning_ve(report_ve: f64, num_months: usize) -> Waning {
    let target = if report_ve < 1.0 { report_ve * 100.0 } else { report_ve };
    let start = brent_fmin(
        0.0,
        100.0,
        |s| (average_ve(s) - target).abs(),
        f64::EPSILON.powf(0.25),
    );
    let months: Vec<f64> = (0..num_months).map(|m| cubic_ve(start, m as f64)).collect();
    let mut diff = vec![0.0; num_months];
    for m in 1..num_months {
        diff[m] = (months[m] - months[m - 1]).abs();
    }
    Waning { start, months, diff }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brent_finds_quadratic_minimum() {
        let x = brent_fmin(0.0, 10.0, |x| (x - 3.3) * (x - 3.3), 1e-8);
        assert!((x - 3.3).abs() < 1e-6);
    }

    #[test]
    fn waning_average_matches_target() {
        for &ve in &[0.2, 0.45, 0.6, 0.7] {
            let w = waning_ve(ve, 24);
            let avg = w.months[..8].iter().sum::<f64>() / 8.0;
            assert!((avg - ve * 100.0).abs() < 1e-3, "ve={ve} avg={avg}");
            assert!(w.months[8..].iter().all(|&v| v == 0.0));
        }
    }
}
