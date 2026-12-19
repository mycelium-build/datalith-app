//! Compiles Bases expressions into Turso SQL with numbered placeholders.

mod builtins;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use turso::Value;

use datalith_core::expr::{
    self, ArithOp, CmpOp, DurationUnit, Expr, LogicOp, PropertyRef, ValType,
};
use datalith_core::filter::Filter;

const FORMULA_SUBSTITUTION_DEPTH: u32 = 32;

/// SQL binding strength of a fragment's top-level operator,
/// following `SQLite` operator precedence.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Precedence {
    Or = 1,
    And = 2,
    Not = 3,
    Comparison = 4,
    Additive = 5,
    Multiplicative = 6,
    Unary = 7,
    Atom = 9,
}

/// A compiled SQL fragment plus the precedence of its top-level operator,
/// so parents parenthesize children only when binding requires it.
pub(super) struct Sql {
    pub(super) text: String,
    pub(super) precedence: Precedence,
}

impl Sql {
    pub(super) fn atom(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            precedence: Precedence::Atom,
        }
    }

    /// Renders as a left operand binding at least `min`.
    pub(super) fn emit(&self, min: Precedence) -> String {
        if self.precedence < min {
            format!("({})", self.text)
        } else {
            self.text.clone()
        }
    }

    /// Renders as a right operand: left-associative chains must stay grouped.
    fn emit_strict(&self, min: Precedence) -> String {
        if self.precedence <= min {
            format!("({})", self.text)
        } else {
            self.text.clone()
        }
    }
}

/// Folds fragments into a left-associative chain of `operator`.
fn fold_binary(parts: Vec<Sql>, operator: &str, precedence: Precedence) -> Option<Sql> {
    let mut parts = parts.into_iter();
    let first = parts.next()?;
    let mut text = first.emit(precedence);
    for part in parts {
        text = format!("{text} {operator} {}", part.emit_strict(precedence));
    }
    Some(Sql { text, precedence })
}

/// Coerces a fragment to the filter truth domain:
/// NULL (a missing property) counts as false even under NOT.
pub(super) fn truthy(fragment: &Sql) -> Sql {
    Sql {
        text: format!("COALESCE({}, 0) <> 0", fragment.emit(Precedence::Or)),
        precedence: Precedence::Comparison,
    }
}

pub(super) struct BaseQueryCompiler {
    pub(super) parameters: Vec<Value>,
    number_offset: usize,
}

impl BaseQueryCompiler {
    pub(super) const fn new(number_offset: usize) -> Self {
        Self {
            parameters: Vec::new(),
            number_offset,
        }
    }

    /// Binds a value and returns its numbered placeholder (`?N`),
    /// so compiled fragments can be recombined in any statement order.
    pub(super) fn bind(&mut self, value: Value) -> String {
        self.parameters.push(value);
        let index = self.number_offset.saturating_add(self.parameters.len());
        format!("?{index}")
    }

    pub(super) fn compile_filter(&mut self, filter: &Filter) -> Result<String> {
        Ok(self.compile_filter_fragment(filter)?.text)
    }

    fn compile_filter_fragment(&mut self, filter: &Filter) -> Result<Sql> {
        match filter {
            Filter::MatchAll => Ok(Sql::atom("1")),
            Filter::And(filters) => {
                let parts = filters
                    .iter()
                    // A match-all conjunct is a no-op.
                    .filter(|filter| !matches!(filter, Filter::MatchAll))
                    .map(|filter| self.compile_filter_fragment(filter))
                    .collect::<Result<Vec<_>>>()?;
                Ok(fold_binary(parts, "AND", Precedence::And).unwrap_or_else(|| Sql::atom("1")))
            }
            Filter::Or(filters) => {
                // One true disjunct makes the whole OR true.
                if filters
                    .iter()
                    .any(|filter| matches!(filter, Filter::MatchAll))
                {
                    return Ok(Sql::atom("1"));
                }
                let parts = filters
                    .iter()
                    .map(|filter| self.compile_filter_fragment(filter))
                    .collect::<Result<Vec<_>>>()?;
                Ok(fold_binary(parts, "OR", Precedence::Or).unwrap_or_else(|| Sql::atom("0")))
            }
            Filter::Not(filter) => {
                let inner = truthy(&self.compile_filter_fragment(filter)?);
                Ok(Sql {
                    text: format!("NOT {}", inner.emit(Precedence::Comparison)),
                    precedence: Precedence::Not,
                })
            }
            Filter::Expression(expression) => Ok(truthy(&self.compile_expr(&expression.expr)?)),
        }
    }

