//! Amazon DynamoDB client (`GetItem`, `PutItem`, `DeleteItem`, `Query`)
//! over `stack/client`, reusing `object_store::sigv4` and `stack/json`.

use crate::error::{Error, ServerError};
use client::request::Request;
use client::url::Url;
use client::{Options, Response};
use json::Value;
use object_store::sigv4::{self, Credentials, Date, Header};

/// Maximum DynamoDB table name length, in bytes.
pub const MAX_TABLE: usize = 255;

/// Maximum serialized request body size, in bytes (1 MiB).
pub const MAX_BODY: usize = 1024 * 1024;

/// Maximum error body size parsed for `__type` and `message`, in bytes.
pub const MAX_ERROR_BODY: usize = 64 * 1024;

const CONTENT_TYPE: &str = "application/x-amz-json-1.0";
const TARGET_PREFIX: &str = "DynamoDB_20120810.";
const CONDITION_FAILED_CODE: &str = "ConditionalCheckFailedException";

/// A DynamoDB document item: attribute names and typed values in order.
pub type Item = Vec<(String, Attr)>;

/// A typed DynamoDB AttributeValue in its JSON wire representation.
#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
    /// String (`{"S": "..."}`).
    S(String),
    /// Number stored verbatim as its decimal text (`{"N": "42"}`) to avoid
    /// losing precision through `f64`.
    N(String),
    /// Boolean (`{"BOOL": true}`).
    Bool(bool),
    /// Null (`{"NULL": true}`).
    Null,
    /// List (`{"L": [...]}`).
    L(Vec<Attr>),
    /// Map (`{"M": {...}}`).
    M(Item),
}

impl Attr {
    /// Encodes this attribute in DynamoDB JSON wire format.
    pub fn to_json(&self) -> Value {
        match self {
            Attr::S(s) => Value::Object(vec![("S".to_string(), Value::String(s.clone()))]),
            Attr::N(n) => Value::Object(vec![("N".to_string(), Value::String(n.clone()))]),
            Attr::Bool(b) => Value::Object(vec![("BOOL".to_string(), Value::Bool(*b))]),
            Attr::Null => Value::Object(vec![("NULL".to_string(), Value::Bool(true))]),
            Attr::L(items) => {
                Value::Object(vec![("L".to_string(), Value::Array(items.iter().map(Attr::to_json).collect()))])
            }
            Attr::M(entries) => Value::Object(vec![("M".to_string(), item_to_json(entries))]),
        }
    }

    /// Decodes a DynamoDB AttributeValue JSON object.
    pub fn from_json(value: &Value) -> Result<Attr, Error> {
        let Value::Object(fields) = value else {
            return Err(Error::BadResponse("attribute value is not an object"));
        };
        if fields.len() != 1 {
            return Err(Error::BadResponse("attribute value must have exactly one type tag"));
        }
        let (tag, inner) = &fields[0];
        match (tag.as_str(), inner) {
            ("S", Value::String(s)) => Ok(Attr::S(s.clone())),
            ("N", Value::String(n)) => Ok(Attr::N(n.clone())),
            ("BOOL", Value::Bool(b)) => Ok(Attr::Bool(*b)),
            ("NULL", Value::Bool(true)) => Ok(Attr::Null),
            ("L", Value::Array(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(Attr::from_json(item)?);
                }
                Ok(Attr::L(out))
            }
            ("M", Value::Object(_)) => Ok(Attr::M(item_from_json(inner)?)),
            _ => Err(Error::BadResponse("unsupported or malformed attribute value")),
        }
    }
}

fn item_to_json(item: &Item) -> Value {
    Value::Object(item.iter().map(|(k, v)| (k.clone(), v.to_json())).collect())
}

fn item_from_json(value: &Value) -> Result<Item, Error> {
    let Value::Object(fields) = value else {
        return Err(Error::BadResponse("item is not a JSON object"));
    };
    let mut out = Vec::with_capacity(fields.len());
    for (k, v) in fields {
        out.push((k.clone(), Attr::from_json(v)?));
    }
    Ok(out)
}

