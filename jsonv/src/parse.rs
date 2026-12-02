use std::collections::HashSet;
use std::fmt;

use super::value::{Member, Number, Object, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invalid;

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid JSON")
    }
}

impl std::error::Error for Invalid {}

const MAX_DEPTH: usize = 128;

pub fn decode_text(raw: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(raw).ok()?;
    Some(text.trim_prefix('\u{FEFF}'))
}

pub fn parse(text: &str) -> Result<Value, Invalid> {
    parse_numbers(text, |lexeme| {
        if !lexeme.is_integer() && lexeme.float().is_infinite() {
            return Err(Invalid);
        }
        Ok(Value::Number(lexeme))
    })
}

pub fn parse_numbers(
    text: &str,
    number: impl FnMut(Number) -> Result<Value, Invalid>,
) -> Result<Value, Invalid> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        position: 0,
        depth: 0,
        number,
    };
    let value = parser.value()?;
    parser.whitespace();
    if parser.position != parser.bytes.len() {
        return Err(Invalid);
    }
    Ok(value)
}

struct Parser<'a, F> {
    text: &'a str,
    bytes: &'a [u8],
    position: usize,
    depth: usize,
    number: F,
}

impl<F: FnMut(Number) -> Result<Value, Invalid>> Parser<'_, F> {
    fn whitespace(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.position) {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, Invalid> {
        if self.bytes[self.position..].starts_with(word.as_bytes()) {
            self.position += word.len();
            Ok(value)
        } else {
            Err(Invalid)
        }
    }

    fn value(&mut self) -> Result<Value, Invalid> {
        self.whitespace();
        match self.peek().ok_or(Invalid)? {
            b'n' => self.literal("null", Value::Null),
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'"' => self.string().map(Value::String),
            b'-' | b'0'..=b'9' => {
                let lexeme = self.number_lexeme()?;
                (self.number)(Number::new(lexeme))
            }
            b'[' => self.array(),
            b'{' => self.object(),
            _ => Err(Invalid),
        }
    }

    const fn enter(&mut self) -> Result<(), Invalid> {
        self.position += 1;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err(Invalid)
        } else {
            Ok(())
        }
    }

    fn array(&mut self) -> Result<Value, Invalid> {
        self.enter()?;
        let mut items = Vec::new();
        self.whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            self.depth -= 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b']') => {
                    self.position += 1;
                    self.depth -= 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(Invalid),
            }
        }
    }

    fn object(&mut self) -> Result<Value, Invalid> {
        self.enter()?;
        let mut members = Vec::new();
        let mut names = HashSet::new();
        self.whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            self.depth -= 1;
            return Ok(Value::Object(Object::from_parsed(members)));
        }
        loop {
            self.whitespace();
            if self.peek() != Some(b'"') {
                return Err(Invalid);
            }
            let name = self.string()?;
            if !names.insert(name.clone()) {
                return Err(Invalid);
            }
            self.whitespace();
            if self.peek() != Some(b':') {
                return Err(Invalid);
            }
            self.position += 1;
            let value = self.value()?;
            members.push(Member { name, value });
            self.whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b'}') => {
                    self.position += 1;
                    self.depth -= 1;
                    return Ok(Value::Object(Object::from_parsed(members)));
                }
                _ => return Err(Invalid),
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
        }
        self.position - start
    }

    fn number_lexeme(&mut self) -> Result<String, Invalid> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek() {
            Some(b'0') => self.position += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(Invalid),
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if self.digits() == 0 {
                return Err(Invalid);
            }
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.position += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.position += 1;
            }
            if self.digits() == 0 {
                return Err(Invalid);
            }
        }
        Ok(self.text[start..self.position].to_owned())
    }

    fn hex4(&mut self) -> Result<u32, Invalid> {
        let digits = self
            .bytes
            .get(self.position..self.position + 4)
            .ok_or(Invalid)?;
        let mut value = 0u32;
        for byte in digits {
            value = value * 16 + char::from(*byte).to_digit(16).ok_or(Invalid)?;
        }
        self.position += 4;
        Ok(value)
    }

    fn escape(&mut self, output: &mut String) -> Result<(), Invalid> {
        let byte = self.peek().ok_or(Invalid)?;
        self.position += 1;
        let decoded = match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{08}',
            b'f' => '\u{0C}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => self.unicode_escape()?,
            _ => return Err(Invalid),
        };
        output.push(decoded);
        Ok(())
    }

    fn unicode_escape(&mut self) -> Result<char, Invalid> {
        let first = self.hex4()?;
        if (0xDC00..=0xDFFF).contains(&first) {
            return Err(Invalid);
        }
        if !(0xD800..=0xDBFF).contains(&first) {
            return char::from_u32(first).ok_or(Invalid);
        }
        if !self.bytes[self.position..].starts_with(b"\\u") {
            return Err(Invalid);
        }
        self.position += 2;
        let second = self.hex4()?;
        if !(0xDC00..=0xDFFF).contains(&second) {
            return Err(Invalid);
        }
        char::from_u32(0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)).ok_or(Invalid)
    }

    fn string(&mut self) -> Result<String, Invalid> {
        self.position += 1;
        let mut output = String::new();
        let mut start = self.position;
        loop {
            let byte = self.peek().ok_or(Invalid)?;
            match byte {
                b'"' => {
                    output.push_str(&self.text[start..self.position]);
                    self.position += 1;
                    return Ok(output);
                }
                b'\\' => {
                    output.push_str(&self.text[start..self.position]);
                    self.position += 1;
                    self.escape(&mut output)?;
                    start = self.position;
                }
                0x00..=0x1F => return Err(Invalid),
                _ => self.position += 1,
            }
        }
    }
}
