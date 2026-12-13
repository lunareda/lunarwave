// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe, bounded trace-math expression parser and evaluator (`v(a)-v(b)`,
//! `v(out)/v(in)`, `v(n)*i(r1)`, `db()`, `ph()`, `abs()`, `d()`, `integ()`).

use crate::WaveformError;
use crate::expr_eval::{
    EvalValue, apply_unary_func, eval_add, eval_div, eval_mul, eval_neg, eval_pow, eval_sub,
    signal_to_eval,
};
use crate::model::{Plot, Signal};

/// Maximum allowed characters in one trace expression.
pub const MAX_EXPR_LEN: usize = 512;
/// Maximum allowed lexical tokens in one trace expression.
pub const MAX_EXPR_TOKENS: usize = 256;
/// Maximum allowed parser recursion depth.
pub const MAX_EXPR_DEPTH: usize = 24;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    Comma,
}

// Parser & probe lookup only; arithmetic kernels live in `expr_eval.rs`.

/// Resolve either a literal signal name inside `plot` or a derived trace expression.
pub fn resolve_trace_signal(plot: &Plot, spec_str: &str) -> Result<Signal, WaveformError> {
    let trimmed = spec_str.trim();
    if trimmed.is_empty() {
        return Err(WaveformError::InvalidExpression(
            "empty trace expression".to_owned(),
        ));
    }
    if let Some((_, sig)) = plot.signal_by_name(trimmed) {
        return Ok(sig.clone());
    }
    eval_expression(plot, trimmed)
}

/// Evaluate a trace-math expression against all samples in `plot`.
pub fn eval_expression(plot: &Plot, expr: &str) -> Result<Signal, WaveformError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(WaveformError::InvalidExpression(
            "empty trace expression".to_owned(),
        ));
    }
    if trimmed.len() > MAX_EXPR_LEN {
        return Err(WaveformError::InvalidExpression(format!(
            "expression exceeds {MAX_EXPR_LEN} bytes"
        )));
    }
    plot.validate()?;
    let n = plot.point_count();
    if n == 0 {
        return Err(WaveformError::InvalidRange);
    }

    let tokens = tokenize(trimmed)?;
    let mut parser = Parser {
        plot,
        point_count: n,
        tokens: &tokens,
        pos: 0,
    };
    let val = parser.parse_expr(0)?;
    if parser.pos < parser.tokens.len() {
        return Err(WaveformError::InvalidExpression(format!(
            "unexpected trailing token at position {}",
            parser.pos
        )));
    }
    Ok(val.into_signal(trimmed))
}

fn tokenize(input: &str) -> Result<Vec<Token>, WaveformError> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        if tokens.len() >= MAX_EXPR_TOKENS {
            return Err(WaveformError::InvalidExpression(format!(
                "expression exceeds {MAX_EXPR_TOKENS} tokens"
            )));
        }
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            b'-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            b'*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            b'/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            b'^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            b'(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            b',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            b'0'..=b'9' | b'.' => {
                let (num, next_i) = lex_number(input, i)?;
                tokens.push(Token::Number(num));
                i = next_i;
            }
            b'@' | b'A'..=b'Z' | b'a'..=b'z' | b'_' => {
                let start = i;
                i += 1;
                while i < bytes.len() && is_ident_cont(bytes[i]) {
                    i += 1;
                }
                tokens.push(Token::Ident(input[start..i].to_owned()));
            }
            _ => {
                return Err(WaveformError::InvalidExpression(format!(
                    "unexpected character `{}` at byte {i}",
                    input[i..].chars().next().unwrap_or('?')
                )));
            }
        }
    }
    Ok(tokens)
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'[' | b']' | b'#' | b'$')
}

