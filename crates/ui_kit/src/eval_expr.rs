//! Arithmetic in number fields (happypaint `utils/eval-expr.ts`, v0.216.1):
//! type `200-50%`, `*2`, `/3` or `(4+1)*8` and press Enter.
//!
//! A small recursive-descent parser; nothing is ever run as code. Grammar:
//!
//! ```text
//! expr   := term (('+' | '-') term)*
//! term   := factor (('*' | '/') factor)*
//! factor := ('+' | '-') factor | '(' expr ')' '%'? | number '%'?
//! ```
//!
//! `%` is a percentage of `base`, the field's current value: with base 200,
//! `50%` is 100 and `200-50%` is 100. A leading `*` or `/` works on the base
//! (`*2` is base × 2). A leading `+` or `-` is a sign, so `-5` in an X field
//! means x = −5.

/// The value of `text`, or `None` when it is not a valid expression or the
/// result is not finite (`1/0`); the caller then keeps the old value.
pub fn evaluate(text: &str, base: f64) -> Option<f64> {
    // Decimal commas: "12,5" is how half the world types 12.5.
    let chars: Vec<char> = text.trim().chars().collect();
    let mut src = String::with_capacity(chars.len());
    for (i, c) in chars.iter().enumerate() {
        let digit = |j: Option<usize>| j.and_then(|j| chars.get(j)).is_some_and(char::is_ascii_digit);
        if *c == ',' && digit(i.checked_sub(1)) && digit(Some(i + 1)) {
            src.push('.');
        } else {
            src.push(*c);
        }
    }
    if src.is_empty() {
        return None;
    }
    if src.starts_with(['*', '/']) {
        src = format!("{base}{src}");
    }
    let mut p = Parser { src: src.as_bytes(), pos: 0, base };
    let v = p.expr()?;
    p.ws();
    (p.pos == p.src.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    base: f64,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn percent(&mut self, v: f64) -> f64 {
        self.ws();
        if self.peek() == Some(b'%') {
            self.pos += 1;
            v * 0.01 * self.base
        } else {
            v
        }
    }

    fn factor(&mut self) -> Option<f64> {
        self.ws();
        match self.peek()? {
            b'+' => {
                self.pos += 1;
                self.factor()
            }
            b'-' => {
                self.pos += 1;
                self.factor().map(|v| -v)
            }
            b'(' => {
                self.pos += 1;
                let v = self.expr()?;
                self.ws();
                if self.peek() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(self.percent(v))
            }
            _ => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == b'.') {
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.src[start..self.pos]).ok()?;
                let n: f64 = s.parse().ok()?;
                Some(self.percent(n))
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.factor()?;
        loop {
            self.ws();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    v *= self.factor()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    v /= self.factor()?;
                }
                _ => return Some(v),
            }
        }
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            self.ws();
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    v += self.term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    v -= self.term()?;
                }
                _ => return Some(v),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    fn ev(s: &str) -> Option<f64> {
        evaluate(s, 0.0)
    }

    #[test]
    fn plain_numbers_signs_and_decimals() {
        assert_eq!(ev("42"), Some(42.0));
        assert_eq!(ev(" -5 "), Some(-5.0));
        assert_eq!(ev("+7"), Some(7.0));
        assert_eq!(ev("12.5"), Some(12.5));
        assert_eq!(ev("12,5"), Some(12.5));
    }

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(ev("2+3*4"), Some(14.0));
        assert_eq!(ev("(4+1)*8"), Some(40.0));
        assert_eq!(ev("10/4"), Some(2.5));
    }

    #[test]
    fn percent_is_of_the_base() {
        assert_eq!(evaluate("50%", 200.0), Some(100.0));
        assert_eq!(evaluate("200-50%", 200.0), Some(100.0));
        assert_eq!(evaluate("(10+10)%", 50.0), Some(10.0));
    }

    #[test]
    fn a_leading_times_or_divide_works_on_the_base() {
        assert_eq!(evaluate("*2", 120.0), Some(240.0));
        assert_eq!(evaluate("/3", 90.0), Some(30.0));
    }

    #[test]
    fn anything_else_is_rejected() {
        for bad in ["", "   ", "abc", "2+", "(1+2", "1/0", "alert(1)", "1e3", "2 2"] {
            assert_eq!(ev(bad), None, "{bad:?}");
        }
    }
}