fn find_field<'a>(fields: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    fields.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// A condition attached to `PutItem` or `DeleteItem` (for optimistic locking
/// / failing when an item changed concurrently).
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub expression: String,
    pub names: Vec<(String, String)>,
    pub values: Item,
}

impl Condition {
    pub fn new(expression: &str) -> Condition {
        Condition {
            expression: expression.to_string(),
            names: Vec::new(),
            values: Vec::new(),
        }
    }

    pub fn name(mut self, placeholder: &str, attr_name: &str) -> Condition {
        self.names.push((placeholder.to_string(), attr_name.to_string()));
        self
    }

    pub fn value(mut self, placeholder: &str, val: Attr) -> Condition {
        self.values.push((placeholder.to_string(), val));
        self
    }
}

/// Parameters for a DynamoDB `Query` call.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryRequest {
    pub table: String,
    pub key_condition: String,
    pub filter: Option<String>,
    pub names: Vec<(String, String)>,
    pub values: Item,
    pub limit: Option<u32>,
    pub exclusive_start_key: Option<Item>,
}

impl QueryRequest {
    pub fn new(table: &str, key_condition: &str) -> QueryRequest {
        QueryRequest {
            table: table.to_string(),
            key_condition: key_condition.to_string(),
            filter: None,
            names: Vec::new(),
            values: Vec::new(),
            limit: None,
            exclusive_start_key: None,
        }
    }
}

/// Result of a DynamoDB `Query` call.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryResponse {
    pub items: Vec<Item>,
    pub count: u64,
    pub last_evaluated_key: Option<Item>,
}

/// Endpoint, region, and credentials for DynamoDB.
#[derive(Clone)]
pub struct Config {
    /// Host (and optional port), e.g. `"dynamodb.us-east-1.amazonaws.com"` or
    /// `"127.0.0.1:8000"`. No scheme; `http://` is used.
    pub endpoint: String,
    /// AWS region for SigV4 scope, e.g. `"us-east-1"`.
    pub region: String,
    /// Access key ID and secret access key (secret redacted in `Debug`).
    pub credentials: Credentials,
    /// SigV4 service name (`"dynamodb"`).
    pub service: String,
}

impl Config {
    pub fn new(endpoint: &str, region: &str, credentials: Credentials) -> Config {
        Config {
            endpoint: endpoint.to_string(),
            region: region.to_string(),
            credentials,
            service: "dynamodb".to_string(),
        }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("credentials", &"[redacted]")
            .field("service", &self.service)
            .finish()
    }
}

/// Client for Amazon DynamoDB's JSON RPC API (`DynamoDB_20120810`).
pub struct DynamoDb {
    config: Config,
    options: Options,
}

impl DynamoDb {
    pub fn new(config: Config) -> DynamoDb {
        DynamoDb { config, options: Options::default() }
    }

    pub fn with_options(config: Config, options: Options) -> DynamoDb {
        DynamoDb { config, options }
    }

