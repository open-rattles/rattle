# cloud-db

Client for cloud document and key-value databases, starting with **Amazon DynamoDB** (`GetItem`, `PutItem`, `DeleteItem`, `Query`, and conditional writes).

Firestore and Cosmos DB are not implemented yet (see issue #1429).

- Reuses [`object-store`](../object-store/README.md) for AWS Signature Version 4 (`service = "dynamodb"`), [`json`](../json/README.md) for encoding and decoding, and [`client`](../client/README.md) for HTTP.
- Plain `http://` only (for local endpoints or private networks) until `client` supports caller-supplied TLS root certificates.
- The signing date is passed by the caller rather than read from the clock, and secrets never appear in `Debug` or error text.
- Conditional writes (`PutItem` / `DeleteItem` with a `Condition`) map DynamoDB's `ConditionalCheckFailedException` to `Error::ConditionFailed`.
