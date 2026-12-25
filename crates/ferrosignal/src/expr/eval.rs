// SPDX-License-Identifier: GPL-3.0-or-later
//! Arithmetic, unit-propagation, and unary-function kernels for [`crate::expr`].

use crate::WaveformError;
use crate::model::{Complex64, Plot, Signal, SignalData, SignalKind};

#[derive(Debug, Clone)]
pub(crate) enum EvalValue {
    Real(Vec<f64>, String),
    Complex(Vec<Complex64>, String),
}

impl EvalValue {
    pub(crate) fn unit(&self) -> &str {
        match self {
            Self::Real(_, u) | Self::Complex(_, u) => u,
        }
    }

    pub(crate) fn into_signal(self, name: &str) -> Signal {
        match self {
            Self::Real(vs, unit) => {
                let kind = kind_from_unit(&unit);
                Signal {
                    name: name.to_owned(),
                    kind,
                    unit,
                    data: SignalData::Real(vs),
                }
            }
            Self::Complex(cs, unit) => {
                let kind = kind_from_unit(&unit);
                Signal {
                    name: name.to_owned(),
                    kind,
                    unit,
                    data: SignalData::Complex(cs),
                }
            }
        }
    }
}

fn kind_from_unit(unit: &str) -> SignalKind {
    match unit.trim().to_ascii_lowercase().as_str() {
        "v" => SignalKind::Voltage,
        "a" => SignalKind::Current,
        "w" => SignalKind::Power,
        "deg" => SignalKind::Phase,
        "s" => SignalKind::Time,
        "hz" => SignalKind::Frequency,
        _ => SignalKind::Generic,
    }
}

pub(crate) fn signal_to_eval(sig: &Signal) -> EvalValue {
    match &sig.data {
        SignalData::Real(vs) => EvalValue::Real(vs.clone(), sig.unit.clone()),
        SignalData::Complex(cs) => EvalValue::Complex(cs.clone(), sig.unit.clone()),
        SignalData::Digital(_) => {
            let vs = (0..sig.data.len())
                .map(|i| sig.data.real_at(i).unwrap_or(f64::NAN))
                .collect();
            EvalValue::Real(vs, sig.unit.clone())
        }
    }
}

fn combine_add_unit(u1: &str, u2: &str) -> String {
    if u1.is_empty() {
        u2.to_owned()
    } else if u2.is_empty() || u1.eq_ignore_ascii_case(u2) {
        u1.to_owned()
    } else {
        String::new()
    }
}

fn combine_mul_unit(u1: &str, u2: &str) -> String {
    if u1.is_empty() {
        return u2.to_owned();
    }
    if u2.is_empty() {
        return u1.to_owned();
    }
    let a = u1.to_ascii_lowercase();
    let b = u2.to_ascii_lowercase();
    if (a == "v" && b == "a") || (a == "a" && b == "v") {
        "W".to_owned()
    } else {
        String::new()
    }
}

fn combine_div_unit(u1: &str, u2: &str) -> String {
    if u2.is_empty() {
        return u1.to_owned();
    }
    if u1.eq_ignore_ascii_case(u2) {
        return String::new();
    }
    if u1.eq_ignore_ascii_case("v") && u2.eq_ignore_ascii_case("a") {
        "Ohm".to_owned()
    } else {
        String::new()
    }
}

fn to_complex_slice(val: EvalValue) -> (Vec<Complex64>, String) {
    match val {
        EvalValue::Complex(cs, u) => (cs, u),
        EvalValue::Real(vs, u) => (
            vs.into_iter().map(|re| Complex64::new(re, 0.0)).collect(),
            u,
        ),
    }
}

pub(crate) fn eval_neg(val: EvalValue) -> EvalValue {
    match val {
        EvalValue::Real(vs, u) => EvalValue::Real(vs.into_iter().map(|v| -v).collect(), u),
        EvalValue::Complex(cs, u) => EvalValue::Complex(
            cs.into_iter()
                .map(|c| Complex64::new(-c.re, -c.im))
                .collect(),
            u,
        ),
    }
}

