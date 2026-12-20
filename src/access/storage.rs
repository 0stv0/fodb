use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Error, ErrorKind, Read, Write};
use std::str::from_utf8;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use crate::internal::protocol::{Value, ValueType};

const MAGIC: &[u8; 4]    = b"FODB";
const VERSION: u16       = 1;
const FILE_HEADER: usize = 8;
const ROW_HEADER: usize  = 12;

const FLAG_TOMBSTONE: u8  = 0b01;
#[allow(dead_code)]
const FLAG_COMPRESSED: u8 = 0b10;

pub static CACHE_LIMIT: OnceLock<usize> = OnceLock::new();

fn invalid(msg: &str) -> Error {
    Error::new(ErrorKind::InvalidData, msg)
}

fn utf8(b: &[u8]) -> Result<&str, Error> {
    from_utf8(b).map_err(|_| invalid("invalid utf-8"))
}

fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            let n = file.seek_read(&mut buf[done..], offset + done as u64)?;
            if n == 0 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "unexpected eof"));
            }
            done += n;
        }
        Ok(())
    }
}

fn write_all_at(file: &File, buf: &[u8], offset: u64) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.write_all_at(buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            let n = file.seek_write(&buf[done..], offset + done as u64)?;
            if n == 0 {
                return Err(Error::new(ErrorKind::WriteZero, "failed to write"));
            }
            done += n;
        }
        Ok(())
    }
}

type CacheKey = (String, String, ValueType);

struct ValueCache {
    limit: usize,
    size: usize,
    tick: u64,
    entries: HashMap<CacheKey, (Value, u64)>,
    order: BTreeMap<u64, CacheKey>
}

impl ValueCache {
    fn new(limit: usize) -> Self {
        Self { limit, size: 0, tick: 0, entries: HashMap::new(), order: BTreeMap::new() }
    }

    fn cost(key: &CacheKey, value: &Value) -> usize {
        let data = match value {
            Value::String(s) | Value::Json(s) => s.len(),
            Value::Int(_) => 4,
            Value::Long(_) | Value::Double(_) => 8
        };
        key.0.len() + key.1.len() + data + 64
    }

    fn get(self: &mut Self, key: &CacheKey) -> Option<Value> {
        self.tick += 1;
        let tick = self.tick;

        let (value, last_used) = self.entries.get_mut(key)?;
        if let Some(k) = self.order.remove(last_used) {
            self.order.insert(tick, k);
        }
        *last_used = tick;
        Some(value.clone())
    }

    fn insert(self: &mut Self, key: CacheKey, value: Value) {
        let cost = Self::cost(&key, &value);
        if cost > self.limit {
            return;
        }

        self.remove(&key);
        self.tick += 1;
        self.order.insert(self.tick, key.clone());
        self.entries.insert(key, (value, self.tick));
        self.size += cost;

        while self.size > self.limit {
            let Some((_, oldest)) = self.order.pop_first() else { break };
            if let Some((v, _)) = self.entries.remove(&oldest) {
                self.size -= Self::cost(&oldest, &v);
            }
        }
    }

    fn remove(self: &mut Self, key: &CacheKey) {
        if let Some((v, tick)) = self.entries.remove(key) {
            self.order.remove(&tick);
            self.size -= Self::cost(key, &v);
        }
    }
}

static VALUE_CACHE: LazyLock<Mutex<ValueCache>> = LazyLock::new(|| {
    let limit = *CACHE_LIMIT.get().unwrap_or(&(64 * 1024 * 1024));
    Mutex::new(ValueCache::new(limit))
});

pub struct Row<'a> {
    pub flags: u8,
    pub kind: ValueType,
    pub key: &'a str,
    pub value: &'a [u8]
}

