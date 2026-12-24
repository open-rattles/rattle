//! Tests for `cloud-db` against recorded DynamoDB JSON responses over a
//! loopback HTTP server (keeps `TcpListener` bound; no external network).

use crate::{
    Attr, Condition, Config, Credentials, Date, DynamoDb, Error, Item, QueryRequest, MAX_BODY,
    MAX_TABLE,
};
use object_store::sigv4::{self, Header};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn test_date() -> Date {
    Date { year: 2026, month: 12, day: 24, hour: 12, minute: 0, second: 0 }
}

fn test_creds() -> Credentials {
    Credentials::new("AKIAEXAMPLEKEY", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY")
}

struct Captured {
    head: String,
    body: String,
}

fn serve_once(status: &str, resp_body: &str) -> (String, thread::JoinHandle<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("local addr").to_string();
    let status = status.to_string();
    let resp_body = resp_body.to_string();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let header_end;
        loop {
            let n = stream.read(&mut chunk).expect("read");
            assert!(n > 0, "unexpected EOF before headers");
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos + 4;
                break;
            }
        }
        let head = String::from_utf8(buf[..header_end].to_vec()).expect("utf8 head");
        let content_len = head
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
            })
            .unwrap_or(0);
        while buf.len() < header_end + content_len {
            let n = stream.read(&mut chunk).expect("read body");
            assert!(n > 0, "unexpected EOF in body");
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = String::from_utf8(buf[header_end..header_end + content_len].to_vec()).expect("utf8 body");
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/x-amz-json-1.0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
            resp_body.len()
        );
        stream.write_all(resp.as_bytes()).expect("write");
        Captured { head, body }
    });
    (addr, handle)
}

fn header_value<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

fn make_client(addr: &str) -> DynamoDb {
    DynamoDb::new(Config::new(addr, "us-east-1", test_creds()))
}

