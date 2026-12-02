#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::fmt;

use serde::de::{self, DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    reject_duplicate_names(bytes)?;
    serde_json::from_slice(bytes)
}

pub fn reject_duplicate_names(bytes: &[u8]) -> Result<(), serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    Unique.deserialize(&mut deserializer)?;
    deserializer.end()
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
pub const fn is_zero(value: &i64) -> bool {
    *value == 0
}

pub fn nullable_elements<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    let elements = Option::<Vec<Option<T>>>::deserialize(deserializer)?;
    Ok(elements
        .unwrap_or_default()
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect())
}

pub fn nullable<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Option::unwrap_or_default)
}

struct Unique;

impl<'de> DeserializeSeed<'de> for Unique {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Unique {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<(), A::Error> {
        while sequence.next_element_seed(Self)?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut names = HashSet::new();
        while let Some(name) = map.next_key::<String>()? {
            if !names.insert(name) {
                return Err(de::Error::custom("duplicate object member name"));
            }
            map.next_value_seed(Self)?;
        }
        Ok(())
    }
}

pub const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Leading,
    Scalar,
    Structure,
    Text,
    Escape,
}

#[derive(Default)]
pub struct ValueScanner {
    position: usize,
    depth: usize,
    mode: Mode,
}

impl ValueScanner {
    pub fn feed(&mut self, bytes: &[u8]) -> Option<usize> {
        while let Some(&byte) = bytes.get(self.position) {
            self.position += 1;
            if let Some(end) = self.step(byte) {
                return Some(end);
            }
        }
        None
    }

    fn step(&mut self, byte: u8) -> Option<usize> {
        match self.mode {
            Mode::Leading => {
                self.start(byte);
                None
            }
            Mode::Scalar => {
                (is_space(byte) || b"{}[],:\"".contains(&byte)).then_some(self.position - 1)
            }
            Mode::Structure => self.step_structure(byte),
            Mode::Text => self.step_text(byte),
            Mode::Escape => {
                self.mode = Mode::Text;
                None
            }
        }
    }

    const fn start(&mut self, byte: u8) {
        if is_space(byte) {
            return;
        }
        self.mode = match byte {
            b'{' | b'[' => {
                self.depth = 1;
                Mode::Structure
            }
            b'"' => Mode::Text,
            _ => Mode::Scalar,
        };
    }

    const fn step_structure(&mut self, byte: u8) -> Option<usize> {
        match byte {
            b'"' => self.mode = Mode::Text,
            b'{' | b'[' => self.depth += 1,
            b'}' | b']' => {
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 0 {
                    return Some(self.position);
                }
            }
            _ => {}
        }
        None
    }

    const fn step_text(&mut self, byte: u8) -> Option<usize> {
        match byte {
            b'\\' => self.mode = Mode::Escape,
            b'"' if self.depth == 0 => return Some(self.position),
            b'"' => self.mode = Mode::Structure,
            _ => {}
        }
        None
    }
}