    pub(super) fn compile_expr(&mut self, expression: &Expr) -> Result<Sql> {
        match expression {
            Expr::Null => Ok(Sql::atom("NULL")),
            Expr::Bool(value) => Ok(Sql::atom(if *value { "1" } else { "0" })),
            Expr::Number(value) => Ok(Sql::atom(self.bind(Value::Real(*value)))),
            Expr::Text(text) => Ok(Sql::atom(self.bind(Value::Text(text.clone())))),
            // Duration literals are consumed by date arithmetic at the
            // Arithmetic node below and never reach this arm in valid trees. => bail!("misplaced duration literal"),
            Expr::Property(reference) => Ok(Sql::atom(self.compile_property(reference)?)),
            Expr::Not(inner) => {
                let operand = self.compile_expr(inner)?;
                Ok(Sql {
                    text: format!("NOT {}", operand.emit(Precedence::Comparison)),
                    precedence: Precedence::Not,
                })
            }
            Expr::Neg(inner) => {
                let operand = self.compile_expr(inner)?;
                // Unary minus binds tightest; nested unary needs explicit grouping.
                let text = if operand.precedence >= Precedence::Unary {
                    format!("-({})", operand.text)
                } else {
                    format!("-{}", operand.text)
                };
                Ok(Sql {
                    text,
                    precedence: Precedence::Unary,
                })
            }
            Expr::Arithmetic { op, left, right } => self.compile_arithmetic(*op, left, right),
            Expr::Compare { op, left, right } => self.compile_compare(*op, left, right),
            Expr::Logic { op, left, right } => {
                let operator = match op {
                    LogicOp::And => "AND",
                    LogicOp::Or => "OR",
                };
                let precedence = match op {
                    LogicOp::And => Precedence::And,
                    LogicOp::Or => Precedence::Or,
                };
                let left_sql = truthy(&self.compile_expr(left)?);
                let right_sql = truthy(&self.compile_expr(right)?);
                Ok(fold_binary(vec![left_sql, right_sql], operator, precedence)
                    .unwrap_or_else(|| Sql::atom("1")))
            }
            Expr::Call(name, args) => self.compile_call(name, args),
            Expr::Method {
                subject,
                name,
                args,
            } => self.compile_method(subject, name, args),
        }
    }

    fn compile_arithmetic(&mut self, op: ArithOp, left: &Expr, right: &Expr) -> Result<Sql> {
        let left_type = left.infer();
        let right_type = right.infer();
        if matches!(op, ArithOp::Add | ArithOp::Subtract)
            && (left_type == ValType::Date || right_type == ValType::Date)
        {
            // Duration literals are text at this point;
            // convert them into a Turso datetime modifier bound as a parameter.
            if let Some(duration) = expr::coerce_duration(right)
                && left_type == ValType::Date
            {
                let modifier = duration_modifier(duration, op == ArithOp::Subtract)?;
                let left_sql = self.compile_expr(left)?;
                let placeholder = self.bind(Value::Text(modifier));
                return Ok(Sql::atom(format!(
                    "datetime({}, {placeholder})",
                    left_sql.emit(Precedence::Or)
                )));
            }
            if op == ArithOp::Add
                && let Some(duration) = expr::coerce_duration(left)
                && right_type == ValType::Date
            {
                let modifier = duration_modifier(duration, false)?;
                let right_sql = self.compile_expr(right)?;
                let placeholder = self.bind(Value::Text(modifier));
                return Ok(Sql::atom(format!(
                    "datetime({}, {placeholder})",
                    right_sql.emit(Precedence::Or)
                )));
            }
            if op == ArithOp::Subtract && left_type == ValType::Date && right_type == ValType::Date
            {
                let left_sql = self.compile_expr(left)?;
                let right_sql = self.compile_expr(right)?;
                let difference = Sql {
                    text: format!(
                        "julianday({}) - julianday({})",
                        left_sql.emit(Precedence::Or),
                        right_sql.emit(Precedence::Or)
                    ),
                    precedence: Precedence::Additive,
                };
                return Ok(Sql {
                    text: format!(
                        "{} * 86400000.0",
                        difference.emit(Precedence::Multiplicative)
                    ),
                    precedence: Precedence::Multiplicative,
                });
            }
        }
        let left_sql = self.compile_expr(left)?;
        let right_sql = self.compile_expr(right)?;
        // SQLite divides integers with truncation,
        // but the documented expression semantics are real-valued.
        if op == ArithOp::Divide {
            return Ok(Sql {
                text: format!(
                    "CAST({} AS REAL) / CAST({} AS REAL)",
                    left_sql.emit(Precedence::Or),
                    right_sql.emit(Precedence::Or)
                ),
                precedence: Precedence::Multiplicative,
            });
        }
        // Divide already returned above, so its arm here is a formality.
        let (operator, precedence) = match op {
            ArithOp::Add => ("+", Precedence::Additive),
            ArithOp::Subtract => ("-", Precedence::Additive),
            ArithOp::Multiply | ArithOp::Divide => ("*", Precedence::Multiplicative),
            ArithOp::Modulo => ("%", Precedence::Multiplicative),
        };
        Ok(fold_binary(vec![left_sql, right_sql], operator, precedence)
            .unwrap_or_else(|| Sql::atom("0")))
    }

