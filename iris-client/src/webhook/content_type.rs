#[cfg(test)]
mod tests;

use std::collections::HashMap;

const TSPECIALS: &str = "()<>@,;:\\\"/[]?=";
const CONTENT_TYPE_JSON: &str = "application/json";

fn is_token_char(character: char) -> bool {
    character > ' ' && character < '\u{7f}' && !TSPECIALS.contains(character)
}

fn consume_token(value: &str) -> (&str, &str) {
    let end = value
        .find(|character| !is_token_char(character))
        .unwrap_or(value.len());
    value.split_at(end)
}

fn consume_quoted(quoted: &str) -> Option<(String, &str)> {
    let mut value = String::new();
    let mut characters = quoted.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '"' => return Some((value, &quoted[index + 1..])),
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

fn consume_value(value: &str) -> Option<(String, &str)> {
    if let Some(quoted) = value.strip_prefix('"') {
        return consume_quoted(quoted);
    }
    let (token, rest) = consume_token(value);
    (!token.is_empty()).then(|| (token.to_owned(), rest))
}

struct Parameter<'a> {
    name: String,
    value: String,
    rest: &'a str,
}

fn consume_parameter(value: &str) -> Option<Parameter<'_>> {
    let rest = value.trim_start().strip_prefix(';')?.trim_start();
    let (name, rest) = consume_token(rest);
    if name.is_empty() {
        return None;
    }
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let (parameter, rest) = consume_value(rest)?;
    Some(Parameter {
        name: name.to_lowercase(),
        value: parameter,
        rest,
    })
}

fn valid_media_type(media_type: &str) -> bool {
    let (kind, rest) = consume_token(media_type);
    if kind.is_empty() {
        return false;
    }
    if rest.is_empty() {
        return true;
    }
    let Some(rest) = rest.strip_prefix('/') else {
        return false;
    };
    let (subtype, rest) = consume_token(rest);
    !subtype.is_empty() && rest.is_empty()
}

fn valid_parameters(mut rest: &str) -> bool {
    let mut parameters: HashMap<String, String> = HashMap::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return true;
        }
        let Some(parameter) = consume_parameter(rest) else {
            return rest.trim() == ";";
        };
        if parameters
            .get(&parameter.name)
            .is_some_and(|existing| *existing != parameter.value)
        {
            return false;
        }
        rest = parameter.rest;
        parameters.insert(parameter.name, parameter.value);
    }
}

fn media_type(value: &str) -> Option<String> {
    let base = value.split_once(';').map_or(value, |(base, _)| base);
    let media_type = base.to_lowercase().trim().to_owned();
    (valid_media_type(&media_type) && valid_parameters(&value[base.len()..])).then_some(media_type)
}

pub(super) fn is_json(value: &str) -> bool {
    media_type(value).is_some_and(|media_type| media_type == CONTENT_TYPE_JSON)
}
