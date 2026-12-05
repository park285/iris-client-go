#[cfg(test)]
mod tests;

use std::borrow::Cow;

const TSPECIALS: &str = "()<>@,;:\\\"/[]?=";
const CONTENT_TYPE_JSON: &str = "application/json";

type Consumed<'a> = (Cow<'a, str>, &'a str);

fn is_token_char(character: char) -> bool {
    character > ' ' && character < '\u{7f}' && !TSPECIALS.contains(character)
}

fn consume_token(value: &str) -> (&str, &str) {
    let end = value
        .find(|character| !is_token_char(character))
        .unwrap_or(value.len());
    value.split_at(end)
}

fn consume_quoted(quoted: &str) -> Option<Consumed<'_>> {
    let end = quoted.find(['"', '\\', '\r', '\n'])?;
    if quoted[end..].starts_with('"') {
        return Some((Cow::Borrowed(&quoted[..end]), &quoted[end + 1..]));
    }
    let mut value = String::new();
    let mut characters = quoted.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '"' => return Some((Cow::Owned(value), &quoted[index + 1..])),
            '\r' | '\n' => return None,
            '\\' => match characters.peek() {
                Some(&(_, next)) if TSPECIALS.contains(next) => {
                    value.push(next);
                    characters.next();
                }
                _ => value.push(character),
            },
            _ => value.push(character),
        }
    }
    None
}

fn consume_value(value: &str) -> Option<Consumed<'_>> {
    if let Some(quoted) = value.strip_prefix('"') {
        return consume_quoted(quoted);
    }
    let (token, rest) = consume_token(value);
    (!token.is_empty()).then_some((Cow::Borrowed(token), rest))
}

struct Parameter<'a> {
    name: &'a str,
    value: Cow<'a, str>,
    rest: &'a str,
}

fn consume_parameter(value: &str) -> Option<Parameter<'_>> {
    let rest = value.trim_start().strip_prefix(';')?.trim_start();
    let (name, rest) = consume_token(rest);
    if name.is_empty() {
        return None;
    }
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let (value, rest) = consume_value(rest)?;
    Some(Parameter { name, value, rest })
}

fn conflicts(mut earlier: &str, parameter: &Parameter<'_>) -> bool {
    while let Some(seen) = consume_parameter(earlier) {
        if seen.name.eq_ignore_ascii_case(parameter.name) && seen.value != parameter.value {
            return true;
        }
        earlier = seen.rest;
    }
    false
}

fn valid_parameters(parameters: &str) -> bool {
    let mut rest = parameters;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return true;
        }
        let Some(parameter) = consume_parameter(rest) else {
            return rest.trim() == ";";
        };
        if conflicts(&parameters[..parameters.len() - rest.len()], &parameter) {
            return false;
        }
        rest = parameter.rest;
    }
}

pub(super) fn is_json(value: &str) -> bool {
    let base = value.split_once(';').map_or(value, |(base, _)| base);
    base.trim().eq_ignore_ascii_case(CONTENT_TYPE_JSON) && valid_parameters(&value[base.len()..])
}
