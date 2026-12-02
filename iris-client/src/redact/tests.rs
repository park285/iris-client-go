use super::redact;

#[test]
fn redacts_header_values_and_tokens() {
    let cases = [
        (
            "error context Bearer abcdef1234567890 trailing",
            "abcdef1234567890",
        ),
        (
            "error context X-Iris-Secret: abcdef1234567890 trailing",
            "abcdef1234567890",
        ),
        ("error context X-Iris-Secret:\tabc123 trailing", "abc123"),
        ("error context X-Iris-Secret:abc123 trailing", "abc123"),
        ("authorization: bearer abc123", "abc123"),
        ("Authorization: Basic dXNlcjpwYXNz", "dXNlcjpwYXNz"),
        ("X-Iris-Token: token-value-xyz", "token-value-xyz"),
        ("X-API-Key: key-12345", "key-12345"),
        ("Cookie: session=secret-cookie", "secret-cookie"),
        ("Set-Cookie: id=abc; HttpOnly", "abc"),
        ("signature=deadbeefcafe more", "deadbeefcafe"),
    ];
    for (input, secret) in cases {
        let output = redact(input);
        assert!(!output.contains(secret), "{input:?} -> {output:?}");
        assert!(output.contains("***"), "{output}");
    }
}

#[test]
fn header_redaction_stops_at_the_line_end() {
    assert_eq!(
        redact("authorization: Basic Zm9v\nnext line"),
        "authorization: ***\nnext line"
    );
    assert_eq!(redact("signature=abc, other"), "signature=***, other");
    assert_eq!(redact("plain text"), "plain text");
}