#[test]
fn get_item_decodes_nested_types_and_matches_sigv4() {
    let recorded = r#"{"Item":{"pk":{"S":"user#1"},"ver":{"N":"9007199254740993"},"active":{"BOOL":true},"note":{"NULL":true},"tags":{"L":[{"S":"a"},{"N":"2"}]},"meta":{"M":{"role":{"S":"admin"}}}}}"#;
    let (addr, server) = serve_once("200 OK", recorded);
    let db = make_client(&addr);
    let key: Item = vec![("pk".to_string(), Attr::S("user#1".to_string()))];
    let item = db.get_item("users", &key, &test_date()).expect("get ok").expect("present");
    assert_eq!(item[0], ("pk".to_string(), Attr::S("user#1".to_string())));
    // Verbatim N preserves 64-bit integers beyond f64::MANTISSA_DIGITS.
    assert_eq!(item[1], ("ver".to_string(), Attr::N("9007199254740993".to_string())));
    assert_eq!(item[2], ("active".to_string(), Attr::Bool(true)));
    assert_eq!(item[3], ("note".to_string(), Attr::Null));
    assert_eq!(item[4], ("tags".to_string(), Attr::L(vec![Attr::S("a".to_string()), Attr::N("2".to_string())])));
    assert_eq!(item[5], ("meta".to_string(), Attr::M(vec![("role".to_string(), Attr::S("admin".to_string()))])));

    let cap = server.join().expect("server");
    assert!(cap.head.starts_with("POST / HTTP/1.1\r\n"));
    assert_eq!(header_value(&cap.head, "x-amz-target"), Some("DynamoDB_20120810.GetItem"));
    assert_eq!(header_value(&cap.head, "content-type"), Some("application/x-amz-json-1.0"));
    assert_eq!(cap.body, r#"{"TableName":"users","Key":{"pk":{"S":"user#1"}}}"#);

    let expected_sig = sigv4::sign(
        &test_creds(),
        "POST",
        "/",
        "",
        &[
            Header::new("content-type", "application/x-amz-json-1.0"),
            Header::new("x-amz-target", "DynamoDB_20120810.GetItem"),
        ],
        cap.body.as_bytes(),
        &test_date(),
        "us-east-1",
        "dynamodb",
        &addr,
    );
    assert_eq!(header_value(&cap.head, "authorization"), Some(expected_sig.authorization.as_str()));
    assert_eq!(header_value(&cap.head, "x-amz-content-sha256"), Some(expected_sig.content_sha256.as_str()));
}

#[test]
fn get_item_missing_returns_none() {
    let (addr, server) = serve_once("200 OK", "{}");
    let db = make_client(&addr);
    let key = vec![("pk".to_string(), Attr::S("missing".to_string()))];
    assert_eq!(db.get_item("users", &key, &test_date()).expect("ok"), None);
    let _ = server.join().expect("server");
}

#[test]
fn put_item_sends_condition_and_handles_conflict() {
    let cond = Condition::new("#v = :old")
        .name("#v", "version")
        .value(":old", Attr::N("1".to_string()));
    let item = vec![
        ("pk".to_string(), Attr::S("doc#1".to_string())),
        ("version".to_string(), Attr::N("2".to_string())),
    ];

    // Accepted conditional write.
    let (addr, server) = serve_once("200 OK", "{}");
    make_client(&addr).put_item("docs", &item, Some(&cond), &test_date()).expect("put ok");
    let cap = server.join().expect("server");
    assert_eq!(header_value(&cap.head, "x-amz-target"), Some("DynamoDB_20120810.PutItem"));
    assert_eq!(
        cap.body,
        r##"{"TableName":"docs","Item":{"pk":{"S":"doc#1"},"version":{"N":"2"}},"ConditionExpression":"#v = :old","ExpressionAttributeNames":{"#v":"version"},"ExpressionAttributeValues":{":old":{"N":"1"}}}"##
    );

    // Refused conditional write (concurrent change).
    let conflict = r#"{"__type":"com.amazonaws.dynamodb.v20120810#ConditionalCheckFailedException","message":"The conditional request failed"}"#;
    let (addr2, server2) = serve_once("400 Bad Request", conflict);
    let err = make_client(&addr2).put_item("docs", &item, Some(&cond), &test_date()).expect_err("must fail");
    let Error::ConditionFailed(se) = err else {
        panic!("expected ConditionFailed, got {err:?}");
    };
    assert_eq!(se.status, 400);
    assert_eq!(se.code, "ConditionalCheckFailedException");
    assert_eq!(se.message, "The conditional request failed");
    let _ = server2.join().expect("server");
}

#[test]
fn delete_item_and_conditional_conflict() {
    let key = vec![("pk".to_string(), Attr::S("doc#1".to_string()))];
    let (addr, server) = serve_once("200 OK", "{}");
    make_client(&addr).delete_item("docs", &key, None, &test_date()).expect("delete ok");
    let cap = server.join().expect("server");
    assert_eq!(header_value(&cap.head, "x-amz-target"), Some("DynamoDB_20120810.DeleteItem"));
    assert_eq!(cap.body, r#"{"TableName":"docs","Key":{"pk":{"S":"doc#1"}}}"#);

    let cond = Condition::new("attribute_exists(pk)");
    let conflict = r#"{"__type":"com.amazonaws.dynamodb.v20120810#ConditionalCheckFailedException","Message":"Item changed"}"#;
    let (addr2, server2) = serve_once("400 Bad Request", conflict);
    let err = make_client(&addr2).delete_item("docs", &key, Some(&cond), &test_date()).expect_err("must fail");
    assert!(matches!(err, Error::ConditionFailed(se) if se.code == "ConditionalCheckFailedException" && se.message == "Item changed"));
    let _ = server2.join().expect("server");
}

#[test]
fn query_returns_items_count_and_last_evaluated_key() {
    let recorded = r#"{"Items":[{"pk":{"S":"t#1"},"sk":{"S":"a"}},{"pk":{"S":"t#1"},"sk":{"S":"b"}}],"Count":2,"LastEvaluatedKey":{"pk":{"S":"t#1"},"sk":{"S":"b"}}}"#;
    let (addr, server) = serve_once("200 OK", recorded);
    let mut req = QueryRequest::new("events", "pk = :p");
    req.filter = Some("sk >= :s".to_string());
    req.values.push((":p".to_string(), Attr::S("t#1".to_string())));
    req.values.push((":s".to_string(), Attr::S("a".to_string())));
    req.limit = Some(2);
    let resp = make_client(&addr).query(&req, &test_date()).expect("query ok");
    assert_eq!(resp.count, 2);
    assert_eq!(resp.items.len(), 2);
    assert_eq!(resp.last_evaluated_key.as_ref().map(|k| k.len()), Some(2));

    let cap = server.join().expect("server");
    assert_eq!(header_value(&cap.head, "x-amz-target"), Some("DynamoDB_20120810.Query"));
    assert!(cap.body.contains(r#""KeyConditionExpression":"pk = :p""#));
    assert!(cap.body.contains(r#""FilterExpression":"sk >= :s""#));
    assert!(cap.body.contains(r#""Limit":2"#));
}

#[test]
fn non_condition_server_error_and_bad_json_are_reported() {
    let not_found = r#"{"__type":"com.amazonaws.dynamodb.v20120810#ResourceNotFoundException","message":"Requested resource not found"}"#;
    let (addr, server) = serve_once("400 Bad Request", not_found);
    let key = vec![("pk".to_string(), Attr::S("1".to_string()))];
    let err = make_client(&addr).get_item("nope", &key, &test_date()).expect_err("must fail");
    assert!(matches!(err, Error::Server(se) if se.status == 400 && se.code == "ResourceNotFoundException"));
    let _ = server.join().expect("server");

    let (addr2, server2) = serve_once("200 OK", "not-json");
    let err2 = make_client(&addr2).get_item("users", &key, &test_date()).expect_err("must fail");
    assert!(matches!(err2, Error::BadResponse(_)));
    let _ = server2.join().expect("server");
}

#[test]
fn validation_and_secret_redaction() {
    let cfg = Config::new("127.0.0.1:8000", "us-east-1", test_creds());
    assert!(!format!("{cfg:?}").contains("wJalrXUtnFEMI"));
    let db = DynamoDb::new(cfg);
    let key = vec![("pk".to_string(), Attr::S("1".to_string()))];

    assert!(matches!(db.get_item("", &key, &test_date()), Err(Error::BadTable(_))));
    assert!(matches!(db.get_item("bad/table", &key, &test_date()), Err(Error::BadTable(_))));
    assert!(matches!(db.get_item("a\r\nb", &key, &test_date()), Err(Error::BadTable(_))));
    assert!(matches!(db.get_item(&"t".repeat(MAX_TABLE + 1), &key, &test_date()), Err(Error::BadTable(_))));
    assert!(matches!(db.get_item("users", &Vec::new(), &test_date()), Err(Error::BadKey(_))));

    let bad_date = Date { year: 2026, month: 2, day: 30, hour: 0, minute: 0, second: 0 };
    assert!(matches!(db.get_item("users", &key, &bad_date), Err(Error::BadDate(_))));

    let huge = vec![("pk".to_string(), Attr::S("x".repeat(MAX_BODY + 1)))];
    assert!(matches!(db.put_item("users", &huge, None, &test_date()), Err(Error::TooLarge(_))));
}
