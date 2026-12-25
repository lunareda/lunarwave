// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe, bounded trace-math expression parser and evaluator (`v(a)-v(b)`,
//! `v(out)/v(in)`, `v(n)*i(r1)`, `db()`, `ph()`, `abs()`, `d()`, `integ()`).

mod eval;

use crate::WaveformError;
use crate::expr::eval::{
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

// Parser & probe lookup only; arithmetic kernels live in `eval.rs`.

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
