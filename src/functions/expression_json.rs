//! ExpressionJSON encodes the head and arguments of a Wolfram expression
//! as an array. Bare JSON strings denote symbols. A string value has an
//! additional pair of apostrophes inside its JSON quotes.
use super::*;
use crate::evaluator::contexts::display_name;
use expr_form::{
  ComplexParts, ExprForm, complex_full_form_parts, decompose_expr,
};
use serde_json::Value;

struct Writer {
  text: String,
  compact: bool,
}

impl Writer {
  fn newline(&mut self, depth: usize) {
    if !self.compact {
      self.text.push('\n');
      self.text.extend(std::iter::repeat_n('\t', depth));
    }
  }

  fn quoted(&mut self, value: &str) {
    // JSON encoding a Rust string is infallible.
    self
      .text
      .push_str(&serde_json::to_string(value).unwrap().replace('/', "\\/"));
  }

  fn real(&mut self, value: f64) -> Option<()> {
    if !value.is_finite() {
      return None;
    }
    if value == 0.0 || (0.1..10.0).contains(&value.abs()) {
      self.text.push_str(&format!("{value:?}"));
    } else {
      let scientific = format!("{value:e}");
      let (digits, power) = scientific.split_once('e')?;
      self.text.push_str(digits);
      if !digits.contains('.') {
        self.text.push_str(".0");
      }
      self.text.push('e');
      self.text.push_str(power);
    }
    Some(())
  }

  fn application(
    &mut self,
    head: &Expr,
    args: &[Expr],
    depth: usize,
  ) -> Option<()> {
    self.text.push('[');
    self.newline(depth + 1);
    self.expression(head, depth + 1)?;
    for arg in args {
      self.text.push(',');
      self.newline(depth + 1);
      self.expression(arg, depth + 1)?;
    }
    self.newline(depth);
    self.text.push(']');
    Some(())
  }

  fn expression(&mut self, expr: &Expr, depth: usize) -> Option<()> {
    match expr {
      Expr::String(s) => self.quoted(&format!("'{s}'")),
      Expr::Integer(n) if i64::try_from(*n).is_ok() => {
        self.text.push_str(&n.to_string());
      }
      Expr::Integer(n) => self.quoted(&n.to_string()),
      Expr::BigInteger(n) => self.quoted(&n.to_string()),
      Expr::Real(f) => self.real(*f)?,
      Expr::BigFloat(digits, _) => self.quoted(digits),
      Expr::List(items) => self.application(&id_expr("List"), items, depth)?,
      Expr::CurriedCall { func, args } => {
        self.application(func, args, depth)?;
      }
      Expr::Identifier(name) | Expr::Constant(name)
        if !matches!(name.as_str(), "Infinity" | "ComplexInfinity" | "I") =>
      {
        match name.as_str() {
          "True" => self.text.push_str("true"),
          "False" => self.text.push_str("false"),
          "Null" => self.text.push_str("null"),
          _ => self.quoted(&display_name(name)),
        }
      }
      Expr::FunctionCall { name, args }
        if name != "Plus" && name != "Times" =>
      {
        self.application(&id_expr(name), args, depth)?;
      }
      Expr::Image { .. } | Expr::Graphics { .. } => return None,
      _ => {
        if let Some(parts) = complex_full_form_parts(expr) {
          let pair = match parts {
            ComplexParts::Exact { re, im } => [re, im],
            ComplexParts::Float { re, im } => [Expr::Real(re), Expr::Real(im)],
          };
          self.application(&id_expr("Complex"), &pair, depth)?;
        } else {
          match decompose_expr(expr) {
            ExprForm::Atom(name) => self.quoted(&display_name(&name)),
            ExprForm::Composite { head, children } => {
              self.application(&id_expr(&head), &children, depth)?;
            }
          }
        }
      }
    }
    Some(())
  }
}

pub(crate) fn encode(expr: &Expr, compact: bool) -> Option<String> {
  let mut writer = Writer {
    text: String::new(),
    compact,
  };
  writer.expression(expr, 0)?;
  Some(writer.text)
}

fn string_atom(text: &str) -> Option<Expr> {
  if let Some(s) = text.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
    return Some(str_expr(s));
  }
  if let Ok(n) = text.parse::<i128>() {
    return Some(Expr::Integer(n));
  }
  if let Ok(n) = text.parse::<BigInt>() {
    return Some(Expr::BigInteger(n));
  }
  if text.contains('.') && text.parse::<f64>().is_ok() {
    let significant = text
      .split(['e', 'E'])
      .next()?
      .trim_start_matches(['-', '+', '0', '.'])
      .chars()
      .filter(char::is_ascii_digit)
      .count();
    return Some(Expr::BigFloat(text.to_string(), significant.max(1) as f64));
  }
  // Symbol names are data. Never feed strings from the document to the
  // language parser as executable source.
  if text.is_empty()
    || text
      .chars()
      .any(|c| !c.is_alphanumeric() && c != '$' && c != '`')
  {
    return None;
  }
  Some(id_expr(text))
}

fn decode_value(value: &Value) -> Option<Expr> {
  match value {
    Value::Bool(b) => Some(bool_expr(*b)),
    Value::Null => Some(null_expr()),
    Value::Number(n) => {
      if let Some(n) = n.as_i64() {
        return Some(Expr::Integer(n.into()));
      }
      if let Some(n) = n.as_u64() {
        return Some(Expr::Integer(n.into()));
      }
      Some(Expr::Real(n.as_f64()?))
    }
    Value::String(s) => string_atom(s),
    Value::Array(items) => {
      let (head, items) = items.split_first()?;
      let head = decode_value(head)?;
      let args = items.iter().map(decode_value).collect::<Option<Vec<_>>>()?;
      Some(match head {
        Expr::Identifier(ref name) if name == "List" => Expr::List(args.into()),
        Expr::Identifier(ref name) => call(name, args),
        head => Expr::CurriedCall {
          func: Box::new(head),
          args,
        },
      })
    }
    Value::Object(_) => None,
  }
}

pub(crate) fn decode(text: &str) -> Result<Expr, InterpreterError> {
  let Some(expr) = serde_json::from_str(text)
    .ok()
    .as_ref()
    .and_then(decode_value)
  else {
    return Ok(fail_expr());
  };
  // Evaluate once after constructing the entire tree, including held heads.
  crate::evaluator::evaluate_expr_to_expr(&expr)
}
