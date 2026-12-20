mod auth;
mod ping;
mod get;
mod set;
mod del;
mod exists;
mod create;

use std::io::{Error, ErrorKind};
use crate::internal::protocol::{Op, Reader, Status, ValueType};
use crate::internal::settings::Settings;

pub const DEFAULT_DATASPACE: &str = "kv0";

#[derive(Default)]
pub struct Session {
    pub authed: bool
}

pub struct Response {
    pub status: Status,
    pub payload: Vec<u8>
}

impl Response {
    pub fn new(status: Status, payload: Vec<u8>) -> Self { Self { status, payload } }
    pub fn status(status: Status) -> Self { Self::new(status, Vec::new()) }
    pub fn ok() -> Self { Self::status(Status::Ok) }
    pub fn error(msg: &str) -> Self { Self::new(Status::Err, msg.as_bytes().to_vec()) }
}

fn invalid(msg: &str) -> Error {
    Error::new(ErrorKind::InvalidData, msg)
}

fn validate_name(name: &str) -> Result<(), Error> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok { Ok(()) } else { Err(invalid("invalid dataspace name")) }
}

fn read_dataspace<'a>(r: &mut Reader<'a>) -> Result<&'a str, Error> {
    let name = r.str()?;
    if name.is_empty() {
        return Ok(DEFAULT_DATASPACE);
    }
    validate_name(name)?;
    Ok(name)
}

fn read_type(r: &mut Reader) -> Result<ValueType, Error> {
    ValueType::try_from(r.u8()?).map_err(|_| invalid("unknown value type"))
}

pub fn dispatch(settings: &Settings, session: &mut Session, op: Op, payload: &[u8]) -> Response {
    if !session.authed && !matches!(op, Op::Auth | Op::Ping) {
        return Response::status(Status::Unauthorized)
    }

    let mut r  = Reader::new(payload);
    let result = match op {
        Op::Auth   => auth::handle(settings, session, &mut r),
        Op::Ping   => ping::handle(&mut r),
        Op::Get    => get::handle(&mut r),
        Op::Set    => set::handle(&mut r),
        Op::Del    => del::handle(&mut r),
        Op::Exists => exists::handle(&mut r),
        Op::Create => create::handle(&mut r)
    };

    match result {
        Ok(response) => response,
        Err(e) if e.kind() == ErrorKind::NotFound => Response::new(Status::NotFound, b"dataspace not found".to_vec()),
        Err(e) => Response::error(&e.to_string())
    }
}