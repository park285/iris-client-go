pub struct Store {
    sentinel: char,
    kind: &'static str,
    values: Vec<String>,
}

impl Store {
    pub(crate) const fn new(sentinel: char, kind: &'static str) -> Self {
        Self {
            sentinel,
            kind,
            values: Vec::new(),
        }
    }

    pub(crate) fn put(&mut self, value: String) -> String {
        let token = self.token(self.values.len());
        self.values.push(value);
        token
    }

    pub(crate) fn restore(&self, text: &str) -> String {
        let mut output = String::with_capacity(text.len());
        let mut last = 0;
        let mut next = 0;
        while let Some(offset) = text[next..].find(self.sentinel) {
            let start = next + offset;
            match self.matched(text, start) {
                Some((index, end)) => {
                    output.push_str(&text[last..start]);
                    output.push_str(&self.values[index]);
                    last = end;
                    next = end;
                }
                None => next = start + self.sentinel.len_utf8(),
            }
        }
        output.push_str(&text[last..]);
        output
    }

    pub(crate) fn indent_following_lines(&mut self, text: &str, prefix: &str) {
        let mut next = 0;
        while let Some(offset) = text[next..].find(self.sentinel) {
            let start = next + offset;
            let Some((index, end)) = self.matched(text, start) else {
                next = start + self.sentinel.len_utf8();
                continue;
            };
            self.values[index] = indent_after_first(&self.values[index], prefix);
            next = end;
        }
    }

    fn matched(&self, text: &str, start: usize) -> Option<(usize, usize)> {
        let digits = text[start + self.sentinel.len_utf8()..].strip_prefix(self.kind)?;
        let mut index = 0_usize;
        let mut width = 0;
        for byte in digits.bytes().take_while(u8::is_ascii_digit) {
            index = index * 10 + usize::from(byte - b'0');
            width += 1;
            if index >= self.values.len() {
                return None;
            }
        }
        let closed = digits[width..].starts_with(self.sentinel);
        if width == 0 || !closed || (width > 1 && digits.starts_with('0')) {
            return None;
        }
        let end = start + 2 * self.sentinel.len_utf8() + self.kind.len() + width;
        Some((index, end))
    }

    fn token(&self, index: usize) -> String {
        let mut token = String::new();
        token.push(self.sentinel);
        token.push_str(self.kind);
        token.push_str(&index.to_string());
        token.push(self.sentinel);
        token
    }
}

fn indent_after_first(value: &str, prefix: &str) -> String {
    let body = value.strip_suffix('\n').unwrap_or(value);
    let mut output = String::with_capacity(value.len());
    for (line, text) in body.split('\n').enumerate() {
        if line > 0 {
            output.push('\n');
            if !text.is_empty() {
                output.push_str(prefix);
            }
        }
        output.push_str(text);
    }
    output
}

#[cfg(test)]
#[path = "store/tests.rs"]
mod tests;