fn lex_number(input: &str, start: usize) -> Result<(f64, usize), WaveformError> {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut saw_digit = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        saw_digit = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            saw_digit = true;
            i += 1;
        }
    }
    if !saw_digit {
        return Err(WaveformError::InvalidExpression(format!(
            "invalid numeric literal at byte {start}"
        )));
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        let exp_start = i;
        let mut j = i + 1;
        if j < bytes.len() && matches!(bytes[j], b'+' | b'-') {
            j += 1;
        }
        let mut exp_digits = false;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            exp_digits = true;
            j += 1;
        }
        if exp_digits {
            i = j;
        } else {
            i = exp_start;
        }
    }
    let base: f64 = input[start..i].parse().map_err(|_| {
        WaveformError::InvalidExpression(format!("invalid number `{}`", &input[start..i]))
    })?;
    if !base.is_finite() {
        return Err(WaveformError::InvalidExpression(
            "non-finite numeric literal".to_owned(),
        ));
    }

    // Optional SPICE SI suffix (`meg` before `m`).
    let rest = &input[i..];
    let lower_rest = rest.to_ascii_lowercase();
    let (scale, suffix_len) = if lower_rest.starts_with("meg")
        && rest.as_bytes().get(3).is_none_or(|b| !is_ident_cont(*b))
    {
        (1e6, 3)
    } else if let Some(first) = lower_rest.as_bytes().first().copied()
        && rest.as_bytes().get(1).is_none_or(|b| !is_ident_cont(*b))
    {
        match first {
            b'f' => (1e-15, 1),
            b'p' => (1e-12, 1),
            b'n' => (1e-9, 1),
            b'u' => (1e-6, 1),
            b'm' => (1e-3, 1),
            b'k' => (1e3, 1),
            b'g' => (1e9, 1),
            b't' => (1e12, 1),
            _ => (1.0, 0),
        }
    } else {
        (1.0, 0)
    };
    i += suffix_len;
    let val = base * scale;
    if !val.is_finite() {
        return Err(WaveformError::InvalidExpression(
            "numeric literal overflow".to_owned(),
        ));
    }
    Ok((val, i))
}