pub(crate) fn eval_add(lhs: EvalValue, rhs: EvalValue) -> EvalValue {
    let unit = combine_add_unit(lhs.unit(), rhs.unit());
    match (lhs, rhs) {
        (EvalValue::Real(a, _), EvalValue::Real(b, _)) => {
            let out = a.into_iter().zip(b).map(|(x, y)| x + y).collect();
            EvalValue::Real(out, unit)
        }
        (l, r) => {
            let (ca, _) = to_complex_slice(l);
            let (cb, _) = to_complex_slice(r);
            let out = ca
                .into_iter()
                .zip(cb)
                .map(|(x, y)| Complex64::new(x.re + y.re, x.im + y.im))
                .collect();
            EvalValue::Complex(out, unit)
        }
    }
}

pub(crate) fn eval_sub(lhs: EvalValue, rhs: EvalValue) -> EvalValue {
    let unit = combine_add_unit(lhs.unit(), rhs.unit());
    match (lhs, rhs) {
        (EvalValue::Real(a, _), EvalValue::Real(b, _)) => {
            let out = a.into_iter().zip(b).map(|(x, y)| x - y).collect();
            EvalValue::Real(out, unit)
        }
        (l, r) => {
            let (ca, _) = to_complex_slice(l);
            let (cb, _) = to_complex_slice(r);
            let out = ca
                .into_iter()
                .zip(cb)
                .map(|(x, y)| Complex64::new(x.re - y.re, x.im - y.im))
                .collect();
            EvalValue::Complex(out, unit)
        }
    }
}

pub(crate) fn eval_mul(lhs: EvalValue, rhs: EvalValue) -> EvalValue {
    let unit = combine_mul_unit(lhs.unit(), rhs.unit());
    match (lhs, rhs) {
        (EvalValue::Real(a, _), EvalValue::Real(b, _)) => {
            let out = a.into_iter().zip(b).map(|(x, y)| x * y).collect();
            EvalValue::Real(out, unit)
        }
        (l, r) => {
            let (ca, _) = to_complex_slice(l);
            let (cb, _) = to_complex_slice(r);
            let out = ca
                .into_iter()
                .zip(cb)
                .map(|(x, y)| Complex64::new(x.re * y.re - x.im * y.im, x.re * y.im + x.im * y.re))
                .collect();
            EvalValue::Complex(out, unit)
        }
    }
}

pub(crate) fn eval_div(lhs: EvalValue, rhs: EvalValue) -> EvalValue {
    let unit = combine_div_unit(lhs.unit(), rhs.unit());
    match (lhs, rhs) {
        (EvalValue::Real(a, _), EvalValue::Real(b, _)) => {
            let out = a
                .into_iter()
                .zip(b)
                .map(|(x, y)| if y == 0.0 { f64::NAN } else { x / y })
                .collect();
            EvalValue::Real(out, unit)
        }
        (l, r) => {
            let (ca, _) = to_complex_slice(l);
            let (cb, _) = to_complex_slice(r);
            let out = ca
                .into_iter()
                .zip(cb)
                .map(|(x, y)| {
                    let denom = y.re * y.re + y.im * y.im;
                    if denom == 0.0 || !denom.is_finite() {
                        Complex64::new(f64::NAN, f64::NAN)
                    } else {
                        Complex64::new(
                            (x.re * y.re + x.im * y.im) / denom,
                            (x.im * y.re - x.re * y.im) / denom,
                        )
                    }
                })
                .collect();
            EvalValue::Complex(out, unit)
        }
    }
}

pub(crate) fn eval_pow(base: EvalValue, exp: EvalValue) -> EvalValue {
    match (base, exp) {
        (EvalValue::Real(a, _), EvalValue::Real(b, _)) => {
            let out = a.into_iter().zip(b).map(|(x, y)| x.powf(y)).collect();
            EvalValue::Real(out, String::new())
        }
        (EvalValue::Complex(ca, _), EvalValue::Real(b, _)) => {
            let out = ca
                .into_iter()
                .zip(b)
                .map(|(c, p)| {
                    let r = c.magnitude();
                    if r == 0.0 {
                        Complex64::new(if p == 0.0 { 1.0 } else { 0.0 }, 0.0)
                    } else {
                        let rp = r.powf(p);
                        let theta = c.im.atan2(c.re) * p;
                        Complex64::new(rp * theta.cos(), rp * theta.sin())
                    }
                })
                .collect();
            EvalValue::Complex(out, String::new())
        }
        (l, r) => {
            let (ca, _) = to_complex_slice(l);
            let (cb, _) = to_complex_slice(r);
            let out = ca
                .into_iter()
                .zip(cb)
                .map(|(x, y)| Complex64::new(x.re.powf(y.re), 0.0))
                .collect();
            EvalValue::Complex(out, String::new())
        }
    }
}

