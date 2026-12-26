//! Pure-integer statistical engine for DataPlot (`i128`/`i64`, zero floats).
//! Computes Count (N), Sum, Mean, Median, Min, Max, Q1, Q3, IQR, Tukey whiskers,
//! Sample & Population StdDev (`isqrt`), Pearson `r` (thousandths), `R²`,
//! OLS linear regression `y = mx + b`, and Histogram bins.

use alloc::{format, string::String, vec, vec::Vec};

use crate::fixed::{fmt_milli_2dp, fmt_q2_compact, isqrt_u128, round_div_i128, SCALE};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnStats {
    pub count: usize,
    pub sum: i64,
    pub mean: i64,
    pub median: i64,
    pub min: i64,
    pub max: i64,
    pub q1: i64,
    pub q3: i64,
    pub iqr: i64,
    pub whisker_low: i64,
    pub whisker_high: i64,
    pub outliers: Vec<i64>,
    /// Sample standard deviation (`ddof = 1`, Q2 hundredths). `0` when `count < 2`.
    pub stddev: i64,
    /// Population standard deviation (`ddof = 0`, Q2 hundredths).
    pub stddev_pop: i64,
}

impl ColumnStats {
    pub fn compute(values: &[i64]) -> Option<Self> {
        let n = values.len();
        if n == 0 {
            return None;
        }
        let mut sorted = values.to_vec();
        sorted.sort_unstable();

        let sum_i128: i128 = sorted.iter().map(|&v| v as i128).sum();
        let sum = sum_i128.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let mean = round_div_i128(sum_i128, n as i128)
            .clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let min = sorted[0];
        let max = sorted[n - 1];

        let q1 = linear_quartile(&sorted, 1);
        let median = linear_quartile(&sorted, 2);
        let q3 = linear_quartile(&sorted, 3);
        let iqr = q3.saturating_sub(q1);

        // Tukey 1.5 * IQR fences
        let fence_span = ((iqr as i128) * 3) / 2;
        let lo_fence = (q1 as i128 - fence_span).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let hi_fence = (q3 as i128 + fence_span).clamp(i64::MIN as i128, i64::MAX as i128) as i64;

        let mut whisker_low = max;
        let mut whisker_high = min;
        let mut outliers = Vec::new();
        for &v in &sorted {
            if v < lo_fence || v > hi_fence {
                outliers.push(v);
            } else {
                if v < whisker_low {
                    whisker_low = v;
                }
                if v > whisker_high {
                    whisker_high = v;
                }
            }
        }
        if whisker_low > whisker_high {
            whisker_low = min;
            whisker_high = max;
        }

        // Exact integer variance without precision loss:
        // sum_sq_scaled = sum_{i} (v_i * n - sum)^2 = n^2 * sum (v_i - mean)^2
        let n128 = n as i128;
        let mut sum_sq_scaled: u128 = 0;
        let mut overflowed = false;
        for &v in &sorted {
            let dev = (v as i128) * n128 - sum_i128;
            let abs_dev = dev.unsigned_abs();
            if let Some(sq) = abs_dev.checked_mul(abs_dev) {
                if let Some(acc) = sum_sq_scaled.checked_add(sq) {
                    sum_sq_scaled = acc;
                    continue;
                }
            }
            overflowed = true;
            break;
        }

        let (stddev, stddev_pop) = if overflowed {
            // Fallback using rounded mean deviation to stay strictly within u128
            let mut s2: u128 = 0;
            for &v in &sorted {
                let d = ((v as i128) - (mean as i128)).unsigned_abs();
                s2 = s2.saturating_add(d.saturating_mul(d));
            }
            let pop = isqrt_u128(s2 / (n as u128)) as i64;
            let smp = if n >= 2 {
                isqrt_u128(s2 / ((n - 1) as u128)) as i64
            } else {
                0
            };
            (smp, pop)
        } else {
            let pop = stddev_from_scaled_ss(sum_sq_scaled, n as u128, n as u128);
            let smp = if n >= 2 {
                stddev_from_scaled_ss(sum_sq_scaled, n as u128, (n - 1) as u128)
            } else {
                0
            };
            (smp, pop)
        };

        Some(Self {
            count: n,
            sum,
            mean,
            median,
            min,
            max,
            q1,
            q3,
            iqr,
            whisker_low,
            whisker_high,
            outliers,
            stddev,
            stddev_pop,
        })
    }
}

