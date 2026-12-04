//! Random variate generation (xoshiro256** core).
//!
//! Distributions mirror what the R reference script draws (`rpois`, `rbinom`,
//! `rbeta`). Streams are reproducible for a given seed but are not bit-identical
//! to R's Mersenne-Twister streams.

pub struct Rng {
    s: [u64; 4],
    spare_normal: Option<f64>,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut z = seed;
        let mut next = || {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        let s = [next(), next(), next(), next()];
        Rng { s, spare_normal: None }
    }

    fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform on the open interval (0, 1).
    pub fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) * (1.0 / 9_007_199_254_740_992.0)
    }

    pub fn normal(&mut self) -> f64 {
        if let Some(z) = self.spare_normal.take() {
            return z;
        }
        loop {
            let u = 2.0 * self.uniform() - 1.0;
            let v = 2.0 * self.uniform() - 1.0;
            let s = u * u + v * v;
            if s > 0.0 && s < 1.0 {
                let m = (-2.0 * s.ln() / s).sqrt();
                self.spare_normal = Some(v * m);
                return u * m;
            }
        }
    }

    /// Gamma(shape, 1) via Marsaglia & Tsang (2000).
    pub fn gamma(&mut self, shape: f64) -> f64 {
        if !(shape > 0.0) {
            return f64::NAN;
        }
        if shape < 1.0 {
            let g = self.gamma(shape + 1.0);
            return g * self.uniform().powf(1.0 / shape);
        }
        let d = shape - 1.0 / 3.0;
        let c = 1.0 / (9.0 * d).sqrt();
        loop {
            let x = self.normal();
            let mut v = 1.0 + c * x;
            if v <= 0.0 {
                continue;
            }
            v = v * v * v;
            let u = self.uniform();
            let x2 = x * x;
            if u < 1.0 - 0.0331 * x2 * x2 {
                return d * v;
            }
            if u.ln() < 0.5 * x2 + d * (1.0 - v + v.ln()) {
                return d * v;
            }
        }
    }

    pub fn beta(&mut self, a: f64, b: f64) -> f64 {
        let x = self.gamma(a);
        let y = self.gamma(b);
        x / (x + y)
    }

    /// Poisson(lam). Inversion for small means, PTRS (Hormann 1993) otherwise.
    pub fn poisson(&mut self, lam: f64) -> f64 {
        if lam.is_nan() || lam < 0.0 {
            return f64::NAN;
        }
        if lam == 0.0 {
            return 0.0;
        }
        if lam < 10.0 {
            let l = (-lam).exp();
            let mut k = 0.0;
            let mut p = 1.0;
            loop {
                p *= self.uniform();
                if p <= l {
                    return k;
                }
                k += 1.0;
            }
        }
        let slam = lam.sqrt();
        let loglam = lam.ln();
        let b = 0.931 + 2.53 * slam;
        let a = -0.059 + 0.02483 * b;
        let invalpha = 1.1239 + 1.1328 / (b - 3.4);
        let vr = 0.9277 - 3.6224 / (b - 2.0);
        loop {
            let u = self.uniform() - 0.5;
            let v = self.uniform();
            let us = 0.5 - u.abs();
            let k = ((2.0 * a / us + b) * u + lam + 0.43).floor();
            if us >= 0.07 && v <= vr {
                return k;
            }
            if k < 0.0 || (us < 0.013 && v > us) {
                continue;
            }
            if v.ln() + invalpha.ln() - (a / (us * us) + b).ln()
                <= -lam + k * loglam - loggam(k + 1.0)
            {
                return k;
            }
        }
    }

    /// Binomial(n, p) with integer-valued `n`. Inversion for small n*p, BTRS otherwise.
    pub fn binomial(&mut self, n: f64, p: f64) -> f64 {
        if n.is_nan() || p.is_nan() || n < 0.0 || !(0.0..=1.0).contains(&p) {
            return f64::NAN;
        }
        if n == 0.0 || p == 0.0 {
            return 0.0;
        }
        if p == 1.0 {
            return n;
        }
        if p > 0.5 {
            return n - self.binomial(n, 1.0 - p);
        }
        let q = 1.0 - p;
        if n * p < 10.0 {
            let s = p / q;
            let a = (n + 1.0) * s;
            let r0 = q.powf(n);
            'restart: loop {
                let mut r = r0;
                let mut u = self.uniform();
                let mut x = 0.0;
                loop {
                    if u < r {
                        return x;
                    }
                    u -= r;
                    x += 1.0;
                    if x > n || r < 1e-300 {
                        continue 'restart;
                    }
                    r *= a / x - s;
                }
            }
        }
        let spq = (n * p * q).sqrt();
        let b = 1.15 + 2.53 * spq;
        let a = -0.0873 + 0.0248 * b + 0.01 * p;
        let c = n * p + 0.5;
        let vr = 0.92 - 4.2 / b;
        let alpha = (2.83 + 5.1 / b) * spq;
        let lpq = (p / q).ln();
        let m = ((n + 1.0) * p).floor();
        let h = loggam(m + 1.0) + loggam(n - m + 1.0);
        loop {
            let u = self.uniform() - 0.5;
            let v = self.uniform();
            let us = 0.5 - u.abs();
            let k = ((2.0 * a / us + b) * u + c).floor();
            if k < 0.0 || k > n {
                continue;
            }
            if us >= 0.07 && v <= vr {
                return k;
            }
            let lv = (v * alpha / (a / (us * us) + b)).ln();
            if lv <= h - loggam(k + 1.0) - loggam(n - k + 1.0) + (k - m) * lpq {
                return k;
            }
        }
    }
}

