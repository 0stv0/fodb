use std::io::Error;
use crate::access::storage::DataSpace;
use crate::internal::protocol::{Reader, Status};
use crate::packets::{read_dataspace, Response, read_type};

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    let ds   = read_dataspace(r)?;
    let key  = r.str()?;
    let kind = read_type(r)?;
    r.finish()?;

    let exists = DataSpace::get_by_name(ds)?.exists(key, kind);
    Ok(Response::new(Status::Ok, vec![exists as u8]))
}