/// Computes `round(sqrt(sum_sq_scaled / denom) / n)` in pure `u128`.
fn stddev_from_scaled_ss(sum_sq_scaled: u128, n: u128, denom: u128) -> i64 {
    if denom == 0 || n == 0 || sum_sq_scaled == 0 {
        return 0;
    }
    // Multiply numerator by 4 when safe so `isqrt` yields half-units for exact rounding.
    if let Some(num4) = sum_sq_scaled.checked_mul(4) {
        let root2 = isqrt_u128(num4 / denom);
        ((root2 + n) / (2 * n)).min(i64::MAX as u128) as i64
    } else {
        let root = isqrt_u128(sum_sq_scaled / denom);
        ((root + n / 2) / n).min(i64::MAX as u128) as i64
    }
}

/// Linearly interpolated quartile (`q_num` = 1 for Q1/25%, 2 for Median/50%, 3 for Q3/75%).
fn linear_quartile(sorted: &[i64], q_num: usize) -> i64 {
    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }
    let pos4 = q_num * (n - 1);
    let idx = pos4 / 4;
    let rem = (pos4 % 4) as i128;
    if rem == 0 || idx + 1 >= n {
        sorted[idx]
    } else {
        let a = sorted[idx] as i128;
        let b = sorted[idx + 1] as i128;
        round_div_i128(a * (4 - rem) + b * rem, 4) as i64
    }
}

/// Ordinary Least Squares (OLS) linear regression `y = m*x + b` and Pearson correlation `r`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegressionStats {
    pub n: usize,
    /// Pearson correlation coefficient in thousandths (`-1000..=1000`, e.g. `996` = `0.996`).
    pub pearson_r_milli: i64,
    /// Coefficient of determination `R²` in thousandths (`0..=1000`).
    pub r_squared_milli: i64,
    /// Dimensionless slope `m` in thousandths (e.g. `2000` = `2.000`).
    pub slope_milli: i64,
    /// Intercept `b` in Q2 hundredths.
    pub intercept_q2: i64,
    /// Exact internal moments for sub-pixel `predict_y` without accumulated rounding error.
    sxx: u128,
    sxy: i128,
    sx: i128,
    sy: i128,
}

