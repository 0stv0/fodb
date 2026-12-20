use std::io::Error;
use crate::access::storage::DataSpace;
use crate::internal::protocol::{Reader, Value};
use crate::packets::{read_dataspace, Response};

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    let ds    = read_dataspace(r)?;
    let key   = r.str()?;
    let value = Value::read(r)?;
    r.finish()?;
    
    DataSpace::get_by_name(ds)?.set(key, value)?;
    Ok(Response::ok())
}