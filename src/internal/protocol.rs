use std::io::{Error, ErrorKind};
use std::str::from_utf8;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAX_FRAME: u32 = 16 * 1024 * 1024;
const HEADER: u32 = 1 + 4;

fn invalid(msg: &str) -> Error {
    Error::new(ErrorKind::InvalidData, msg)
}

fn utf8(b: &[u8]) -> Result<&str, Error> {
    from_utf8(b).map_err(|_| invalid("invalid utf-8"))
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Auth   = 0x01,
    Ping   = 0x02,
    Get    = 0x03,
    Set    = 0x04,
    Del    = 0x05,
    Exists = 0x06,
    Create = 0x07
}

#[repr(u8)]
#[derive(Debug, Clone, Copy)]
pub enum Status {
    Ok           = 0x00,
    Err          = 0x01,
    NotFound     = 0x02,
    Unauthorized = 0x03
}

pub struct Frame {
    pub kind: u8,
    pub id: u32,
    pub payload: Vec<u8>
}

impl TryFrom<u8> for Op {
    type Error = ();
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0x01 => Op::Auth,
            0x02 => Op::Ping,
            0x03 => Op::Get,
            0x04 => Op::Set,
            0x05 => Op::Del,
            0x06 => Op::Exists,
            0x07 => Op::Create,
            _ => return Err(())
        })
    }
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Option<Frame>, Error> {
    let len = match r.read_u32().await {
        Ok(n) => n,
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e)
    };

    if len < HEADER || len > MAX_FRAME {
        return Err(invalid("bad frame length"));
    }

    let kind = r.read_u8().await?;
    let id   = r.read_u32().await?;
    let mut payload = vec![0u8; (len - HEADER) as usize];
    r.read_exact(&mut payload).await?;

    Ok(Some(Frame { kind, id, payload }))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    kind: u8,
    id: u32,
    payload: &[u8]
) -> Result<(), Error> {
    if payload.len() > (MAX_FRAME - HEADER) as usize {
        return Err(invalid("payload too large"));
    }
    w.write_u32(HEADER + payload.len() as u32).await?;
    w.write_u8(kind).await?;
    w.write_u32(id).await?;
    w.write_all(payload).await?;
    w.flush().await
}

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }

    fn take(self: &mut Self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.buf.len() - self.pos {
            return Err(invalid("payload too short"));
        }
        let s     = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn u8(self: &mut Self) -> Result<u8, Error> { Ok(self.take(1)?[0] )}

    pub fn u16(self: &mut Self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub fn u32(self: &mut Self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn i32(self: &mut Self) -> Result<i32, Error> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn i64(self: &mut Self) -> Result<i64, Error> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn f64(self: &mut Self) -> Result<f64, Error> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn bytes(self: &mut Self) -> Result<&'a [u8], Error> {
        let n = self.u32()? as usize;
        self.take(n)
    }

    pub fn str(self: &mut Self) -> Result<&'a str, Error> {
        let n = self.u16()? as usize;
        utf8(self.take(n)?)
    }

    pub fn finish(self: &Self) -> Result<(), Error> {
        if self.pos != self.buf.len() {
            return Err(invalid("trailing bytes in payload"));
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Writer {
    buf: Vec<u8>
}

impl Writer {
    pub fn new() -> Self { Self::default() }

    pub fn u8(self: &mut Self, v: u8) -> &mut Self { self.buf.push(v); self }
    pub fn u16(self: &mut Self, v: u16) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn u32(self: &mut Self, v: u32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i32(self: &mut Self, v: i32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i64(self: &mut Self, v: i64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn f64(self: &mut Self, v: f64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }

    pub fn bytes(self: &mut Self, v: &[u8]) -> &mut Self {
        self.u32(v.len() as u32);
        self.buf.extend_from_slice(v);
        self
    }

    pub fn str(self: &mut Self, v: &str) -> Result<&mut Self, Error> {
        let len = u16::try_from(v.len())
            .map_err(|_| invalid("string too long"))?;
        self.u16(len);
        self.buf.extend_from_slice(v.as_bytes());
        Ok(self)
    }

    pub fn build(self: Self) -> Vec<u8> { self.buf }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueType {
    String = 0x01,
    Int    = 0x02,
    Double = 0x03,
    Long   = 0x04,
    Json   = 0x05
}

impl TryFrom<u8> for ValueType {
    type Error = ();
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0x01 => ValueType::String,
            0x02 => ValueType::Int,
            0x03 => ValueType::Double,
            0x04 => ValueType::Long,
            0x05 => ValueType::Json,
            _ => return Err(())
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Int(i32),
    Double(f64),
    Long(i64),
    Json(String)
}

impl Value {
    pub fn kind(self: &Self) -> ValueType {
        match self {
            Value::String(_) => ValueType::String,
            Value::Int(_) => ValueType::Int,
            Value::Double(_) => ValueType::Double,
            Value::Long(_) => ValueType::Long,
            Value::Json(_) => ValueType::Json,
        }
    }

    pub fn read(r: &mut Reader<'_>) -> Result<Self, Error> {
        let kind = ValueType::try_from(r.u8()?)
            .map_err(|_| invalid("unknown value type"))?;
        Ok(match kind {
            ValueType::String => Value::String(utf8(r.bytes()?)?.to_owned()),
            ValueType::Int => Value::Int(r.i32()?),
            ValueType::Double => Value::Double(r.f64()?),
            ValueType::Long => Value::Long(r.i64()?),
            ValueType::Json => Value::Json(utf8(r.bytes()?)?.to_owned())
        })
    }

    pub fn write(self: &Self, w: &mut Writer) {
        w.u8(self.kind() as u8);
        match self {
            Value::String(s) | Value::Json(s) => { w.bytes(s.as_bytes()); }
            Value::Int(v) => { w.i32(*v); }
            Value::Double(v) => { w.f64(*v); }
            Value::Long(v) => { w.i64(*v); }
        }
    }
}