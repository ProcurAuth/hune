# Fuzz tests of Hune

This directory holds the fuzz targets of Hune. Section 16.16 of the specification describes them.
The `nightly` job runs them. Each target runs 10 minutes.

## Targets

| Target | Input | Property |
|---|---|---|
| `lexer` | SQL text | The tokens cover the text with no gap. `lex` and `lex_all` agree. |
| `lexer_pg` | SQL text | The same properties as `lexer`, with the lexer of the dialect `postgres` (7.20). The content range of a token is valid. The statement check of 7.25 does not panic. |
| `lexer_my` | SQL text | The same properties as `lexer_pg`, with the lexer of the dialect `mysql` (7.61) and the statement check of 7.65. The lexers of the two other dialects stay total on the same text. |
| `expand` | A byte format, see the header of `fuzz_targets/expand.rs` | No panic. A result obeys the size limit and the lexer. A free value stays in its literal (property P of 7.11 and 7.24). Bit 3 of the flags byte selects the dialect `postgres`. Bit 6 selects the dialect `mysql`, and it wins over bit 3. |
| `document_parse` | A document or a folder file | No panic. A valid result validates its own canonical bytes to the same bytes and the same etag. |
| `hcl_config` | A configuration file | No panic, with the real key table of Hune. The result is the same in two runs. |
| `grafana_import` | A Grafana dashboard file | No panic. The bytes of a document validate again to the same bytes and the same etag. |
| `frame_decode` | The text of an answer of ClickHouse (8.4) | No panic. A valid frame gives valid JSON with the right shape. |
| `mongo_bson_decode` | A mode byte, then BSON bytes, Extended JSON, or the text of a MongoDB query | No panic in the conversion of a BSON reply to the value model (8b.16), in the reader of Extended JSON and in the parser of the query profile (7.28). The conversion is the same in two runs and its documents go through the frame builder. |
| `kafka_wire_decode` | A mode byte, then an answer of one of the nine requests of 8c.5, record batches with the codecs, a Fetch answer, the messages of a SCRAM server, or primitive fields of the wire codec | No panic in any answer decoder (8c.5), in the record batch decoder with the decompressors (8c.6), in the SCRAM client (8c.4) or in the primitive reader. A reader gives the same result in two runs. The batch decoder gives no record below the fetch offset. |
| `mysql_wire_decode` | A mode byte, then a packet of the MySQL client protocol: the handshake, an OK, ERR or end packet, a column definition, the head of an answer, a prepare answer, a login reply, a text or binary row, or a stream of packets | No panic in the decoders of 8e.17. A decoder gives the same result in two runs. A length field never makes an allocation above the input or above the cap of the packet reader. |
| `annotation_frame` | The text of an answer of ClickHouse (8.4), as for `frame_decode` | No panic in `annotations_from_frame` (7.37). A fault names a row that exists. A result has one mark for each row, in the order of the time, and each mark obeys the limits and the character rules. The result is the same in two runs. |
| `kafka_query_parse` | A mode byte, then the text of a Kafka query, the bytes of a record value, or a query text with a record | No panic in the parser (7.39), the checks at save (7.47), the expansion (7.46), the compact JSON reader (7.16f) and the frame builder (7.41). A text that the save accepts has no fault of the document at run time. The text T1 and the compact text of a value read back to themselves. |
| `prom_answer_decode` | A header of 8 bytes (the reader, the status, the content type and the three caps, see the header of `fuzz_targets/prom_answer_decode.rs`), then the body of an answer of a Prometheus server | No panic in the decoder of an answer (8d.6), in the frames of 7.57 and in the marks of 7.58, or in the three checks of the probe (8d.11). A reader gives the same result in two runs. A frame obeys the caps of rows and bytes, and its memory follows the count of bytes. A frame gives valid JSON. |
| `promql_lex` | A flags byte, then the text of a PromQL query | No panic in the lexer (7.52), the name scan, the checks at save (7.59) and the expansion (7.55). The tokens cover the text. A text that the expansion accepts keeps the token kinds of the stored text (PP). A lexer error at save is `sql_invalid` at run time. |
| `redis_query_parse` | A mode byte, then the text of a Redis query, the reply of INFO with a section byte, or bytes for the number rule, the decode of a value and a slow log entry | No panic in the parser (7.81), the checks at save (7.89), the expansion (7.87), the reader of INFO (7.84) and the frame builders (7.88). A text that the save accepts has no fault of the document at run time. Each key of a plan matches the lists. The text T1 reads back to itself, and a number cell is valid JSON. |
| `redis_resp_decode` | A mode byte, then the bytes of RESP2 replies, or the bytes of a key and of the fields of a hash read | No panic in the decoder of replies with the caps of 8f.7. Reads of any size give the same replies and the same fault. An array has 4 levels at most and a bulk string stays within its cap. The encoder writes a request that reads back with the exact bytes of its key and its fields (R13). |
| `lookup_join` | One flag byte, the text of an answer of ClickHouse (8.4) for frame A, a line `---`, and the text of an answer for frame B | No panic in `extract_keys`, `join` and `without_b` (7.94 to 7.97). A fault names a row that exists. A result has the rows of A, the columns of A with the fields after the key column, and the cells of A as they were. Each field cell is the cell of the row of B with the same key, or null. The JSON is valid and the result is the same in two runs. |
| `alert_math` | A list of refs, a line end, then a Math text (23.16) | No panic and no loop. The result is a tree within the limits of 23.23, or one error with a column in the text or just after it. The evaluation of a tree on random refs ends, and its value has at most as many items as the largest ref (AL-F01 of 32.12). |

The crate `hune-fuzz` is its own workspace. It has its own `Cargo.lock`. It uses the Hune crates by path.
The target `hcl_config` includes the key table `crates/hune/src/config/keys.rs` with a `#[path]` attribute,
because the binary crate has no library.

## Prepare

1. Install the nightly toolchain: `rustup toolchain install nightly --profile minimal`.
2. Install the runner: `cargo +nightly install cargo-fuzz --locked`.

## Run

- Run all targets: `tests/ci/fuzz.sh [seconds]`. The default is 600 seconds for each target.
- Run some targets: `tests/ci/fuzz.sh 60 lexer lexer_pg expand`.
- Build only: `cd fuzz && cargo +nightly fuzz build`.

The script stops at the first failure with a non-zero code.

## Corpus

The directory `corpus/<target>/` holds the seeds. The script `seed_corpus.py` makes them from the fixtures
of `tests/`. Run it with `python3 -I fuzz/seed_corpus.py`.

A seed file has a name that starts with `seed-`. Git keeps only these files. The inputs that a run finds stay local.

## Crash

A crash input is in `artifacts/<target>/`. Do these steps:

1. Minimise the input: `cargo +nightly fuzz tmin <target> <file>`.
2. Copy the minimal input to `regression/<target>/`.
3. Fix the code. Then run `tests/ci/fuzz.sh 60 <target>`.

The script replays each file of `regression/<target>/` one time before each run.
A regression input must pass at all times.