pub(crate) fn apply_unary_func(
    name: &str,
    arg: EvalValue,
    plot: &Plot,
) -> Result<EvalValue, WaveformError> {
    match name {
        "abs" | "mag" => match arg {
            EvalValue::Real(vs, u) => {
                Ok(EvalValue::Real(vs.into_iter().map(f64::abs).collect(), u))
            }
            EvalValue::Complex(cs, u) => Ok(EvalValue::Real(
                cs.into_iter().map(Complex64::magnitude).collect(),
                u,
            )),
        },
        "db" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(
                vs.into_iter()
                    .map(|v| Complex64::new(v, 0.0).magnitude_db())
                    .collect(),
                "dB".to_owned(),
            )),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Real(
                cs.into_iter().map(Complex64::magnitude_db).collect(),
                "dB".to_owned(),
            )),
        },
        "ph" | "phase" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(vec![0.0; vs.len()], "deg".to_owned())),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Real(
                cs.into_iter().map(Complex64::phase_deg).collect(),
                "deg".to_owned(),
            )),
        },
        "re" | "real" => match arg {
            EvalValue::Real(vs, u) => Ok(EvalValue::Real(vs, u)),
            EvalValue::Complex(cs, u) => {
                Ok(EvalValue::Real(cs.into_iter().map(|c| c.re).collect(), u))
            }
        },
        "im" | "imag" => match arg {
            EvalValue::Real(vs, u) => Ok(EvalValue::Real(vec![0.0; vs.len()], u)),
            EvalValue::Complex(cs, u) => {
                Ok(EvalValue::Real(cs.into_iter().map(|c| c.im).collect(), u))
            }
        },
        "sqrt" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(
                vs.into_iter()
                    .map(|v| if v < 0.0 { f64::NAN } else { v.sqrt() })
                    .collect(),
                String::new(),
            )),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Complex(
                cs.into_iter()
                    .map(|c| {
                        let r = c.magnitude();
                        let theta = c.im.atan2(c.re) * 0.5;
                        let sr = r.sqrt();
                        Complex64::new(sr * theta.cos(), sr * theta.sin())
                    })
                    .collect(),
                String::new(),
            )),
        },
        "log10" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(
                vs.into_iter()
                    .map(|v| if v <= 0.0 { f64::NAN } else { v.log10() })
                    .collect(),
                String::new(),
            )),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Real(
                cs.into_iter()
                    .map(|c| {
                        let m = c.magnitude();
                        if m <= 0.0 { f64::NAN } else { m.log10() }
                    })
                    .collect(),
                String::new(),
            )),
        },
        "ln" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(
                vs.into_iter()
                    .map(|v| if v <= 0.0 { f64::NAN } else { v.ln() })
                    .collect(),
                String::new(),
            )),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Real(
                cs.into_iter()
                    .map(|c| {
                        let m = c.magnitude();
                        if m <= 0.0 { f64::NAN } else { m.ln() }
                    })
                    .collect(),
                String::new(),
            )),
        },
        "exp" => match arg {
            EvalValue::Real(vs, _) => Ok(EvalValue::Real(
                vs.into_iter().map(f64::exp).collect(),
                String::new(),
            )),
            EvalValue::Complex(cs, _) => Ok(EvalValue::Complex(
                cs.into_iter()
                    .map(|c| {
                        let r = c.re.exp();
                        Complex64::new(r * c.im.cos(), r * c.im.sin())
                    })
                    .collect(),
                String::new(),
            )),
        },
        "avg" | "mean" | "rms" | "min" | "max" => eval_whole_run(name, arg, plot),
        "gd" | "group_delay" => eval_group_delay(arg, plot),
        "d" => eval_derivative(arg, plot),
        "integ" => eval_integral(arg, plot),
        _ => Err(WaveformError::InvalidExpression(format!(
            "unknown function `{name}`"
        ))),
    }
}

