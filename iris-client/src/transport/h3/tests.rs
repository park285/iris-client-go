use std::net::SocketAddr;

use super::{is_loopback_host, join_host_port, parse_roots, select_address};

fn certificate() -> String {
    rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
        .expect("certificate")
        .cert
        .pem()
}

#[test]
fn ca_bundle_accepts_certificate_blocks_with_blank_lines() {
    let bundle = format!("\n{}\n\n{}\n", certificate(), certificate());
    let roots = parse_roots(bundle.as_bytes()).expect("two certificates");
    assert_eq!(roots.len(), 2);
}

#[test]
fn ca_bundle_rejects_anything_but_plain_certificates() {
    let first = certificate();
    let with_headers = first.replacen(
        "-----BEGIN CERTIFICATE-----\n",
        "-----BEGIN CERTIFICATE-----\nProc-Type: 4,ENCRYPTED\n\n",
        1,
    );
    let cases = [
        format!("leading\n{first}"),
        format!("{first}trailing"),
        format!("{first}-----BEGIN PRIVATE KEY-----\naW52YWxpZA==\n-----END PRIVATE KEY-----\n"),
        with_headers,
        "-----BEGIN CERTIFICATE-----\naW52YWxpZA==\n-----END CERTIFICATE-----\n".to_owned(),
        "-----BEGIN CERTIFICATE-----\nnot base64\n".to_owned(),
        " \n\t\n".to_owned(),
    ];
    for pem in cases {
        let error = parse_roots(pem.as_bytes()).expect_err(&pem);
        assert!(
            error.to_string().starts_with("iris: parse H3 CA cert file"),
            "{error}"
        );
    }
}

#[test]
fn loopback_hosts_are_recognised() {
    for host in [
        "localhost",
        "LOCALHOST",
        "127.0.0.1",
        "127.8.9.10",
        "::1",
        "::ffff:127.0.0.1",
    ] {
        assert!(is_loopback_host(host), "{host}");
    }
    for host in [
        "example.com",
        "0.0.0.0",
        "::",
        "10.0.0.1",
        "localhost.example",
    ] {
        assert!(!is_loopback_host(host), "{host}");
    }
}

#[test]
fn dial_addresses_prefer_the_requested_family() {
    let v4: SocketAddr = "192.0.2.1:443".parse().expect("v4");
    let v6: SocketAddr = "[2001:db8::1]:443".parse().expect("v6");
    assert_eq!(select_address(&[v4, v6], true), Some(v6));
    assert_eq!(select_address(&[v6, v4], false), Some(v4));
    assert_eq!(select_address(&[v4], true), Some(v4));
    assert_eq!(select_address(&[], false), None);
    assert_eq!(join_host_port("::1", 443), "[::1]:443");
    assert_eq!(join_host_port("iris.test", 31001), "iris.test:31001");
}
