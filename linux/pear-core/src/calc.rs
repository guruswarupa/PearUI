//! A small calculator for the search box: `2+3*4`, `(1+2)^3`, `10 / 4`, `7 % 3`, `5x2`, `9 ÷ 3`.
//!
//! Precedence, highest first: `^` (right to left), unary minus, `* / % x ×  ÷`, `+ -`.

/// The value of `input` if it reads as arithmetic: it must contain a digit and at least one operator
/// (a bare number is not a calculation), and every character must belong to the expression.
pub fn evaluate(input: &str) -> Option<f64> {
    let text = input.trim();
    let has_digit = text.chars().any(|c| c.is_ascii_digit());
    let has_operator = text.chars().skip(1).any(|c| "+-*/%^x×÷".contains(c));
    if !has_digit || !has_operator {
        return None;
    }
    let mut parser = Parser { chars: text.chars().filter(|c| !c.is_whitespace()).collect(), pos: 0 };
    let value = parser.expr()?;
    (parser.pos == parser.chars.len() && value.is_finite()).then_some(value)
}

/// Formats a result for display: up to 10 decimals, trailing zeros trimmed, thousands separated.
pub fn display(value: f64) -> String {
    let rounded = format!("{:.10}", value);
    let trimmed = rounded.trim_end_matches('0').trim_end_matches('.');
    let (negative, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = digits.split_once('.').map_or((digits, None), |(w, f)| (w, Some(f)));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let mut out = String::new();
    if negative && trimmed != "-0" {
        out.push('-');
    }
    out.push_str(&grouped);
    if let Some(f) = fraction {
        out.push('.');
        out.push_str(f);
    }
    out
}

/// The value with no separators, which is what gets copied.
pub fn plain(value: f64) -> String {
    display(value).replace(',', "")
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.pos += 1;
            let rhs = self.term()?;
            value = if op == '+' { value + rhs } else { value - rhs };
        }
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        while let Some(op @ ('*' | '/' | '%' | 'x' | '×' | '÷')) = self.peek() {
            self.pos += 1;
            let rhs = self.power()?;
            value = match op {
                '/' | '÷' => value / rhs,
                '%' => value % rhs,
                _ => value * rhs,
            };
        }
        Some(value)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.pos += 1;
            let exponent = self.power()?; // right to left: 2^3^2 = 2^(3^2)
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        if self.peek() == Some('-') {
            self.pos += 1;
            return self.unary().map(|v| -v);
        }
        self.atom()
    }

    fn atom(&mut self) -> Option<f64> {
        if self.peek() == Some('(') {
            self.pos += 1;
            let value = self.expr()?;
            if self.peek() != Some(')') {
                return None;
            }
            self.pos += 1;
            return Some(value);
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            self.pos += 1;
        }
        self.chars[start..self.pos].iter().collect::<String>().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(evaluate("2+3*4"), Some(14.0));
        assert_eq!(evaluate("(2+3)*4"), Some(20.0));
        assert_eq!(evaluate("2^3^2"), Some(512.0));
        assert_eq!(evaluate("-3+5"), Some(2.0));
        assert_eq!(evaluate("2*-3"), Some(-6.0));
    }

    #[test]
    fn operator_spellings() {
        assert_eq!(evaluate("10/4"), Some(2.5));
        assert_eq!(evaluate("5÷2"), Some(2.5));
        assert_eq!(evaluate("2x3"), Some(6.0));
        assert_eq!(evaluate("2×3"), Some(6.0));
        assert_eq!(evaluate("7%3"), Some(1.0));
        assert_eq!(evaluate(" 1 + 2 "), Some(3.0));
    }

    #[test]
    fn not_a_calculation() {
        assert_eq!(evaluate("5"), None, "a bare number");
        assert_eq!(evaluate("firefox"), None);
        assert_eq!(evaluate("2+"), None);
        assert_eq!(evaluate("(2+3"), None);
        assert_eq!(evaluate("2+3)"), None);
        assert_eq!(evaluate("1/0"), None, "infinity is not an answer");
        assert_eq!(evaluate("-5"), None, "a signed number, no operator between values");
    }

    #[test]
    fn formatting() {
        assert_eq!(display(14.0), "14");
        assert_eq!(display(2.5), "2.5");
        assert_eq!(display(1234567.0), "1,234,567");
        assert_eq!(display(-1234.5), "-1,234.5");
        assert_eq!(display(0.1 + 0.2), "0.3");
        assert_eq!(plain(1234567.0), "1234567");
    }
}