struct Parser<'a> {
    plot: &'a Plot,
    point_count: usize,
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_expr(&mut self, depth: usize) -> Result<EvalValue, WaveformError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(WaveformError::InvalidExpression(
                "expression nesting exceeds maximum depth".to_owned(),
            ));
        }
        let mut lhs = self.parse_term(depth + 1)?;
        loop {
            match self.peek() {
                Some(Token::Plus) => {
                    self.next();
                    let rhs = self.parse_term(depth + 1)?;
                    lhs = eval_add(lhs, rhs);
                }
                Some(Token::Minus) => {
                    self.next();
                    let rhs = self.parse_term(depth + 1)?;
                    lhs = eval_sub(lhs, rhs);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Result<EvalValue, WaveformError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(WaveformError::InvalidExpression(
                "expression nesting exceeds maximum depth".to_owned(),
            ));
        }
        let mut lhs = self.parse_unary(depth + 1)?;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    self.next();
                    let rhs = self.parse_unary(depth + 1)?;
                    lhs = eval_mul(lhs, rhs);
                }
                Some(Token::Slash) => {
                    self.next();
                    let rhs = self.parse_unary(depth + 1)?;
                    lhs = eval_div(lhs, rhs);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<EvalValue, WaveformError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(WaveformError::InvalidExpression(
                "expression nesting exceeds maximum depth".to_owned(),
            ));
        }
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary(depth + 1)
            }
            Some(Token::Minus) => {
                self.next();
                let v = self.parse_unary(depth + 1)?;
                Ok(eval_neg(v))
            }
            _ => self.parse_power(depth + 1),
        }
    }

    fn parse_power(&mut self, depth: usize) -> Result<EvalValue, WaveformError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(WaveformError::InvalidExpression(
                "expression nesting exceeds maximum depth".to_owned(),
            ));
        }
        let base = self.parse_primary(depth + 1)?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next();
            let exp = self.parse_unary(depth + 1)?;
            Ok(eval_pow(base, exp))
        } else {
            Ok(base)
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<EvalValue, WaveformError> {
        if depth > MAX_EXPR_DEPTH {
            return Err(WaveformError::InvalidExpression(
                "expression nesting exceeds maximum depth".to_owned(),
            ));
        }
        match self.next() {
            Some(Token::Number(x)) => Ok(EvalValue::Real(vec![x; self.point_count], String::new())),
            Some(Token::LParen) => {
                let inner = self.parse_expr(depth + 1)?;
                match self.next() {
                    Some(Token::RParen) => Ok(inner),
                    _ => Err(WaveformError::InvalidExpression(
                        "missing closing `)`".to_owned(),
                    )),
                }
            }
            Some(Token::Ident(ident)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.parse_call(&ident, depth + 1)
                } else {
                    self.lookup_ident(&ident)
                }
            }
            Some(other) => Err(WaveformError::InvalidExpression(format!(
                "unexpected token `{other:?}`"
            ))),
            None => Err(WaveformError::InvalidExpression(
                "unexpected end of expression".to_owned(),
            )),
        }
    }

    fn parse_call(&mut self, fn_name: &str, depth: usize) -> Result<EvalValue, WaveformError> {
        let lower = fn_name.to_ascii_lowercase();
        let _ = self.next(); // consume '('

        // Special SPICE probe forms: `v(...)`, `v(a, b)`, `i(...)`
        if lower == "v" || lower == "i" {
            let args = self.collect_raw_call_args()?;
            return self.resolve_spice_probe(&lower, &args);
        }

        let arg = self.parse_expr(depth + 1)?;
        match self.next() {
            Some(Token::RParen) => {}
            _ => {
                return Err(WaveformError::InvalidExpression(format!(
                    "expected `)` after `{fn_name}(...)`"
                )));
            }
        }
        apply_unary_func(&lower, arg, self.plot)
    }

    fn collect_raw_call_args(&mut self) -> Result<Vec<String>, WaveformError> {
        let mut args = Vec::new();
        let mut cur = String::new();
        let mut paren_depth = 0usize;
        while let Some(tok) = self.next() {
            match tok {
                Token::RParen if paren_depth == 0 => {
                    let trimmed = cur.trim().to_owned();
                    if !trimmed.is_empty() {
                        args.push(trimmed);
                    }
                    return Ok(args);
                }
                Token::Comma if paren_depth == 0 => {
                    let trimmed = cur.trim().to_owned();
                    if trimmed.is_empty() {
                        return Err(WaveformError::InvalidExpression(
                            "empty probe argument".to_owned(),
                        ));
                    }
                    args.push(trimmed);
                    cur.clear();
                }
                Token::LParen => {
                    paren_depth += 1;
                    cur.push('(');
                }
                Token::RParen => {
                    paren_depth = paren_depth.saturating_sub(1);
                    cur.push(')');
                }
                Token::Ident(s) => cur.push_str(&s),
                Token::Number(x) => cur.push_str(&x.to_string()),
                Token::Plus => cur.push('+'),
                Token::Minus => cur.push('-'),
                Token::Star => cur.push('*'),
                Token::Slash => cur.push('/'),
                Token::Caret => cur.push('^'),
                Token::Comma => cur.push(','),
            }
        }
        Err(WaveformError::InvalidExpression(
            "unterminated `(` in probe reference".to_owned(),
        ))
    }

    fn lookup_voltage_node(&self, node: &str) -> Result<EvalValue, WaveformError> {
        let name = format!("v({node})");
        if let Ok(val) = self.lookup_probe_name(&name) {
            return Ok(val);
        }
        if node.eq_ignore_ascii_case("0") || node.eq_ignore_ascii_case("gnd") {
            return Ok(EvalValue::Real(vec![0.0; self.point_count], "V".to_owned()));
        }
        Err(WaveformError::SignalNotFound(name))
    }

    fn resolve_spice_probe(&self, kind: &str, args: &[String]) -> Result<EvalValue, WaveformError> {
        if args.is_empty() || args.len() > 2 {
            return Err(WaveformError::InvalidExpression(format!(
                "`{kind}(...)` expects 1 or 2 arguments"
            )));
        }
        if kind == "v" {
            if args.len() == 2 {
                let a = self.lookup_voltage_node(&args[0])?;
                let b = self.lookup_voltage_node(&args[1])?;
                return Ok(eval_sub(a, b));
            }
            return self.lookup_voltage_node(&args[0]);
        }
        if args.len() != 1 {
            return Err(WaveformError::InvalidExpression(format!(
                "`{kind}(...)` takes 1 argument"
            )));
        }

        let target = &args[0];
        let direct = format!("{kind}({target})");
        if let Ok(val) = self.lookup_probe_name(&direct) {
            return Ok(val);
        }
        if kind == "i" {
            for cand in [
                format!("i(@{target}[i])"),
                format!("@{target}[i]"),
                format!("i(@{target}[id])"),
                format!("@{target}[id]"),
            ] {
                if let Ok(val) = self.lookup_probe_name(&cand) {
                    return Ok(val);
                }
            }
            if let Some((dev, pin)) = target.split_once(':') {
                let pin_l = pin.to_ascii_lowercase();
                for cand in [
                    format!("i(@{dev}[i{pin_l}])"),
                    format!("@{dev}[i{pin_l}]"),
                    format!("i(@{dev}[{pin_l}])"),
                    format!("@{dev}[{pin_l}]"),
                ] {
                    if let Ok(val) = self.lookup_probe_name(&cand) {
                        return Ok(val);
                    }
                }
            }
        }
        Err(WaveformError::SignalNotFound(direct))
    }

    fn lookup_probe_name(&self, name: &str) -> Result<EvalValue, WaveformError> {
        let (_, sig) = self
            .plot
            .signal_by_name(name)
            .ok_or_else(|| WaveformError::SignalNotFound(name.to_owned()))?;
        Ok(signal_to_eval(sig))
    }

    fn lookup_ident(&self, ident: &str) -> Result<EvalValue, WaveformError> {
        if let Some((_, sig)) = self.plot.signal_by_name(ident) {
            return Ok(signal_to_eval(sig));
        }
        if ident.eq_ignore_ascii_case("pi") {
            return Ok(EvalValue::Real(
                vec![std::f64::consts::PI; self.point_count],
                String::new(),
            ));
        }
        if ident.eq_ignore_ascii_case("e") {
            return Ok(EvalValue::Real(
                vec![std::f64::consts::E; self.point_count],
                String::new(),
            ));
        }
        Err(WaveformError::SignalNotFound(ident.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Complex64, ScaleMode, SignalData, SignalKind};

    fn sample_tran_plot() -> Plot {
        Plot {
            title: "Expr Test".to_owned(),
            plot_name: "Transient".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Linear,
            signals: vec![
                Signal::new_real("time", SignalKind::Time, vec![0.0, 1.0, 2.0, 3.0]),
                Signal::new_real("v(vin)", SignalKind::Voltage, vec![5.0, 5.0, 5.0, 5.0]),
                Signal::new_real("v(vout)", SignalKind::Voltage, vec![0.0, 1.0, 2.0, 3.0]),
                Signal::new_real("@r1[i]", SignalKind::Current, vec![0.5, 0.4, 0.3, 0.2]),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        }
    }

    #[test]
    fn resolves_differential_power_si_literals_and_savecurrents() {
        let plot = sample_tran_plot();

        let diff = resolve_trace_signal(&plot, "v(vin) - v(vout)");
        assert!(diff.is_ok());
        if let Ok(diff) = diff {
            assert_eq!(diff.unit, "V");
            assert_eq!(diff.data, SignalData::Real(vec![5.0, 4.0, 3.0, 2.0]));

            let diff2 = resolve_trace_signal(&plot, "v(vin, vout)");
            assert!(diff2.is_ok());
            if let Ok(diff2) = diff2 {
                assert_eq!(diff2.data, diff.data);
            }
        }

        let pwr = resolve_trace_signal(&plot, "v(vout) * i(r1)");
        assert!(pwr.is_ok());
        if let Ok(pwr) = pwr {
            assert_eq!(pwr.unit, "W");
            assert!(matches!(pwr.data, SignalData::Real(_)));
            if let SignalData::Real(vs) = pwr.data {
                assert!((vs[1] - 0.4).abs() < 1e-12);
                assert!((vs[2] - 0.6).abs() < 1e-12);
            }
        }

        let scaled = resolve_trace_signal(&plot, "v(vout) + 500m * 2k * 1u");
        assert!(scaled.is_ok());
        if let Ok(Signal {
            data: SignalData::Real(vs),
            ..
        }) = scaled
        {
            assert!((vs[0] - 1e-3).abs() < 1e-12);
        }

        let deriv = resolve_trace_signal(&plot, "d(v(vout))");
        assert!(deriv.is_ok());
        if let Ok(deriv) = deriv {
            assert_eq!(deriv.data, SignalData::Real(vec![1.0, 1.0, 1.0, 1.0]));
        }

        let integ = resolve_trace_signal(&plot, "integ(v(vout))");
        assert!(integ.is_ok());
        if let Ok(integ) = integ {
            assert_eq!(integ.data, SignalData::Real(vec![0.0, 0.5, 2.0, 4.5]));
        }
    }

    #[test]
    fn evaluates_complex_bode_functions_and_rejects_hostile_inputs() {
        let plot = Plot {
            title: "AC".to_owned(),
            plot_name: "AC".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Log10,
            signals: vec![
                Signal::new_complex(
                    "frequency",
                    SignalKind::Frequency,
                    vec![Complex64::new(10.0, 0.0), Complex64::new(1000.0, 0.0)],
                ),
                Signal::new_complex(
                    "v(vin)",
                    SignalKind::Voltage,
                    vec![Complex64::new(2.0, 0.0), Complex64::new(2.0, 0.0)],
                ),
                Signal::new_complex(
                    "v(vout)",
                    SignalKind::Voltage,
                    vec![Complex64::new(2.0, 0.0), Complex64::new(0.0, -2.0)],
                ),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        };

        let ratio = resolve_trace_signal(&plot, "db(v(vout) / v(vin))");
        assert!(ratio.is_ok());
        if let Ok(ratio) = ratio {
            assert_eq!(ratio.unit, "dB");
            if let SignalData::Real(vs) = ratio.data {
                assert!(vs[0].abs() < 1e-9);
                assert!(vs[1].abs() < 1e-9);
            }
        }

        let ph = resolve_trace_signal(&plot, "ph(v(vout) / v(vin))");
        assert!(ph.is_ok());
        if let Ok(ph) = ph {
            assert_eq!(ph.unit, "deg");
            if let SignalData::Real(vs) = ph.data {
                assert!((vs[1] + 90.0).abs() < 1e-9);
            }
        }

        let div0 = resolve_trace_signal(&plot, "v(vout) / 0");
        assert!(div0.is_ok());
        if let Ok(Signal {
            data: SignalData::Complex(cs),
            ..
        }) = div0
        {
            assert!(cs[0].re.is_nan());
        }

        let deep = format!("{}1{}", "(".repeat(40), ")".repeat(40));
        assert!(matches!(
            resolve_trace_signal(&plot, &deep),
            Err(WaveformError::InvalidExpression(_))
        ));
    }

    #[test]
    fn resolves_ngspice_savecurrents_device_pin_aliases_and_ground_v0() {
        let plot = Plot {
            title: "SaveCurrents".to_owned(),
            plot_name: "Transient".to_owned(),
            date: String::new(),
            x_index: 0,
            default_x_scale: ScaleMode::Linear,
            signals: vec![
                Signal::new_real("time", SignalKind::Time, vec![0.0, 1.0]),
                Signal::new_real("v(out)", SignalKind::Voltage, vec![2.5, 3.0]),
                Signal::new_real("i(@r1[i])", SignalKind::Current, vec![0.2, 0.3]),
                Signal::new_real("i(@d1[id])", SignalKind::Current, vec![0.01, 0.02]),
                Signal::new_real("i(@q1[ic])", SignalKind::Current, vec![0.05, 0.06]),
            ],
            corner: None,
            source_points: None,
            downsampled: false,
        };
        assert!(resolve_trace_signal(&plot, "i(r1)").is_ok());
        assert!(resolve_trace_signal(&plot, "i(d1)").is_ok());
        assert!(resolve_trace_signal(&plot, "i(q1:c)").is_ok());
        assert!(resolve_trace_signal(&plot, "v(out, 0)").is_ok());
        let p = resolve_trace_signal(&plot, "(v(out) - v(0)) * i(r1)");
        assert!(p.is_ok());
        if let Ok(sig) = p {
            assert_eq!(sig.unit, "W");
            assert!(matches!(sig.data, SignalData::Real(_)));
            if let SignalData::Real(vs) = sig.data {
                assert!((vs[0] - 0.5).abs() < 1e-12);
                assert!((vs[1] - 0.9).abs() < 1e-12);
            }
        }
    }
}
