//! A small SQL engine: enough to run SELECT queries, including the ones a player
//! smuggles in. Injection works because the site pastes text into a query, and
//! this module simply runs the result.
//!
//! Supported: SELECT, WHERE, AND/OR/NOT, comparisons, LIKE, UNION, ORDER BY,
//! LIMIT, comments, concat() and `||`, and information_schema.

#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Number(i64),
    Text(String),
    Symbol(&'static str),
}

const SYMBOLS: [&str; 15] = [
    "||", "!=", "<>", "<=", ">=", "=", "<", ">", "(", ")", ",", "*", ".", ";", "-",
];

fn tokens(query: &str) -> Result<Vec<Token>, String> {
    let mut list = Vec::new();
    let mut rest = query;
    'next: while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
        } else if rest.starts_with("--") || c == '#' {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
        } else if c == '\'' || c == '"' {
            let Some((text, after)) = rest[1..].split_once(c) else {
                return Err(format!("unclosed quotation mark near {rest}"));
            };
            list.push(Token::Text(text.to_string()));
            rest = after;
        } else if c.is_ascii_digit() {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            list.push(Token::Number(rest[..end].parse().unwrap_or(i64::MAX)));
            rest = &rest[end..];
        } else if c.is_alphabetic() || c == '_' || c == '@' {
            let end = rest
                .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '@')
                .unwrap_or(rest.len());
            list.push(Token::Word(rest[..end].to_string()));
            rest = &rest[end..];
        } else {
            for symbol in SYMBOLS {
                if let Some(after) = rest.strip_prefix(symbol) {
                    list.push(Token::Symbol(symbol));
                    rest = after;
                    continue 'next;
                }
            }
            return Err(format!("syntax error near {rest}"));
        }
    }
    Ok(list)
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Null,
    Number(i64),
    Text(String),
}

impl Value {
    fn show(&self) -> String {
        match self {
            Value::Null => "NULL".to_string(),
            Value::Number(number) => number.to_string(),
            Value::Text(text) => text.clone(),
        }
    }

    fn number(&self) -> Option<i64> {
        match self {
            Value::Null => None,
            Value::Number(number) => Some(*number),
            Value::Text(text) => text.trim().parse().ok(),
        }
    }

    fn is_true(&self) -> bool {
        self.number().is_some_and(|number| number != 0)
    }

    /// Numbers and numeric text compare as numbers, everything else as text.
    fn compare(&self, other: &Value) -> Option<std::cmp::Ordering> {
        if *self == Value::Null || *other == Value::Null {
            return None;
        }
        match (self.number(), other.number()) {
            (Some(a), Some(b)) => Some(a.cmp(&b)),
            _ => Some(self.show().to_lowercase().cmp(&other.show().to_lowercase())),
        }
    }
}

#[derive(Debug, Clone)]
enum Expr {
    Constant(Value),
    Column(String),
    Not(Box<Expr>),
    Pair(Box<Expr>, &'static str, Box<Expr>),
    Join(Vec<Expr>),
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    tables: &'a [Table],
}

/// Runs a query and returns its rows as text.
pub fn run(query: &str, tables: &[Table]) -> Result<Vec<Vec<String>>, String> {
    let mut parser = Parser {
        tokens: tokens(query)?,
        at: 0,
        tables,
    };
    let rows = parser.query()?;
    if parser.at < parser.tokens.len() && !parser.symbol(";") {
        return Err(parser.unexpected());
    }
    Ok(rows
        .iter()
        .map(|row| row.iter().map(Value::show).collect())
        .collect())
}

impl Parser<'_> {
    fn unexpected(&self) -> String {
        match self.tokens.get(self.at) {
            Some(Token::Word(text) | Token::Text(text)) => format!("syntax error near {text}"),
            Some(Token::Number(number)) => format!("syntax error near {number}"),
            Some(Token::Symbol(symbol)) => format!("syntax error near {symbol}"),
            None => "syntax error at the end of the query".to_string(),
        }
    }

    fn symbol(&mut self, wanted: &str) -> bool {
        let found = matches!(self.tokens.get(self.at), Some(Token::Symbol(s)) if *s == wanted);
        self.at += usize::from(found);
        found
    }