impl<'a> Row<'a> {
    pub fn parse(buf: &'a [u8], offset: usize) -> Result<(Row<'a>, usize), Error> {
        let header = buf.get(offset..offset + ROW_HEADER).ok_or_else(|| invalid("truncated row header"))?;

        let crc     = u32::from_be_bytes(header[0..4].try_into().unwrap());
        let flags   = header[4];
        let kind    = ValueType::try_from(header[5]).map_err(|_| invalid("unknown value type"))?;
        let key_len = u16::from_be_bytes(header[6..8].try_into().unwrap()) as usize;
        let val_len = u32::from_be_bytes(header[8..12].try_into().unwrap()) as usize;

        let end  = offset + ROW_HEADER + key_len + val_len;
        let body = buf.get(offset + 4..end).ok_or_else(|| invalid("truncated row"))?;
        if crc32fast::hash(body) != crc {
            return Err(invalid("crc mismatch"));
        }

        let key_start = offset + ROW_HEADER;
        let key       = from_utf8(&buf[key_start..key_start + key_len])
            .map_err(|_| invalid("invalid utf-8 in key"))?;
        let value = &buf[key_start + key_len..end];

        Ok((Row { flags, kind, key, value }, end))
    }

    pub fn is_tombstone(self: &Self) -> bool {
        self.flags & FLAG_TOMBSTONE != 0
    }

    pub fn value(self: &Self) -> Result<Value, Error> {
        let v = self.value;
        Ok(match self.kind {
            ValueType::String => Value::String(utf8(v)?.to_owned()),
            ValueType::Int => Value::Int(i32::from_be_bytes(v.try_into().map_err(|_| invalid("bad int"))?)),
            ValueType::Long => Value::Long(i64::from_be_bytes(v.try_into().map_err(|_| invalid("bad long"))?)),
            ValueType::Double => Value::Double(f64::from_be_bytes(v.try_into().map_err(|_| invalid("bad double"))?)),
            ValueType::Json => Value::Json(utf8(v)?.to_owned())
        })
    }

    pub fn raw(value: &Value) -> Vec<u8> {
        match value {
            Value::String(s) | Value::Json(s) => s.as_bytes().to_vec(),
            Value::Int(v) => v.to_be_bytes().to_vec(),
            Value::Long(v) => v.to_be_bytes().to_vec(),
            Value::Double(v) => v.to_be_bytes().to_vec()
        }
    }

    pub fn encode(flags: u8, kind: ValueType, key: &str, value: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(ROW_HEADER + key.len() + value.len());
        out.extend_from_slice(&[0; 4]);
        out.push(flags);
        out.push(kind as u8);
        out.extend_from_slice(&(key.len() as u16).to_be_bytes());
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(value);

        let crc = crc32fast::hash(&out[4..]);
        out[0..4].copy_from_slice(&crc.to_be_bytes());
        out
    }
}

#[derive(Clone, Copy)]
struct Entry {
    offset: u64,
    len: u32
}

type Index = HashMap<(String, ValueType), Entry>;

pub struct DataSpace {
    name: String,
    file: File,
    index: RwLock<Index>,
    end: Mutex<u64>
}