/// log(Gamma(x)) for x >= 1 (Stirling series with upward shift).
pub fn loggam(x: f64) -> f64 {
    const A: [f64; 10] = [
        8.333333333333333e-02,
        -2.777777777777778e-03,
        7.936507936507937e-04,
        -5.952380952380952e-04,
        8.417508417508418e-04,
        -1.917526917526918e-03,
        6.410256410256410e-03,
        -2.955065359477124e-02,
        1.796443723688307e-01,
        -1.39243221690590e+00,
    ];
    if x == 1.0 || x == 2.0 {
        return 0.0;
    }
    let n = if x < 7.0 { (7.0 - x) as i64 } else { 0 };
    let mut x0 = x + n as f64;
    let x2 = (1.0 / x0) * (1.0 / x0);
    let lg2pi = 1.837_877_066_409_345_3;
    let mut gl0 = A[9];
    for k in (0..9).rev() {
        gl0 *= x2;
        gl0 += A[k];
    }
    let mut gl = gl0 / x0 + 0.5 * lg2pi + (x0 - 0.5) * x0.ln() - x0;
    if x < 7.0 {
        for _ in 0..n {
            gl -= (x0 - 1.0).ln();
            x0 -= 1.0;
        }
    }
    gl
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_var(xs: &[f64]) -> (f64, f64) {
        let n = xs.len() as f64;
        let m = xs.iter().sum::<f64>() / n;
        let v = xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (n - 1.0);
        (m, v)
    }

    #[test]
    fn loggam_matches_factorials() {
        let mut f = 1.0f64;
        for k in 1..30 {
            f *= k as f64;
            assert!((loggam(k as f64 + 1.0) - f.ln()).abs() < 1e-9, "k={k}");
        }
    }

    #[test]
    fn poisson_moments() {
        let mut r = Rng::new(1);
        for &lam in &[0.5, 4.0, 25.0, 1234.5, 2.5e6] {
            let xs: Vec<f64> = (0..40_000).map(|_| r.poisson(lam)).collect();
            let (m, v) = mean_var(&xs);
            let se = (lam / xs.len() as f64).sqrt();
            assert!((m - lam).abs() < 5.0 * se, "lam={lam} mean={m}");
            assert!((v / lam - 1.0).abs() < 0.05, "lam={lam} var={v}");
        }
    }

    #[test]
    fn binomial_moments() {
        let mut r = Rng::new(2);
        for &(n, p) in &[(20.0, 0.1), (1000.0, 0.004), (500_000.0, 0.37), (2_000_000.0, 0.9)] {
            let xs: Vec<f64> = (0..40_000).map(|_| r.binomial(n, p)).collect();
            let (m, v) = mean_var(&xs);
            let mu = n * p;
            let var = n * p * (1.0 - p);
            let se = (var / xs.len() as f64).sqrt();
            assert!((m - mu).abs() < 5.0 * se, "n={n} p={p} mean={m}");
            assert!((v / var - 1.0).abs() < 0.05, "n={n} p={p} var={v}");
        }
    }

    #[test]
    fn beta_moments() {
        let mut r = Rng::new(3);
        let (a, b) = (2.3, 3.7);
        let xs: Vec<f64> = (0..40_000).map(|_| r.beta(a, b)).collect();
        let (m, v) = mean_var(&xs);
        assert!((m - a / (a + b)).abs() < 0.005);
        let var = a * b / ((a + b) * (a + b) * (a + b + 1.0));
        assert!((v / var - 1.0).abs() < 0.05);
    }
}