impl RegressionStats {
    pub fn compute(xs: &[i64], ys: &[i64]) -> Option<Self> {
        let n = xs.len().min(ys.len());
        if n < 2 {
            return None;
        }
        let n128 = n as i128;
        let sx: i128 = xs[..n].iter().map(|&v| v as i128).sum();
        let sy: i128 = ys[..n].iter().map(|&v| v as i128).sum();

        // Downshift deviations if values are astronomically large so squares stay inside u128.
        let mut max_dev: u128 = 0;
        for i in 0..n {
            let dx = ((xs[i] as i128) * n128 - sx).unsigned_abs();
            let dy = ((ys[i] as i128) * n128 - sy).unsigned_abs();
            if dx > max_dev {
                max_dev = dx;
            }
            if dy > max_dev {
                max_dev = dy;
            }
        }
        let mut shift = 0u32;
        while (max_dev >> shift) > (1u128 << 54) {
            shift += 1;
        }

        let mut sxx: u128 = 0;
        let mut syy: u128 = 0;
        let mut sxy: i128 = 0;
        for i in 0..n {
            let dx = ((xs[i] as i128) * n128 - sx) >> shift;
            let dy = ((ys[i] as i128) * n128 - sy) >> shift;
            sxx = sxx.saturating_add(dx.unsigned_abs().saturating_mul(dx.unsigned_abs()));
            syy = syy.saturating_add(dy.unsigned_abs().saturating_mul(dy.unsigned_abs()));
            sxy = sxy.saturating_add(dx.saturating_mul(dy));
        }

        let mean_y = round_div_i128(sy, n128) as i64;
        if sxx == 0 {
            return Some(Self {
                n,
                pearson_r_milli: 0,
                r_squared_milli: 0,
                slope_milli: 0,
                intercept_q2: mean_y,
                sxx: 0,
                sxy: 0,
                sx,
                sy,
            });
        }

        // Slope m = sxy / sxx (dimensionless since x and y share Q2 scale)
        let sxx_i = sxx.min(i128::MAX as u128) as i128;
        let slope_milli = round_div_i128(sxy.saturating_mul(1000), sxx_i)
            .clamp(i64::MIN as i128, i64::MAX as i128) as i64;

        // Intercept b = mean_y - m * mean_x = (sy * sxx - sxy * sx) / (n * sxx)
        let intercept_q2 = compute_intercept_q2(sx, sy, n128, sxx_i, sxy);

        // Pearson r in thousandths: r = sxy / sqrt(sxx * syy)
        let pearson_r_milli = if syy == 0 {
            0
        } else {
            compute_pearson_milli(sxy, sxx, syy)
        };
        let r_squared_milli = ((pearson_r_milli as i128 * pearson_r_milli as i128 + 500) / 1000)
            .clamp(0, 1000) as i64;

        Some(Self {
            n,
            pearson_r_milli,
            r_squared_milli,
            slope_milli,
            intercept_q2,
            sxx,
            sxy,
            sx,
            sy,
        })
    }

    /// Predict `y` (Q2) at `x` (Q2) using exact OLS moments.
    pub fn predict_y(&self, x_q2: i64) -> i64 {
        if self.sxx == 0 || self.n == 0 {
            return self.intercept_q2;
        }
        let n128 = self.n as i128;
        let sxx_i = self.sxx.min(i128::MAX as u128) as i128;
        // y_hat = mean_y + (sxy / sxx) * (x - mean_x)
        //       = (sy * sxx + sxy * (n * x - sx)) / (n * sxx)
        let dx_n = (x_q2 as i128) * n128 - self.sx;
        if let (Some(t1), Some(t2), Some(den)) = (
            self.sy.checked_mul(sxx_i),
            self.sxy.checked_mul(dx_n),
            n128.checked_mul(sxx_i),
        ) {
            if let Some(num) = t1.checked_add(t2) {
                return round_div_i128(num, den).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            }
        }
        // Fallback via slope_milli + intercept_q2
        let dy = round_div_i128((self.slope_milli as i128) * (x_q2 as i128), 1000);
        (self.intercept_q2 as i128 + dy).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }

    /// Format compact equation `y = mx + b`.
    pub fn equation_string(&self) -> String {
        let m_str = fmt_milli_2dp(self.slope_milli);
        if self.intercept_q2 < 0 {
            format!("y = {m_str}x - {}", fmt_q2_compact(-self.intercept_q2))
        } else {
            format!("y = {m_str}x + {}", fmt_q2_compact(self.intercept_q2))
        }
    }
}

