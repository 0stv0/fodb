use std::io::Error;
use crate::access::storage::DataSpace;
use crate::internal::protocol::{Reader, Status, Writer};
use crate::packets::{read_dataspace, Response, read_type};

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    let ds   = read_dataspace(r)?;
    let key  = r.str()?;
    let kind = read_type(r)?;
    r.finish()?;

    Ok(match DataSpace::get_by_name(ds)?.get(key, kind)? {
        Some(value) => {
            let mut w = Writer::new();
            value.write(&mut w);
            Response::new(Status::Ok, w.build())
        }
        None => Response::status(Status::NotFound)
    })
}