use std::io::{Error, ErrorKind};
use crate::access::storage::DataSpace;
use crate::internal::protocol::{Reader};
use crate::packets::{ Response, validate_name};

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    let name = r.str()?;
    r.finish()?;
    validate_name(name)?;

    match DataSpace::create(name) {
        Ok(()) => Ok(Response::ok()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(Response::error("dataspace already exists")),
        Err(e) => Err(e)
    }
}