fn compute_intercept_q2(sx: i128, sy: i128, n: i128, sxx: i128, sxy: i128) -> i64 {
    if let (Some(a), Some(b), Some(den)) = (
        sy.checked_mul(sxx),
        sxy.checked_mul(sx),
        n.checked_mul(sxx),
    ) {
        if let Some(num) = a.checked_sub(b) {
            return round_div_i128(num, den).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        }
    }
    // Scale-safe fallback using mean_x & mean_y
    let mean_x = round_div_i128(sx, n);
    let mean_y = round_div_i128(sy, n);
    let m_x = round_div_i128(sxy.saturating_mul(mean_x), sxx);
    (mean_y - m_x).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

/// Computes `round(1000 * sxy / sqrt(sxx * syy))` cleanly across full `u128` dynamic range.
fn compute_pearson_milli(sxy: i128, sxx: u128, syy: u128) -> i64 {
    if sxx == 0 || syy == 0 || sxy == 0 {
        return 0;
    }
    let neg = sxy < 0;
    let abs_sxy = sxy.unsigned_abs();

    // Normalize sxx and syy into <= 2^52 so sxx * syy * 10^6 fits comfortably inside u128 (< 2^125).
    let mut a = sxx;
    let mut b = syy;
    let mut half_shift: u32 = 0;
    while a > (1u128 << 52) {
        a >>= 2;
        half_shift += 1;
    }
    while b > (1u128 << 52) {
        b >>= 2;
        half_shift += 1;
    }

    // Also preserve extra precision for tiny sxx/syy by multiplying inside sqrt by 1_000_000 (1000^2)
    let prod = a.saturating_mul(b);
    let (denom_scaled, mult_num): (u128, u128) = if let Some(p_scaled) = prod.checked_mul(1_000_000)
    {
        (isqrt_u128(p_scaled), 1_000_000)
    } else {
        (isqrt_u128(prod), 1_000)
    };
    if denom_scaled == 0 {
        return 0;
    }

    let num = if half_shift > 0 {
        (abs_sxy >> half_shift).saturating_mul(mult_num)
    } else {
        abs_sxy.saturating_mul(mult_num)
    };
    let mag = ((num.saturating_add(denom_scaled / 2)) / denom_scaled).min(1000) as i64;
    if neg { -mag } else { mag }
}

/// Single histogram bin `[lo_q2, hi_q2]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistogramBin {
    pub lo_q2: i64,
    pub hi_q2: i64,
    pub count: usize,
}

/// Partition `values` into `bin_count` uniform-width bins (pure integer).
pub fn compute_histogram(values: &[i64], bin_count: usize) -> Vec<HistogramBin> {
    let k = bin_count.clamp(2, 16);
    if values.is_empty() {
        return Vec::new();
    }
    let min_v = *values.iter().min().unwrap_or(&0);
    let max_v = *values.iter().max().unwrap_or(&0);
    let span = (max_v as i128) - (min_v as i128);
    if span == 0 {
        let mut bins = Vec::with_capacity(k);
        let half = SCALE;
        let lo = min_v.saturating_sub(half);
        let hi = max_v.saturating_add(half);
        let step = ((hi - lo) as i128 / k as i128).max(1);
        for i in 0..k {
            let b_lo = (lo as i128 + step * i as i128) as i64;
            let b_hi = if i + 1 == k {
                hi
            } else {
                (lo as i128 + step * (i + 1) as i128) as i64
            };
            let cnt = if i == k / 2 { values.len() } else { 0 };
            bins.push(HistogramBin {
                lo_q2: b_lo,
                hi_q2: b_hi,
                count: cnt,
            });
        }
        return bins;
    }

    let mut counts = vec![0usize; k];
    for &v in values {
        let off = (v as i128) - (min_v as i128);
        let idx = ((off * k as i128) / span).clamp(0, (k - 1) as i128) as usize;
        counts[idx] += 1;
    }

    let mut bins = Vec::with_capacity(k);
    for (i, &count) in counts.iter().enumerate() {
        let b_lo = (min_v as i128 + round_div_i128(span * i as i128, k as i128)) as i64;
        let b_hi = if i + 1 == k {
            max_v
        } else {
            (min_v as i128 + round_div_i128(span * (i + 1) as i128, k as i128)) as i64
        };
        bins.push(HistogramBin {
            lo_q2: b_lo,
            hi_q2: b_hi,
            count,
        });
    }
    bins
}