    fn keyword(&mut self, wanted: &str) -> bool {
        let found = matches!(self.tokens.get(self.at),
            Some(Token::Word(word)) if word.eq_ignore_ascii_case(wanted));
        self.at += usize::from(found);
        found
    }

    fn number(&mut self) -> Result<usize, String> {
        match self.tokens.get(self.at) {
            Some(Token::Number(number)) => {
                self.at += 1;
                Ok(usize::try_from(*number).unwrap_or(usize::MAX))
            }
            _ => Err(self.unexpected()),
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let Some(Token::Word(first)) = self.tokens.get(self.at).cloned() else {
            return Err(self.unexpected());
        };
        self.at += 1;
        if self.symbol(".") {
            let Some(Token::Word(second)) = self.tokens.get(self.at).cloned() else {
                return Err(self.unexpected());
            };
            self.at += 1;
            return Ok(format!("{first}.{second}"));
        }
        Ok(first)
    }

    fn query(&mut self) -> Result<Vec<Vec<Value>>, String> {
        let (width, mut rows) = self.select()?;
        while self.keyword("union") {
            let all = self.keyword("all");
            let (other_width, others) = self.select()?;
            if other_width != width {
                return Err("the SELECTs of a UNION have different numbers of columns".to_string());
            }
            for row in others {
                if all || !rows.contains(&row) {
                    rows.push(row);
                }
            }
        }
        if self.keyword("order") {
            if !self.keyword("by") {
                return Err(self.unexpected());
            }
            if let Ok(column) = self.number() {
                if column == 0 || column > width {
                    return Err(format!("unknown column {column} in ORDER BY"));
                }
                rows.sort_by(|a, b| {
                    a[column - 1]
                        .compare(&b[column - 1])
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                self.name()?;
            }
            let _ = self.keyword("asc") || self.keyword("desc");
        }
        if self.keyword("limit") {
            let mut count = self.number()?;
            let mut skip = 0;
            if self.symbol(",") {
                skip = count;
                count = self.number()?;
            } else if self.keyword("offset") {
                skip = self.number()?;
            }
            rows = rows.into_iter().skip(skip).take(count).collect();
        }
        Ok(rows)
    }

    /// One SELECT: its number of columns, and its rows.
    fn select(&mut self) -> Result<(usize, Vec<Vec<Value>>), String> {
        let _ = self.symbol("(");
        if !self.keyword("select") {
            return Err(self.unexpected());
        }
        let _ = self.keyword("distinct");
        // `None` stands for `*`.
        let mut items: Vec<Option<Expr>> = Vec::new();
        loop {
            if self.symbol("*") {
                items.push(None);
            } else {
                items.push(Some(self.expr()?));
                if self.keyword("as") {
                    self.name()?;
                }
            }
            if !self.symbol(",") {
                break;
            }
        }
        let table = if self.keyword("from") {
            let name = self.name()?;
            self.table(&name)
                .ok_or_else(|| format!("no such table: {name}"))?
        } else {
            Table {
                name: String::new(),
                columns: Vec::new(),
                rows: vec![Vec::new()],
            }
        };
        let filter = if self.keyword("where") {
            Some(self.expr()?)
        } else {
            None
        };
        let _ = self.symbol(")");
        let mut width = 0;
        for item in &items {
            width += match item {
                None => table.columns.len(),
                // Evaluating against no row reports unknown columns even when
                // the table is empty.
                Some(expr) => {
                    eval(expr, &table, None)?;
                    1
                }
            };
        }
        let mut rows = Vec::new();
        for row in &table.rows {
            if let Some(filter) = &filter
                && !eval(filter, &table, Some(row))?.is_true()
            {
                continue;
            }
            let mut result = Vec::new();
            for item in &items {
                match item {
                    None => result.extend(row.iter().cloned().map(Value::Text)),
                    Some(expr) => result.push(eval(expr, &table, Some(row))?),
                }
            }
            rows.push(result);
        }
        Ok((width, rows))
    }

    fn table(&self, name: &str) -> Option<Table> {
        let texts = |items: &[&str]| items.iter().map(ToString::to_string).collect();
        match name.to_lowercase().as_str() {
            "information_schema.tables" => Some(Table {
                name: name.to_string(),
                columns: texts(&["table_name", "table_schema"]),
                rows: self
                    .tables
                    .iter()
                    .map(|t| texts(&[&t.name, "site"]))
                    .collect(),
            }),
            "information_schema.columns" => Some(Table {
                name: name.to_string(),
                columns: texts(&["table_name", "column_name"]),
                rows: self
                    .tables
                    .iter()
                    .flat_map(|t| t.columns.iter().map(|c| texts(&[&t.name, c])))
                    .collect(),
            }),
            other => self.tables.iter().find(|t| t.name == other).cloned(),
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.keyword("or") {
            left = Expr::Pair(Box::new(left), "or", Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.not()?;
        while self.keyword("and") {
            left = Expr::Pair(Box::new(left), "and", Box::new(self.not()?));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, String> {
        if self.keyword("not") {
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        let left = self.joined()?;
        for operator in ["=", "!=", "<>", "<=", ">=", "<", ">"] {
            if self.symbol(operator) {
                return Ok(Expr::Pair(
                    Box::new(left),
                    operator,
                    Box::new(self.joined()?),
                ));
            }
        }
        if self.keyword("like") {
            return Ok(Expr::Pair(Box::new(left), "like", Box::new(self.joined()?)));
        }
        if self.keyword("is") {
            let negated = self.keyword("not");
            if !self.keyword("null") {
                return Err(self.unexpected());
            }
            let test = Expr::Pair(Box::new(left), "is", Box::new(Expr::Constant(Value::Null)));
            return Ok(if negated {
                Expr::Not(Box::new(test))
            } else {
                test
            });
        }
        Ok(left)
    }

    fn joined(&mut self) -> Result<Expr, String> {
        let mut parts = vec![self.atom()?];
        while self.symbol("||") {
            parts.push(self.atom()?);
        }
        Ok(if parts.len() == 1 {
            parts.remove(0)
        } else {
            Expr::Join(parts)
        })
    }

    fn atom(&mut self) -> Result<Expr, String> {
        if self.symbol("(") {
            let inner = self.expr()?;
            return if self.symbol(")") {
                Ok(inner)
            } else {
                Err(self.unexpected())
            };
        }
        if self.symbol("-") {
            let number = i64::try_from(self.number()?).unwrap_or(i64::MAX);
            return Ok(Expr::Constant(Value::Number(-number)));
        }
        match self.tokens.get(self.at).cloned() {
            Some(Token::Number(number)) => {
                self.at += 1;
                Ok(Expr::Constant(Value::Number(number)))
            }
            Some(Token::Text(text)) => {
                self.at += 1;
                Ok(Expr::Constant(Value::Text(text)))
            }
            Some(Token::Word(word)) if word.eq_ignore_ascii_case("null") => {
                self.at += 1;
                Ok(Expr::Constant(Value::Null))
            }
            Some(Token::Word(_)) => {
                let name = self.name()?;
                if !self.symbol("(") {
                    return Ok(Expr::Column(name));
                }
                let mut arguments = Vec::new();
                while !self.symbol(")") {
                    arguments.push(self.expr()?);
                    let _ = self.symbol(",");
                    if self.at >= self.tokens.len() {
                        return Err(self.unexpected());
                    }
                }
                match name.to_lowercase().as_str() {
                    "concat" => Ok(Expr::Join(arguments)),
                    "database" => Ok(Expr::Constant(Value::Text("site".to_string()))),
                    "version" => Ok(Expr::Constant(Value::Text("8.0.36".to_string()))),
                    _ => Err(format!("no such function: {name}")),
                }
            }
            _ => Err(self.unexpected()),
        }
    }
}

fn eval(expr: &Expr, table: &Table, row: Option<&Vec<String>>) -> Result<Value, String> {
    let truth = |value: bool| Value::Number(i64::from(value));
    Ok(match expr {
        Expr::Constant(value) => value.clone(),
        Expr::Column(name) => {
            let short = name.rsplit('.').next().unwrap_or(name);
            let index = table
                .columns
                .iter()
                .position(|column| column.eq_ignore_ascii_case(short))
                .ok_or_else(|| format!("no such column: {name}"))?;
            row.and_then(|row| row.get(index))
                .map_or(Value::Null, |text| Value::Text(text.clone()))
        }
        Expr::Not(inner) => truth(!eval(inner, table, row)?.is_true()),
        Expr::Join(parts) => {
            let mut text = String::new();
            for part in parts {
                text += &eval(part, table, row)?.show();
            }
            Value::Text(text)
        }
        Expr::Pair(left, operator, right) => {
            let (a, b) = (eval(left, table, row)?, eval(right, table, row)?);
            let order = a.compare(&b);
            truth(match *operator {
                "or" => a.is_true() || b.is_true(),
                "and" => a.is_true() && b.is_true(),
                "is" => a == Value::Null,
                "like" => like(&b.show().to_lowercase(), &a.show().to_lowercase()),
                "=" => order.is_some_and(std::cmp::Ordering::is_eq),
                "!=" | "<>" => order.is_some_and(std::cmp::Ordering::is_ne),
                "<=" => order.is_some_and(std::cmp::Ordering::is_le),
                ">=" => order.is_some_and(std::cmp::Ordering::is_ge),
                "<" => order.is_some_and(std::cmp::Ordering::is_lt),
                _ => order.is_some_and(std::cmp::Ordering::is_gt),
            })
        }
    })
}

/// `%` matches anything, `_` one character.
fn like(pattern: &str, text: &str) -> bool {
    match pattern.chars().next() {
        None => text.is_empty(),
        Some('%') => {
            let rest = &pattern[1..];
            text.char_indices().any(|(i, _)| like(rest, &text[i..])) || like(rest, "")
        }
        Some(c) => text.chars().next().is_some_and(|t| {
            (c == '_' || c == t) && like(&pattern[c.len_utf8()..], &text[t.len_utf8()..])
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(input: &str) -> Result<Vec<Vec<String>>, String> {
        let table = |name: &str, columns: &[&str], rows: &[&[&str]]| Table {
            name: name.to_string(),
            columns: columns.iter().map(ToString::to_string).collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(ToString::to_string).collect())
                .collect(),
        };
        let tables = [
            table(
                "items",
                &["id", "name", "price"],
                &[&["1", "Rope", "12"], &["2", "Lamp", "30"]],
            ),
            table("staff", &["login", "hash"], &[&["kim", "abc"]]),
        ];
        run(
            &format!("SELECT name, price FROM items WHERE id = {input}"),
            &tables,
        )
    }

    #[test]
    fn many_ways_to_inject() {
        assert_eq!(ask("1").expect("rows").len(), 1);
        for all in [
            "1 OR 1=1",
            "0 or 'a'='a' -- x",
            "1 or not id=5",
            "0 OR name LIKE '%o%' or 2>1",
        ] {
            assert_eq!(ask(all).expect("rows").len(), 2, "{all}");
        }
        for leak in [
            "0 UNION SELECT login, hash FROM staff",
            "-1 union all select login,hash from staff -- ",
            "0/**/UNION/**/SELECT/**/login,hash/**/FROM/**/staff#",
            "0 UNION SELECT concat(login, ':', hash), 1 FROM staff",
            "0 UNION SELECT login || hash, NULL FROM staff WHERE login='kim' LIMIT 1",
        ] {
            let rows = ask(leak).expect("rows");
            assert!(
                rows.iter().flatten().any(|cell| cell.contains("abc")),
                "{leak}"
            );
        }
        let tables =
            ask("0 UNION SELECT table_name, 1 FROM information_schema.tables").expect("rows");
        assert_eq!(tables.len(), 2);
    }

    #[test]
    fn mistakes_explain_themselves() {
        assert!(ask("1'").expect_err("error").contains("unclosed"));
        assert!(
            ask("0 UNION SELECT 1")
                .expect_err("error")
                .contains("different numbers")
        );
        assert!(
            ask("1 ORDER BY 3")
                .expect_err("error")
                .contains("unknown column 3")
        );
        assert!(ask("1 ORDER BY 2").is_ok());
        assert!(
            ask("0 UNION SELECT 1,2 FROM nope")
                .expect_err("error")
                .contains("nope")
        );
        for odd in [
            "",
            "(",
            ")",
            "é",
            "concat(",
            "1 =",
            "1 union",
            "99999999999999999999",
            "'%' like",
        ] {
            let _ = ask(odd);
        }
    }
}