    fn compile_compare(&mut self, op: CmpOp, left: &Expr, right: &Expr) -> Result<Sql> {
        // Missing properties are SQL NULL;
        // comparisons against the null literal follow the documented missing-value semantics.
        if matches!(right, Expr::Null) {
            let left_sql = self.compile_expr(left)?;
            let suffix = match op {
                CmpOp::Equal => "IS NULL",
                CmpOp::NotEqual => "IS NOT NULL",
                _ => bail!("null only supports equality comparisons"),
            };
            return Ok(Sql {
                text: format!("{} {suffix}", left_sql.emit(Precedence::Comparison)),
                precedence: Precedence::Comparison,
            });
        }
        if matches!(left, Expr::Null) {
            let swapped = match op {
                CmpOp::Greater => CmpOp::Less,
                CmpOp::Less => CmpOp::Greater,
                other => other,
            };
            return self.compile_compare(swapped, right, left);
        }
        let operator = match op {
            CmpOp::Equal => "=",
            CmpOp::NotEqual => "!=",
            CmpOp::Greater => ">",
            CmpOp::GreaterEqual => ">=",
            CmpOp::Less => "<",
            CmpOp::LessEqual => "<=",
        };
        let left_sql = self.compile_expr(left)?;
        let right_sql = self.compile_expr(right)?;
        Ok(
            fold_binary(vec![left_sql, right_sql], operator, Precedence::Comparison)
                .unwrap_or_else(|| Sql::atom("0")),
        )
    }

    /// Compiles a property source string
    /// (note path, file property, or formula name)
    /// into SQL with all formula references substituted.
    pub(super) fn compile_source(
        &mut self,
        source: &str,
        formulas: &BTreeMap<String, Expr>,
    ) -> Result<String> {
        let reference = expr::parse_property_ref(source)
            .map_err(|error| anyhow::anyhow!("invalid property {source:?}: {error}"))?;
        let resolved = match &reference {
            PropertyRef::Formula(name) => substitute_formula(name, formulas, 0)?,
            PropertyRef::Note(parts) => Expr::Property(PropertyRef::Note(parts.clone())),
            PropertyRef::File(field) => Expr::Property(PropertyRef::File(*field)),
        };
        Ok(self.compile_expr(&resolved)?.text)
    }
}

fn duration_modifier(duration: datalith_core::expr::Duration, negative: bool) -> Result<String> {
    let sign = if negative { '-' } else { '+' };
    let unit = duration.unit;
    let amount = if unit == DurationUnit::Week {
        duration
            .amount
            .checked_mul(unit.day_scale())
            .ok_or_else(|| anyhow::anyhow!("duration amount overflows"))?
    } else {
        duration.amount
    };
    Ok(format!("{sign}{amount} {}", unit.modifier()))
}

fn substitute_formula(name: &str, formulas: &BTreeMap<String, Expr>, depth: u32) -> Result<Expr> {
    if depth > FORMULA_SUBSTITUTION_DEPTH {
        bail!("formula references nest too deeply at {name:?}");
    }
    let body = formulas
        .get(name)
        .ok_or_else(|| anyhow::anyhow!("undeclared formula {name:?}"))?
        .clone();
    substitute_formula_in(body, formulas, depth.saturating_add(1))
}

fn substitute_formula_in(
    expression: Expr,
    formulas: &BTreeMap<String, Expr>,
    depth: u32,
) -> Result<Expr> {
    if depth > FORMULA_SUBSTITUTION_DEPTH {
        bail!("formula references nest too deeply");
    }
    Ok(match expression {
        Expr::Property(PropertyRef::Formula(name)) => substitute_formula(&name, formulas, depth)?,
        Expr::Property(_) | Expr::Null | Expr::Bool(_) | Expr::Number(_) | Expr::Text(_) => {
            expression
        }
        Expr::Not(inner) => Expr::Not(Box::new(substitute_formula_in(*inner, formulas, depth)?)),
        Expr::Neg(inner) => Expr::Neg(Box::new(substitute_formula_in(*inner, formulas, depth)?)),
        Expr::Arithmetic { op, left, right } => Expr::Arithmetic {
            op,
            left: Box::new(substitute_formula_in(*left, formulas, depth)?),
            right: Box::new(substitute_formula_in(*right, formulas, depth)?),
        },
        Expr::Compare { op, left, right } => Expr::Compare {
            op,
            left: Box::new(substitute_formula_in(*left, formulas, depth)?),
            right: Box::new(substitute_formula_in(*right, formulas, depth)?),
        },
        Expr::Logic { op, left, right } => Expr::Logic {
            op,
            left: Box::new(substitute_formula_in(*left, formulas, depth)?),
            right: Box::new(substitute_formula_in(*right, formulas, depth)?),
        },
        Expr::Call(name, args) => Expr::Call(
            name,
            args.into_iter()
                .map(|arg| substitute_formula_in(arg, formulas, depth))
                .collect::<Result<Vec<_>>>()?,
        ),
        Expr::Method {
            subject,
            name,
            args,
        } => Expr::Method {
            subject: Box::new(substitute_formula_in(*subject, formulas, depth)?),
            name,
            args: args
                .into_iter()
                .map(|arg| substitute_formula_in(arg, formulas, depth))
                .collect::<Result<Vec<_>>>()?,
        },
    })
}