fn eval_derivative(arg: EvalValue, plot: &Plot) -> Result<EvalValue, WaveformError> {
    let xs = plot.x_values().ok_or(WaveformError::NonFiniteAxis)?;
    let EvalValue::Real(ys, _) = arg else {
        return Err(WaveformError::InvalidExpression(
            "`d(...)` requires a real-valued trace".to_owned(),
        ));
    };
    let n = xs.len().min(ys.len());
    if n < 2 {
        return Ok(EvalValue::Real(vec![0.0; n], String::new()));
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (i0, i1) = if i == 0 {
            (0, 1)
        } else if i + 1 == n {
            (n - 2, n - 1)
        } else {
            (i - 1, i + 1)
        };
        let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
            (xs.get(i0), xs.get(i1), ys.get(i0), ys.get(i1))
        else {
            out.push(f64::NAN);
            continue;
        };
        let dx = x1 - x0;
        out.push(if dx.abs() <= 1e-30 {
            f64::NAN
        } else {
            (y1 - y0) / dx
        });
    }
    Ok(EvalValue::Real(out, String::new()))
}

fn eval_integral(arg: EvalValue, plot: &Plot) -> Result<EvalValue, WaveformError> {
    let xs = plot.x_values().ok_or(WaveformError::NonFiniteAxis)?;
    let EvalValue::Real(ys, _) = arg else {
        return Err(WaveformError::InvalidExpression(
            "`integ(...)` requires a real-valued trace".to_owned(),
        ));
    };
    let n = xs.len().min(ys.len());
    let mut out = Vec::with_capacity(n);
    let mut acc = 0.0_f64;
    for i in 0..n {
        if i > 0
            && let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
                (xs.get(i - 1), xs.get(i), ys.get(i - 1), ys.get(i))
            && x0.is_finite()
            && x1.is_finite()
            && y0.is_finite()
            && y1.is_finite()
        {
            acc += 0.5 * (y0 + y1) * (x1 - x0);
        }
        out.push(acc);
    }
    Ok(EvalValue::Real(out, String::new()))
}

/// A statistic of the whole run, repeated at every point so it plots as a line.
fn eval_whole_run(name: &str, arg: EvalValue, plot: &Plot) -> Result<EvalValue, WaveformError> {
    let xs = plot.x_values().ok_or(WaveformError::NonFiniteAxis)?;
    let EvalValue::Real(ys, unit) = arg else {
        return Err(WaveformError::InvalidExpression(format!(
            "`{name}(...)` requires a real-valued trace"
        )));
    };
    let stats = crate::analysis::measure::compute_stats(&xs, &ys, None);
    let value = stats.map_or(f64::NAN, |s| match name {
        "rms" => s.rms,
        "min" => s.min,
        "max" => s.max,
        _ => s.mean,
    });
    Ok(EvalValue::Real(vec![value; ys.len()], unit))
}

/// Group delay of a complex response: minus the slope of the unwrapped phase
/// against angular frequency, in seconds.
fn eval_group_delay(arg: EvalValue, plot: &Plot) -> Result<EvalValue, WaveformError> {
    let freqs = plot.x_values().ok_or(WaveformError::NonFiniteAxis)?;
    let EvalValue::Complex(cs, _) = arg else {
        return Err(WaveformError::InvalidExpression(
            "`gd(...)` requires a complex AC trace".to_owned(),
        ));
    };
    let mut phase = Vec::with_capacity(cs.len());
    let mut offset = 0.0;
    let mut prev: Option<f64> = None;
    for c in &cs {
        let raw = c.im.atan2(c.re);
        if let Some(p) = prev {
            let jump = raw + offset - p;
            if jump > std::f64::consts::PI {
                offset -= std::f64::consts::TAU;
            } else if jump < -std::f64::consts::PI {
                offset += std::f64::consts::TAU;
            }
        }
        let unwrapped = raw + offset;
        prev = Some(unwrapped);
        phase.push(unwrapped);
    }
    let n = freqs.len().min(phase.len());
    let out = (0..n)
        .map(|i| {
            let (i0, i1) = (i.saturating_sub(1), (i + 1).min(n.saturating_sub(1)));
            match (freqs.get(i0), freqs.get(i1), phase.get(i0), phase.get(i1)) {
                (Some(f0), Some(f1), Some(p0), Some(p1)) if (f1 - f0).abs() > 0.0 => {
                    -(p1 - p0) / (std::f64::consts::TAU * (f1 - f0))
                }
                _ => f64::NAN,
            }
        })
        .collect();
    Ok(EvalValue::Real(out, "s".to_owned()))
}