    fn send_target(&self, op: &str, payload: &Value, date: &Date) -> Result<Value, Error> {
        check_date(date)?;
        let body = json::encode(payload);
        if body.len() > MAX_BODY {
            return Err(Error::TooLarge("the request body"));
        }
        let target = format!("{TARGET_PREFIX}{op}");
        let url_text = format!("http://{}/", self.config.endpoint);
        let url = Url::parse(&url_text).map_err(|_| Error::BadHeader("the URL could not be parsed"))?;
        let authority = url.authority();

        let sign_headers = [
            Header::new("content-type", CONTENT_TYPE),
            Header::new("x-amz-target", &target),
        ];
        let signed = sigv4::sign(
            &self.config.credentials,
            "POST",
            "/",
            "",
            &sign_headers,
            body.as_bytes(),
            date,
            &self.config.region,
            &self.config.service,
            &authority,
        );

        let request = Request::new("POST", &url_text)
            .map_err(|_| Error::BadHeader("the URL could not be built"))?
            .header("content-type", CONTENT_TYPE)
            .map_err(|_| Error::BadHeader("content-type"))?
            .header("x-amz-target", &target)
            .map_err(|_| Error::BadHeader("x-amz-target"))?
            .header("x-amz-date", &signed.amz_date)
            .map_err(|_| Error::BadHeader("x-amz-date"))?
            .header("x-amz-content-sha256", &signed.content_sha256)
            .map_err(|_| Error::BadHeader("x-amz-content-sha256"))?
            .header("Authorization", &signed.authorization)
            .map_err(|_| Error::BadHeader("Authorization"))?
            .body(body.as_bytes());

        let response = client::send(&request, &self.options).map_err(|e| {
            Error::Client(match e {
                client::Error::BadUrl(_) => "the URL is not valid",
                client::Error::BadRequest(_) => "the request is not valid",
                client::Error::Connect(_) => "could not connect",
                client::Error::Timeout => "timed out",
                client::Error::Io(_) => "the connection failed",
                client::Error::Malformed(_) => "the answer is malformed",
                client::Error::TooLarge(_) => "the answer is too large",
                #[allow(unreachable_patterns)]
                _ => "the connection could not be secured",
            })
        })?;

        if !(200..300).contains(&response.status) {
            return Err(parse_error(&response));
        }
        let text = std::str::from_utf8(&response.body)
            .map_err(|_| Error::BadResponse("response body is not valid UTF-8"))?;
        json::decode(text).map_err(|_| Error::BadResponse("response body is not valid JSON"))
    }

    /// Reads one item by primary key. Returns `Ok(None)` when absent.
    pub fn get_item(&self, table: &str, key: &Item, date: &Date) -> Result<Option<Item>, Error> {
        check_table(table)?;
        check_non_empty_map(key, "key")?;
        let payload = Value::Object(vec![
            ("TableName".to_string(), Value::String(table.to_string())),
            ("Key".to_string(), item_to_json(key)),
        ]);
        let decoded = self.send_target("GetItem", &payload, date)?;
        let Value::Object(fields) = decoded else {
            return Err(Error::BadResponse("GetItem response is not an object"));
        };
        match find_field(&fields, "Item") {
            None => Ok(None),
            Some(item) => Ok(Some(item_from_json(item)?)),
        }
    }

    /// Inserts or replaces an item, optionally guarded by `condition`.
    /// Returns `Err(Error::ConditionFailed(_))` when DynamoDB rejects the write
    /// with `ConditionalCheckFailedException`.
    pub fn put_item(
        &self,
        table: &str,
        item: &Item,
        condition: Option<&Condition>,
        date: &Date,
    ) -> Result<(), Error> {
        check_table(table)?;
        check_non_empty_map(item, "item")?;
        let mut fields = vec![
            ("TableName".to_string(), Value::String(table.to_string())),
            ("Item".to_string(), item_to_json(item)),
        ];
        push_condition(&mut fields, condition)?;
        self.send_target("PutItem", &Value::Object(fields), date)?;
        Ok(())
    }

    /// Deletes one item by primary key, optionally guarded by `condition`.
    /// Returns `Err(Error::ConditionFailed(_))` when the condition fails.
    pub fn delete_item(
        &self,
        table: &str,
        key: &Item,
        condition: Option<&Condition>,
        date: &Date,
    ) -> Result<(), Error> {
        check_table(table)?;
        check_non_empty_map(key, "key")?;
        let mut fields = vec![
            ("TableName".to_string(), Value::String(table.to_string())),
            ("Key".to_string(), item_to_json(key)),
        ];
        push_condition(&mut fields, condition)?;
        self.send_target("DeleteItem", &Value::Object(fields), date)?;
        Ok(())
    }

