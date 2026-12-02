#[cfg(test)]
mod tests;

use rustls::RootCertStore;
use rustls_pki_types::CertificateDer;

use crate::error::{Error, Kind};
use crate::pem;

fn trim_space(bytes: &[u8]) -> &[u8] {
    let space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let start = bytes
        .iter()
        .position(|byte| !space(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !space(byte))
        .map_or(start, |index| index + 1);
    &bytes[start..end]
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::new(Kind::Config, format!("parse H3 CA cert file: {reason}"))
}

pub fn parse_roots(pem_bytes: &[u8]) -> Result<RootCertStore, Error> {
    let mut roots = RootCertStore::empty();
    let mut remaining = pem_bytes;
    while !trim_space(remaining).is_empty() {
        let trimmed = trim_space(remaining);
        if !trimmed.starts_with(b"-----BEGIN ") {
            return Err(invalid("non-PEM data"));
        }
        let decoded = pem::decode(trimmed).ok_or_else(|| invalid("malformed PEM block"))?;
        if decoded.block.kind != b"CERTIFICATE" || decoded.block.headers {
            return Err(invalid("unexpected PEM block"));
        }
        roots
            .add(CertificateDer::from(decoded.block.bytes))
            .map_err(|error| invalid(format!("invalid certificate: {error}")))?;
        remaining = decoded.rest;
    }
    if roots.is_empty() {
        return Err(invalid("no PEM certificate"));
    }
    Ok(roots)
}
