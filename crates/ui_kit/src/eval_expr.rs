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
//!
//! A number may carry a unit (`10mm`, `2 in`, `12pt`; happypaint v0.252.0)
//! when the field says what one of each is worth in its own unit
//! ([`evaluate_with_units`]); an unknown unit makes the text invalid.

/// How many field units one of a named unit is (`None`: not a unit).
pub type UnitFactor<'a> = &'a dyn Fn(&str) -> Option<f64>;

/// The value of `text`, or `None` when it is not a valid expression or the
/// result is not finite (`1/0`); the caller then keeps the old value.
pub fn evaluate(text: &str, base: f64) -> Option<f64> {
    evaluate_with_units(text, base, None)
}

/// [`evaluate`], where a number may name a unit: `units` gives how many
/// field units one of it is (`None` for a name the field does not know).
/// Without `units`, a unit makes the text invalid.
pub fn evaluate_with_units(text: &str, base: f64, units: Option<UnitFactor<'_>>) -> Option<f64> {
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
    let mut p = Parser { src: src.as_bytes(), pos: 0, base, units };
    let v = p.expr()?;
    p.ws();
    (p.pos == p.src.len() && v.is_finite()).then_some(v)
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    base: f64,
    units: Option<UnitFactor<'a>>,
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
                let mut n: f64 = s.parse().ok()?;
                // A unit after the number: `10mm`, `10 mm`.
                let mut at = self.pos;
                while self.src.get(at).is_some_and(u8::is_ascii_whitespace) {
                    at += 1;
                }
                let name_end =
                    (at..self.src.len()).find(|&i| !(self.src[i].is_ascii_alphabetic() || self.src[i] == b'"')).unwrap_or(self.src.len());
                if name_end > at {
                    let name = std::str::from_utf8(&self.src[at..name_end]).ok()?.to_ascii_lowercase();
                    let f = (self.units?)(&name).filter(|f| f.is_finite())?;
                    n *= f;
                    self.pos = name_end;
                }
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

    // A field shown in mm at 300 DPI: 1 in = 25.4 mm, 1 pt = 25.4/72 mm.
    fn mm(u: &str) -> Option<f64> {
        match u {
            "mm" => Some(1.0),
            "cm" => Some(10.0),
            "in" => Some(25.4),
            "pt" => Some(25.4 / 72.0),
            "px" => Some(25.4 / 300.0),
            _ => None,
        }
    }

    fn evu(s: &str) -> Option<f64> {
        super::evaluate_with_units(s, 0.0, Some(&mm))
    }

    fn near(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-9)
    }

    #[test]
    fn a_unit_after_a_number_converts_to_the_field_unit() {
        assert!(near(evu("1in"), 25.4));
        assert!(near(evu("2 cm"), 20.0));
        assert!(near(evu("72pt + 10mm"), 35.4));
        assert!(near(evu("(1in)*2"), 50.8));
        assert!(near(evu("300px"), 25.4));
        assert!(near(evu("1IN"), 25.4));
    }

    #[test]
    fn a_bare_number_is_in_the_field_unit() {
        assert_eq!(evu("12"), Some(12.0));
    }

    #[test]
    fn an_unknown_unit_or_units_with_no_resolver_is_not_a_number() {
        assert_eq!(evu("2furlongs"), None);
        assert_eq!(ev("10mm"), None);
    }

    #[test]
    fn anything_else_is_rejected() {
        for bad in ["", "   ", "abc", "2+", "(1+2", "1/0", "alert(1)", "1e3", "2 2"] {
            assert_eq!(ev(bad), None, "{bad:?}");
        }
    }
}
