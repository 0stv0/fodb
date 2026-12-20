# FODB

A small key-value database written from scratch in Rust, with a custom binary TCP protocol.

Values are typed: a single key can hold one value per type (`String`, `Int`, `Long`, `Double`, `Json`) at the same time. Keys are grouped into **dataspaces** (similar to tables / namespaces).

## Features

- Custom binary protocol over TCP (length-prefixed frames, request ids)
- Typed values: `String`, `Int` (i32), `Long` (i64), `Double` (f64), `Json`
- Append-only storage files with CRC32 per record and crash recovery
- Lazy loading: only the key index lives in memory, values are read from disk on demand
- LRU value cache with a configurable byte limit
- Password authentication (connection is closed on bad credentials)
- Concurrent clients (Tokio), safe concurrent reads and writes per dataspace

## Running

```
cargo build --release
```

Run the binary from a directory containing `settings.json`:

```json
{
  "port": 7748,
  "access": ["admin:password"],
  "cache_limit": 67108864
}
```

| key | description |
|---|---|
| `port` | TCP port to listen on |
| `access` | list of `user:password` entries |
| `cache_limit` | value cache size in bytes |

Data is stored in `./dataspaces/<name>.fodb`. The default dataspace `kv0` is created on startup.

## Protocol

All integers are big-endian.

### Frame

```
u32 len | u8 kind | u32 id | payload
```

- `len` = 5 + payload length (max 16 MiB)
- `kind` = opcode in requests, status in responses
- `id` = chosen by the client, echoed back in the response

Payload types: `str` = `u16 len` + UTF-8 bytes, `value` = `u8 type` + data
(`Int` 4 B, `Long` / `Double` 8 B, `String` / `Json` = `u32 len` + UTF-8 bytes).

### Opcodes

| op | code | request payload | response |
|---|---|---|---|
| AUTH | `0x01` | `str user`, `str password` | `OK` / `UNAUTHORIZED` (then disconnect) |
| PING | `0x02` | – | `OK` + `"pong"` |
| GET | `0x03` | `str ds`, `str key`, `u8 type` | `OK` + `value` / `NOT_FOUND` |
| SET | `0x04` | `str ds`, `str key`, `value` | `OK` |
| DEL | `0x05` | `str ds`, `str key`, `u8 type` | `OK` / `NOT_FOUND` |
| EXISTS | `0x06` | `str ds`, `str key`, `u8 type` | `OK` + `u8` (0/1) |
| CREATE | `0x07` | `str ds` | `OK` / `ERR` |

An empty dataspace name (`""`) means `kv0` (except for `CREATE`).
Dataspace names: 1–64 characters, `a-z A-Z 0-9 _ -`.

### Status codes

| status | code | payload |
|---|---|---|
| OK | `0x00` | depends on opcode |
| ERR | `0x01` | UTF-8 error message |
| NOT_FOUND | `0x02` | empty = missing key, `"dataspace not found"` = missing dataspace |
| UNAUTHORIZED | `0x03` | empty |

### Value types

| type | code |
|---|---|
| String | `0x01` |
| Int | `0x02` |
| Double | `0x03` |
| Long | `0x04` |
| Json | `0x05` |

## Storage format

Each dataspace is one append-only file.

```
header:  "FODB" (4) | u16 version | u16 reserved
record:  u32 crc32 | u8 flags | u8 type | u16 key_len | u32 val_len | key | value
```

- `flags`: bit 0 = tombstone (delete), bit 1 = compressed (reserved)
- CRC32 covers everything after the CRC field
- On startup the file is scanned (values are skipped) to build the in-memory index; a truncated last record is cut off
- `SET` / `DEL` append a new record and `fsync`

## Limitations / roadmap

- [ ] Compaction (old record versions and tombstones are never removed yet)
- [ ] Configurable fsync policy
- [ ] LZ4 compression (format flag already reserved)
- [ ] Dedicated `ALREADY_EXISTS` status for `CREATE`
- [ ] TLS, hashed passwords
- All keys must fit in memory (values do not)