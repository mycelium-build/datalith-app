use anyhow::{Result, bail};
use turso::Value;

use datalith_core::expr::{Expr, FileField, PropertyRef};

use super::{BaseQueryCompiler, Precedence, Sql, truthy};
use crate::catalog::database::{FILE_NAME_SQL, UNKNOWN_CREATION, escape_like_pattern};

const TOKENS: &[(&str, &str)] = &[
    ("YYYY", "%Y"),
    ("YY", "%y"),
    ("MM", "%m"),
    ("DD", "%d"),
    ("HH", "%H"),
    ("mm", "%M"),
    ("ss", "%S"),
];

impl BaseQueryCompiler {
    pub(super) fn compile_call(&mut self, name: &str, args: &[Expr]) -> Result<Sql> {
        match name {
            "file.hasTag" => {
                let [Expr::Text(tag)] = args else {
                    bail!("file.hasTag takes one string argument")
                };
                let contains = Expr::Method {
                    subject: Box::new(Expr::Property(PropertyRef::Note(vec!["tags".to_string()]))),
                    name: "contains".to_string(),
                    args: vec![Expr::Text(tag.clone())],
                };
                self.compile_expr(&contains)
            }
            "file.hasLink" => {
                let [Expr::Text(link)] = args else {
                    bail!("file.hasLink takes one string argument")
                };
                let target = self.bind(Value::Text(link.clone()));
                let target_path = self.bind(Value::Text(link.clone()));
                Ok(Sql::atom(format!(
                    "EXISTS (SELECT 1 FROM wiki_links WHERE source_path = documents.path \
                     AND target_path IS NOT NULL AND (target = {target} OR target_path = {target_path}))"
                )))
            }
            "file.inFolder" => {
                let [Expr::Text(folder)] = args else {
                    bail!("file.inFolder takes one string argument")
                };
                let exact = self.bind(Value::Text(folder.clone()));
                let prefix = self.bind(Value::Text(format!("{}/%", escape_like_pattern(folder))));
                Ok(Sql {
                    text: format!("folder = {exact} OR folder LIKE {prefix} ESCAPE '\\'"),
                    precedence: Precedence::Or,
                })
            }
            "today" | "now" => {
                // Frozen per refresh: the executor overwrites this payload once.
                Ok(Sql::atom(self.bind(Value::Text(String::new()))))
            }
            "if" => {
                let [condition, then, otherwise] = args else {
                    bail!("if takes three arguments")
                };
                let condition_sql = truthy(&self.compile_expr(condition)?);
                let then_sql = self.compile_expr(then)?;
                let otherwise_sql = self.compile_expr(otherwise)?;
                Ok(Sql::atom(format!(
                    "CASE WHEN {} THEN {} ELSE {} END",
                    condition_sql.emit(Precedence::Or),
                    then_sql.emit(Precedence::Or),
                    otherwise_sql.emit(Precedence::Or)
                )))
            }
            "min" | "max" => {
                let sqls = args
                    .iter()
                    .map(|arg| Ok(self.compile_expr(arg)?.emit(Precedence::Or)))
                    .collect::<Result<Vec<_>>>()?;
                Ok(Sql::atom(format!("{name}({})", sqls.join(", "))))
            }
            "date" | "datetime" | "time" | "julianday" | "abs" | "round" | "length" | "lower"
            | "upper" | "trim" | "ltrim" | "rtrim" | "instr" => {
                let [inner] = args else {
                    bail!("{name} takes one argument")
                };
                let inner_sql = self.compile_expr(inner)?;
                Ok(Sql::atom(format!(
                    "{name}({})",
                    inner_sql.emit(Precedence::Or)
                )))
            }
            "replace" | "substr" => {
                let sqls = args
                    .iter()
                    .map(|arg| Ok(self.compile_expr(arg)?.emit(Precedence::Or)))
                    .collect::<Result<Vec<_>>>()?;
                Ok(Sql::atom(format!("{name}({})", sqls.join(", "))))
            }
            _ => bail!("unsupported function {name:?}"),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn compile_method(
        &mut self,
        subject: &Expr,
        name: &str,
        args: &[Expr],
    ) -> Result<Sql> {
        match name {
            "contains" => {
                // Lists check element membership; strings check substrings.
                let subject_sql = self.compile_expr(subject)?;
                let Some(arg) = args.first() else {
                    bail!(".contains takes one argument")
                };
                let arg_sql = self.compile_expr(arg)?;
                let subject = subject_sql.emit(Precedence::Or);
                let arg = arg_sql.emit(Precedence::Comparison);
                Ok(Sql::atom(format!(
                    "CASE WHEN json_type({subject}) = 'array' \
                     THEN EXISTS (SELECT 1 FROM json_each({subject}) AS each \
                     WHERE {arg} = each.atom) \
                     ELSE instr(COALESCE({subject}, ''), {arg}) > 0 END"
                )))
            }
            "toFixed" => {
                let subject_sql = self.compile_expr(subject)?;
                let digits = integer_argument(args.first(), ".toFixed")?;
                self.parameters.push(Value::Text(format!("%.{digits}f")));
                Ok(Sql::atom(format!(
                    "format(?, {})",
                    subject_sql.emit(Precedence::Or)
                )))
            }
            "round" => {
                let subject_sql = self.compile_expr(subject)?;
                let digits = integer_argument(args.first(), ".round")?;
                let placeholder = self.bind(Value::Integer(i64::from(digits)));
                Ok(Sql::atom(format!(
                    "round({}, {placeholder})",
                    subject_sql.emit(Precedence::Or)
                )))
            }
            "startsWith" | "endsWith" => {
                let subject_sql = self.compile_expr(subject)?;
                let [argument] = args else {
                    bail!(".{name} takes one argument")
                };
                let needle = self.compile_expr(argument)?.emit(Precedence::Or);
                // Quote GLOB metacharacters as bracket groups before adding our wildcard.
                let quoted = format!(
                    "replace(replace(replace({needle}, '[', '[[]'), '*', '[*]'), '?', '[?]')"
                );
                let pattern = if name == "startsWith" {
                    format!("{quoted} || '*'")
                } else {
                    format!("'*' || {quoted}")
                };
                Ok(Sql {
                    text: format!(
                        "{} GLOB ({pattern})",
                        subject_sql.emit(Precedence::Comparison)
                    ),
                    precedence: Precedence::Comparison,
                })
            }
            "lower" | "upper" | "trim" | "abs" => {
                let subject_sql = self.compile_expr(subject)?;
                Ok(Sql::atom(format!(
                    "{name}({})",
                    subject_sql.emit(Precedence::Or)
                )))
            }
            "date" => {
                let subject_sql = self.compile_expr(subject)?;
                Ok(Sql::atom(format!(
                    "date({})",
                    subject_sql.emit(Precedence::Or)
                )))
            }
            "format" => {
                let Some(Expr::Text(pattern)) = args.first() else {
                    bail!(".format requires a string literal")
                };
                let strftime_pattern = moment_to_strftime(pattern);
                let subject_sql = self.compile_expr(subject)?;
                let placeholder = self.bind(Value::Text(strftime_pattern));
                Ok(Sql::atom(format!(
                    "strftime({placeholder}, {})",
                    subject_sql.emit(Precedence::Or)
                )))
            }
            _ => bail!("unsupported method .{name}"),
        }
    }

    pub(super) fn compile_property(&mut self, reference: &PropertyRef) -> Result<String> {
        match reference {
            PropertyRef::Note(parts) => {
                let placeholder = self.bind(Value::Text(json_path(parts)));
                Ok(format!("json_extract(metadata, {placeholder})"))
            }
            PropertyRef::File(field) => Ok(match field {
                FileField::Name => FILE_NAME_SQL.to_string(),
                FileField::Ext => "extension".into(),
                FileField::Path => "path".into(),
                FileField::Folder => "folder".into(),
                FileField::Size => "size_bytes".into(),
                FileField::Mtime => {
                    "datetime(nullif(modified_ns, 0) / 1000000000, 'unixepoch')".into()
                }
                FileField::Ctime => {
                    let unknown = self.bind(Value::Integer(UNKNOWN_CREATION));
                    format!("datetime(nullif(created_ns, {unknown}) / 1000000000, 'unixepoch')")
                }
                FileField::Links => "(SELECT group_concat(target_path, ', ') FROM wiki_links \
                     WHERE source_path = documents.path \
                     AND target_path IS NOT NULL AND is_embed = 0)"
                    .into(),
                FileField::Embeds => "(SELECT group_concat(target_path, ', ') FROM wiki_links \
                     WHERE source_path = documents.path \
                     AND target_path IS NOT NULL AND is_embed = 1)"
                    .into(),
                FileField::Backlinks => "(SELECT group_concat(source_path, ', ') FROM wiki_links \
                     WHERE target_path = documents.path)"
                    .into(),
                // `tags` is an ordinary frontmatter key (a YAML list, or a
                // single text when one tag); read it like any note property.
                FileField::Tags => {
                    self.compile_property(&PropertyRef::Note(vec!["tags".to_string()]))?
                }
                FileField::Properties => "json(metadata)".into(),
            }),
            PropertyRef::Formula(_) => bail!("unresolved formula reference"),
        }
    }
}

fn integer_argument(arg: Option<&Expr>, method: &str) -> Result<u8> {
    let Some(Expr::Number(value)) = arg else {
        bail!("{method} requires a numeric literal");
    };
    if value.fract() != 0.0 || *value < 0.0 || *value > 30.0 {
        bail!("{method} requires a whole number between 0 and 30");
    }
    value
        .to_string()
        .parse::<u8>()
        .map_err(|_| anyhow::anyhow!("{method} requires a whole number"))
}

/// Maps common moment.js tokens onto strftime directives;
/// literal text passes through with `%` escaped.
#[must_use]
fn moment_to_strftime(pattern: &str) -> String {
    let mut output = String::new();
    for character in pattern.chars() {
        if character == '%' {
            output.push_str("%%");
        } else {
            output.push(character);
        }
    }
    // Token rewriting happens per known token below;
    // the loop above only escapes stray directives so the mapping pass can insert them safely.
    rewrite_tokens(&output)
}

fn rewrite_tokens(input: &str) -> String {
    let mut output = input.to_string();
    for (token, directive) in TOKENS {
        output = output.replace(token, directive);
    }
    output
}

fn json_path(parts: &[String]) -> String {
    parts.iter().fold("$".to_string(), |mut path, part| {
        path.push('.');
        path.push_str(&serde_json::to_string(part).unwrap_or_else(|_| "\"\"".into()));
        path
    })
}
