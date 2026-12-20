use std::io::Error;
use crate::access::storage::DataSpace;
use crate::internal::protocol::{Reader, Status};
use crate::packets::{read_dataspace, Response, read_type};

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    let ds   = read_dataspace(r)?;
    let key  = r.str()?;
    let kind = read_type(r)?;
    r.finish()?;

    let deleted = DataSpace::get_by_name(ds)?.del(key, kind)?;
    Ok(if deleted { Response::ok() } else { Response::status(Status::NotFound) })
}