    /// Queries items matching `req.key_condition`.
    pub fn query(&self, req: &QueryRequest, date: &Date) -> Result<QueryResponse, Error> {
        check_table(&req.table)?;
        if req.key_condition.trim().is_empty() {
            return Err(Error::BadKey("key condition expression is empty"));
        }
        let mut fields = vec![
            ("TableName".to_string(), Value::String(req.table.clone())),
            ("KeyConditionExpression".to_string(), Value::String(req.key_condition.clone())),
        ];
        if let Some(filter) = &req.filter {
            if filter.trim().is_empty() {
                return Err(Error::BadKey("filter expression is empty"));
            }
            fields.push(("FilterExpression".to_string(), Value::String(filter.clone())));
        }
        if !req.names.is_empty() {
            fields.push((
                "ExpressionAttributeNames".to_string(),
                Value::Object(req.names.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect()),
            ));
        }
        if !req.values.is_empty() {
            fields.push(("ExpressionAttributeValues".to_string(), item_to_json(&req.values)));
        }
        if let Some(limit) = req.limit {
            fields.push(("Limit".to_string(), Value::Number(f64::from(limit))));
        }
        if let Some(start) = &req.exclusive_start_key {
            check_non_empty_map(start, "exclusive_start_key")?;
            fields.push(("ExclusiveStartKey".to_string(), item_to_json(start)));
        }

        let decoded = self.send_target("Query", &Value::Object(fields), date)?;
        let Value::Object(resp_fields) = decoded else {
            return Err(Error::BadResponse("Query response is not an object"));
        };
        let mut items = Vec::new();
        if let Some(Value::Array(raw_items)) = find_field(&resp_fields, "Items") {
            for raw in raw_items {
                items.push(item_from_json(raw)?);
            }
        } else {
            return Err(Error::BadResponse("Query response missing Items array"));
        }
        let count = match find_field(&resp_fields, "Count") {
            Some(Value::Number(n)) if *n >= 0.0 && n.is_finite() => *n as u64,
            None => items.len() as u64,
            _ => return Err(Error::BadResponse("Query response has invalid Count")),
        };
        let last_evaluated_key = match find_field(&resp_fields, "LastEvaluatedKey") {
            None => None,
            Some(v) => Some(item_from_json(v)?),
        };
        Ok(QueryResponse { items, count, last_evaluated_key })
    }
}

fn push_condition(fields: &mut Vec<(String, Value)>, condition: Option<&Condition>) -> Result<(), Error> {
    let Some(cond) = condition else {
        return Ok(());
    };
    if cond.expression.trim().is_empty() {
        return Err(Error::BadKey("condition expression is empty"));
    }
    fields.push(("ConditionExpression".to_string(), Value::String(cond.expression.clone())));
    if !cond.names.is_empty() {
        fields.push((
            "ExpressionAttributeNames".to_string(),
            Value::Object(cond.names.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect()),
        ));
    }
    if !cond.values.is_empty() {
        fields.push(("ExpressionAttributeValues".to_string(), item_to_json(&cond.values)));
    }
    Ok(())
}

fn check_table(table: &str) -> Result<(), Error> {
    if table.is_empty() {
        return Err(Error::BadTable("is empty"));
    }
    if table.len() > MAX_TABLE {
        return Err(Error::BadTable("exceeds 255 bytes"));
    }
    if !table.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-') {
        return Err(Error::BadTable("contains a disallowed character"));
    }
    Ok(())
}

fn check_non_empty_map(item: &Item, label: &'static str) -> Result<(), Error> {
    if item.is_empty() {
        return Err(Error::BadKey(label));
    }
    Ok(())
}

fn check_date(date: &Date) -> Result<(), Error> {
    if !date.is_valid() {
        return Err(Error::BadDate("not a valid calendar date and time"));
    }
    Ok(())
}

fn parse_error(response: &Response) -> Error {
    let cap = response.body.len().min(MAX_ERROR_BODY);
    let (mut code, mut message) = (String::new(), String::new());
    if let Ok(text) = std::str::from_utf8(&response.body[..cap])
        && let Ok(Value::Object(fields)) = json::decode(text)
    {
        if let Some(Value::String(raw_type)) = find_field(&fields, "__type") {
            code = match raw_type.rsplit_once('#') {
                Some((_, short)) => short.to_string(),
                None => raw_type.clone(),
            };
        }
        if let Some(Value::String(msg)) = find_field(&fields, "message").or_else(|| find_field(&fields, "Message")) {
            message = msg.clone();
        }
    }
    let err = ServerError { status: response.status, code, message };
    if err.code == CONDITION_FAILED_CODE {
        Error::ConditionFailed(err)
    } else {
        Error::Server(err)
    }
}
