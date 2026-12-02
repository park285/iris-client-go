use super::is_json;

#[test]
fn json_media_type_follows_go_mime_parsing() {
    let accepted = [
        "application/json",
        "Application/JSON",
        "application/json; charset=utf-8",
        " application/json ;charset=utf-8",
        "application/json;",
        "application/json; charset=utf-8; charset=utf-8",
        "application/json; q=\"a\\\"b\"",
        "application/json; name=\"\"",
    ];
    for value in accepted {
        assert!(is_json(value), "{value:?}");
    }
    let rejected = [
        "",
        "text/plain",
        "application",
        "application/",
        "application/json garbage",
        "application/json; charset=a; charset=b",
        "application/json; =x",
        "application/json; x",
        "application/json; x=\"unterminated",
        "application/json; x=\"a\r\nb\"",
        "application/json-patch+json",
    ];
    for value in rejected {
        assert!(!is_json(value), "{value:?}");
    }
}