static CACHED: LazyLock<Mutex<HashMap<String, Arc<DataSpace>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl DataSpace {
    pub fn get_by_name(name: &str) -> Result<Arc<DataSpace>, Error> {
        let mut cache = CACHED.lock().unwrap();
        if let Some(ds) = cache.get(name) {
            return Ok(Arc::clone(ds))
        }

        let ds = Arc::new(Self::open(name, &format!("dataspaces/{name}.fodb"))?);
        cache.insert(name.to_owned(), Arc::clone(&ds));
        Ok(ds)
    }

    fn open(name: &str, path: &str) -> Result<Self, Error> {
        let file         = OpenOptions::new().read(true).write(true).open(path)?;
        let (index, end) = Self::build_index(&file)?;

        if file.metadata()?.len() > end {
            file.set_len(end)?;
            file.sync_all()?;
        }

        Ok(Self { name: name.to_owned(), file, index: RwLock::new(index), end: Mutex::new(end) })
    }

    fn build_index(file: &File) -> Result<(Index, u64), Error> {
        let file_len = file.metadata()?.len();
        let mut r    = BufReader::new(file);

        let mut header = [0u8; FILE_HEADER];
        r.read_exact(&mut header).map_err(|_| invalid("not a dataspace file"))?;
        if &header[0..4] != MAGIC {
            return Err(invalid("not a dataspace file"));
        }
        if u16::from_be_bytes([header[4], header[5]]) != VERSION {
            return Err(invalid("unsupported dataspace version"));
        }

        let mut index  = HashMap::new();
        let mut offset = FILE_HEADER as u64;
        let mut row    = [0u8; ROW_HEADER];

        while offset + ROW_HEADER as u64 <= file_len {
            r.read_exact(&mut row)?;

            let flags    = row[4];
            let Ok(kind) = ValueType::try_from(row[5]) else { break };
            let key_len  = u16::from_be_bytes([row[6], row[7]]) as u64;
            let val_len  = u32::from_be_bytes([row[8], row[9], row[10], row[11]]) as u64;
            let len      = ROW_HEADER as u64 + key_len + val_len;

            if offset + len > file_len {
                break
            }
            let mut key = vec![0u8; key_len as usize];
            r.read_exact(&mut key)?;
            r.seek_relative(val_len as i64)?;

            let Ok(key) = String::from_utf8(key) else { break };
            let k       = (key, kind);
            if flags & FLAG_TOMBSTONE != 0 {
                index.remove(&k);
            } else {
                index.insert(k, Entry { offset, len: len as u32 });
            }
            offset += len;
        }

        Ok((index, offset))
    }

    pub fn get(self: &Self, key: &str, kind: ValueType) -> Result<Option<Value>, Error> {
        let index_key = (key.to_owned(), kind);
        let Some(entry) = self.index.read().unwrap().get(&index_key).copied() else {
            return Ok(None);
        };

        let cache_key = (self.name.clone(), key.to_owned(), kind);
        if let Some(value) = VALUE_CACHE.lock().unwrap().get(&cache_key) {
            return Ok(Some(value));
        }

        let mut buf = vec![0u8; entry.len as usize];
        read_exact_at(&self.file, &mut buf, entry.offset)?;
        let (row, _) = Row::parse(&buf, 0)?;
        let value    = row.value()?;

        let index = self.index.read().unwrap();
        if index.get(&index_key).map(|e| e.offset) == Some(entry.offset) {
            VALUE_CACHE.lock().unwrap().insert(cache_key, value.clone());
        }
        Ok(Some(value))
    }

    pub fn exists(self: &Self, key: &str, kind: ValueType) -> bool {
        self.index.read().unwrap().contains_key(&(key.to_owned(), kind))
    }

    pub fn set(self: &Self, key: &str, value: Value) -> Result<(), Error> {
        if key.len() > u16::MAX as usize {
            return Err(Error::new(ErrorKind::InvalidInput, "key too long"));
        }
        let raw = Row::raw(&value);
        if raw.len() > u32::MAX as usize {
            return Err(Error::new(ErrorKind::InvalidInput, "value too large"));
        }

        let kind = value.kind();
        let row  = Row::encode(0, kind, key, &raw);

        let mut end = self.end.lock().unwrap();
        write_all_at(&self.file, &row, *end)?;
        self.file.sync_data()?;

        let entry = Entry { offset: *end, len: row.len() as u32 };
        *end += row.len() as u64;

        let mut index = self.index.write().unwrap();
        index.insert((key.to_owned(), kind), entry);
        VALUE_CACHE.lock().unwrap().insert((self.name.clone(), key.to_owned(), kind), value);
        Ok(())
    }

    pub fn del(self: &Self, key: &str, kind: ValueType) -> Result<bool, Error> {
        let index_key = (key.to_owned(), kind);

        let mut end = self.end.lock().unwrap();
        if !self.index.read().unwrap().contains_key(&index_key) {
            return Ok(false);
        }

        let row = Row::encode(FLAG_TOMBSTONE, kind, key, &[]);
        write_all_at(&self.file, &row, *end)?;
        self.file.sync_data()?;
        *end += row.len() as u64;

        let mut index = self.index.write().unwrap();
        index.remove(&index_key);
        VALUE_CACHE.lock().unwrap().remove(&(self.name.clone(), key.to_owned(), kind));

        Ok(true)
    }

    pub fn create(name: &str) -> Result<(), Error> {
        fs::create_dir_all("dataspaces")?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(format!("dataspaces/{name}.fodb"))?;
        let mut header = [0u8; FILE_HEADER];
        header[0..4].copy_from_slice(MAGIC);
        header[4..6].copy_from_slice(&VERSION.to_be_bytes());
        file.write_all(&header)?;
        file.sync_all()
    }

    pub fn ensure(name: &str) -> Result<(), Error> {
        match Self::create(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e)
        }
    }
}