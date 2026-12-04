#[cfg(test)]
mod tests;

const LINE_PREFIXES: [&str; 6] = [
    "authorization:",
    "x-iris-secret:",
    "x-iris-token:",
    "x-api-key:",
    "cookie:",
    "set-cookie:",
];

const TOKEN_PREFIXES: [&str; 2] = ["bearer ", "signature="];

pub fn redact(text: &str) -> String {
    let mut output = text.to_owned();
    for prefix in LINE_PREFIXES {
        output = redact_prefix(output, prefix, true);
    }
    for prefix in TOKEN_PREFIXES {
        output = redact_prefix(output, prefix, false);
    }
    output
}

const fn ends_value(character: char, whole_line: bool) -> bool {
    if whole_line {
        return character == '\r' || character == '\n';
    }
    character.is_whitespace() || matches!(character, ',' | ';' | '"' | '\'')
}

fn redact_prefix(mut text: String, prefix: &str, whole_line: bool) -> String {
    let mut lower = text.to_ascii_lowercase();
    let mut search_from = 0;
    loop {
        let Some(found) = lower[search_from..].find(prefix) else {
            return text;
        };
        let rest_start = search_from + found + prefix.len();
        let Some(value_offset) =
            text[rest_start..].find(|character: char| !character.is_whitespace())
        else {
            return text;
        };
        let value_start = rest_start + value_offset;
        let value_end = text[value_start..]
            .find(|character| ends_value(character, whole_line))
            .map_or(text.len(), |offset| value_start + offset);
        text.replace_range(value_start..value_end, "***");
        lower.replace_range(value_start..value_end, "***");
        search_from = (value_start + 3).min(text.len());
    }
}
