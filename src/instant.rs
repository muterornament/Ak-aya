//! Bounded, offline instant answers. No eval, network, or user code execution.
use serde::Serialize;
#[derive(Debug, PartialEq, Serialize)]
pub struct InstantAnswer {
    pub kind: &'static str,
    pub label: String,
    pub value: String,
}
struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl Parser<'_> {
    fn ws(&mut self) {
        while self
            .bytes
            .get(self.pos)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.pos += 1;
        }
    }
    fn take(&mut self, c: u8) -> bool {
        self.ws();
        if self.bytes.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self, depth: u8) -> Option<f64> {
        let mut v = self.term(depth)?;
        loop {
            if self.take(b'+') {
                v += self.term(depth)?;
            } else if self.take(b'-') {
                v -= self.term(depth)?;
            } else {
                break;
            }
        }
        Some(v)
    }
    fn term(&mut self, depth: u8) -> Option<f64> {
        let mut v = self.factor(depth)?;
        loop {
            if self.take(b'*') {
                v *= self.factor(depth)?;
            } else if self.take(b'/') {
                let n = self.factor(depth)?;
                if n == 0.0 {
                    return None;
                }
                v /= n;
            } else {
                break;
            }
        }
        Some(v)
    }
    fn factor(&mut self, depth: u8) -> Option<f64> {
        if depth > 24 {
            return None;
        }
        if self.take(b'-') {
            return Some(-self.factor(depth + 1)?);
        }
        if self.take(b'+') {
            return self.factor(depth + 1);
        }
        if self.take(b'(') {
            let v = self.expr(depth + 1)?;
            return self.take(b')').then_some(v);
        }
        self.ws();
        let start = self.pos;
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
        {
            self.pos += 1;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse()
            .ok()
    }
}
fn number(n: f64) -> Option<String> {
    if !n.is_finite() {
        return None;
    }
    Some(
        format!("{n:.10}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned(),
    )
}
fn unit(s: &str) -> Option<(&'static str, f64)> {
    Some(match s {
        "mm" => ("length", 0.001),
        "cm" => ("length", 0.01),
        "m" => ("length", 1.),
        "km" => ("length", 1000.),
        "in" => ("length", 0.0254),
        "ft" => ("length", 0.3048),
        "mi" => ("length", 1609.344),
        "mg" => ("mass", 0.001),
        "g" => ("mass", 1.),
        "kg" => ("mass", 1000.),
        "lb" => ("mass", 453.59237),
        "s" => ("time", 1.),
        "min" => ("time", 60.),
        "h" => ("time", 3600.),
        "day" => ("time", 86400.),
        _ => return None,
    })
}
pub fn answer(query: &str) -> Option<InstantAnswer> {
    let q = query.trim().to_ascii_lowercase();
    if q.len() > 128 {
        return None;
    }
    let words: Vec<_> = q.split_whitespace().collect();
    if words.len() == 4 && words[2] == "to" {
        let n: f64 = words[0].parse().ok()?;
        let result = match (words[1], words[3]) {
            ("c", "f") => n * 9. / 5. + 32.,
            ("f", "c") => (n - 32.) * 5. / 9.,
            _ => {
                let (a, x) = unit(words[1])?;
                let (b, y) = unit(words[3])?;
                if a != b {
                    return None;
                }
                n * x / y
            }
        };
        return Some(InstantAnswer {
            kind: "conversion",
            label: query.into(),
            value: format!("{} {}", number(result)?, words[3]),
        });
    }
    if !q.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/'))
        || !q.bytes().all(|b| {
            b.is_ascii_digit()
                || b.is_ascii_whitespace()
                || matches!(b, b'+' | b'-' | b'*' | b'/' | b'(' | b')' | b'.')
        })
    {
        return None;
    }
    let mut p = Parser {
        bytes: q.as_bytes(),
        pos: 0,
    };
    let result = p.expr(0)?;
    p.ws();
    if p.pos != p.bytes.len() {
        return None;
    }
    Some(InstantAnswer {
        kind: "calculator",
        label: query.into(),
        value: number(result)?,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calculation_and_units() {
        assert_eq!(answer("45 * 18").unwrap().value, "810");
        assert_eq!(answer("(2+3)*4").unwrap().value, "20");
        assert_eq!(answer("10 / 4").unwrap().value, "2.5");
        assert_eq!(answer("100 cm to m").unwrap().value, "1 m");
        assert_eq!(answer("32 f to c").unwrap().value, "0 c");
        assert!(answer("100 usd to inr").is_none());
        assert!(answer("1/0").is_none());
        assert!(answer("1+2 apples").is_none());
    }
}
