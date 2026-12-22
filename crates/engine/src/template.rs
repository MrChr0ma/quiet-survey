//! A small template engine in the style of Jinja. The flawed site puts the
//! visitor's text inside the template itself, so `{{ ... }}` gets evaluated.
//!
//! Supported: numbers, text, + - * / %, `config`, `config.NAME`,
//! `config['NAME']`, and any chain that ends in `popen('command')`.

/// Fills a template. `run` executes a system command for `popen`.
pub fn render(
    text: &str,
    config: &[(String, String)],
    run: &mut dyn FnMut(&str) -> String,
) -> Result<String, String> {
    let mut result = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let Some((inside, tail)) = after.split_once("}}") else {
            return Err(
                "TemplateSyntaxError: unexpected end of template, expected '}}'".to_string(),
            );
        };
        result += before;
        result += &evaluate(inside.trim(), config, run)?;
        rest = tail;
    }
    Ok(result + rest)
}

fn evaluate(
    text: &str,
    config: &[(String, String)],
    run: &mut dyn FnMut(&str) -> String,
) -> Result<String, String> {
    for call in ["popen(", "system(", "check_output("] {
        if let Some((_, after)) = text.split_once(call) {
            let quote = after.chars().next().filter(|c| matches!(c, '\'' | '"'));
            let command = quote.and_then(|q| after[1..].split_once(q));
            return match command {
                Some((command, _)) => Ok(run(command)),
                None => Err(format!("TemplateSyntaxError: {call} expects a text")),
            };
        }
    }
    let mut parser = Parser {
        chars: text.chars().collect(),
        at: 0,
        config,
    };
    let value = parser.sum()?;
    parser.skip_spaces();
    // Filters such as `|safe` change nothing here.
    if parser.at < parser.chars.len() && parser.chars[parser.at] != '|' {
        return Err(parser.error());
    }
    Ok(value.show())
}

enum Value {
    Number(i64),
    Text(String),
}

impl Value {
    fn show(&self) -> String {
        match self {
            Value::Number(number) => number.to_string(),
            Value::Text(text) => text.clone(),
        }
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    config: &'a [(String, String)],
}

impl Parser<'_> {
    fn error(&self) -> String {
        match self.chars.get(self.at) {
            Some(c) => format!("TemplateSyntaxError: unexpected '{c}'"),
            None => "TemplateSyntaxError: expression expected".to_string(),
        }
    }

    fn skip_spaces(&mut self) {
        while self.chars.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }

    fn take(&mut self, wanted: &[char]) -> Option<char> {
        self.skip_spaces();
        let c = *self.chars.get(self.at)?;
        wanted.contains(&c).then(|| {
            self.at += 1;
            c
        })
    }

    fn sum(&mut self) -> Result<Value, String> {
        let mut left = self.product()?;
        while let Some(sign) = self.take(&['+', '-']) {
            left = combine(left, sign, self.product()?)?;
        }
        Ok(left)
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut left = self.atom()?;
        while let Some(sign) = self.take(&['*', '/', '%']) {
            left = combine(left, sign, self.atom()?)?;
        }
        Ok(left)
    }

    fn atom(&mut self) -> Result<Value, String> {
        if self.take(&['(']).is_some() {
            let inner = self.sum()?;
            return self.take(&[')']).map(|_| inner).ok_or_else(|| self.error());
        }
        if let Some(quote) = self.take(&['\'', '"']) {
            return self.until(quote).map(Value::Text);
        }
        self.skip_spaces();
        let word: String = self.chars[self.at..]
            .iter()
            .take_while(|c| c.is_alphanumeric() || **c == '_')
            .collect();
        if word.is_empty() {
            return Err(self.error());
        }
        self.at += word.chars().count();
        if let Ok(number) = word.parse() {
            return Ok(Value::Number(number));
        }
        self.variable(&word)
    }

    fn until(&mut self, end: char) -> Result<String, String> {
        let text: String = self.chars[self.at..]
            .iter()
            .take_while(|c| **c != end)
            .collect();
        self.at += text.chars().count() + 1;
        if self.at > self.chars.len() {
            return Err("TemplateSyntaxError: unclosed text".to_string());
        }
        Ok(text)
    }

    /// A variable and what follows it: `.name`, `['name']`, `()`.
    fn variable(&mut self, name: &str) -> Result<Value, String> {
        let mut key = None;
        loop {
            if self.take(&['.']).is_some() {
                let word: String = self.chars[self.at..]
                    .iter()
                    .take_while(|c| c.is_alphanumeric() || **c == '_')
                    .collect();
                self.at += word.chars().count();
                if !["items", "values"].contains(&word.as_str()) {
                    key = Some(word);
                }
            } else if self.take(&['[']).is_some() {
                let Some(quote) = self.take(&['\'', '"']) else {
                    return Err(self.error());
                };
                key = Some(self.until(quote)?);
                if self.take(&[']']).is_none() {
                    return Err(self.error());
                }
            } else if self.take(&['(']).is_some() {
                self.until(')')?;
            } else {
                break;
            }
        }
        if name != "config" {
            // Unknown variables print nothing, as in Jinja.
            return Ok(Value::Text(String::new()));
        }
        let text = match key {
            Some(key) => self
                .config
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_default(),
            None => {
                let pairs: Vec<String> = self
                    .config
                    .iter()
                    .map(|(name, value)| format!("'{name}': '{value}'"))
                    .collect();
                format!("<Config {{{}}}>", pairs.join(", "))
            }
        };
        Ok(Value::Text(text))
    }
}

fn combine(left: Value, sign: char, right: Value) -> Result<Value, String> {
    let error = || format!("TypeError: unsupported operand for {sign}");
    match (left, sign, right) {
        (Value::Number(a), _, Value::Number(b)) => match sign {
            '+' => a.checked_add(b),
            '-' => a.checked_sub(b),
            '*' => a.checked_mul(b),
            '/' => a.checked_div(b),
            _ => a.checked_rem(b),
        }
        .map(Value::Number)
        .ok_or_else(error),
        (Value::Text(a), '+', Value::Text(b)) => Ok(Value::Text(a + &b)),
        (Value::Text(text), '*', Value::Number(times)) => {
            let times = usize::try_from(times).unwrap_or(0).min(50);
            Ok(Value::Text(text.repeat(times)))
        }
        _ => Err(error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(text: &str) -> Result<String, String> {
        let config = [("PASS".to_string(), "secret".to_string())];
        render(text, &config, &mut |command| format!("<{command}>"))
    }

    #[test]
    fn expressions() {
        for (text, wanted) in [
            ("Hi Ann", "Hi Ann"),
            ("a{{7*7}}b", "a49b"),
            ("{{ (1+2)*3 }}", "9"),
            ("{{'7'*7}}", "7777777"),
            ("{{config.PASS}}", "secret"),
            ("{{ config['PASS']|safe }}", "secret"),
            ("{{config.items()}}", "<Config {'PASS': 'secret'}>"),
            (
                "{{ cycler.__init__.__globals__.os.popen('id').read() }}",
                "<id>",
            ),
            ("{{nothing}}", ""),
        ] {
            assert_eq!(fill(text).as_deref(), Ok(wanted), "{text}");
        }
    }

    #[test]
    fn mistakes_do_not_panic() {
        for text in [
            "{{",
            "{{}}",
            "{{7*}}",
            "{{1/0}}",
            "{{'a}}",
            "{{é+}}",
            "{{config[}}",
            "{{popen(}}",
            "{{popen('}}",
        ] {
            assert!(fill(text).is_err(), "{text}");
        }
    }
}
