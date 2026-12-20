use std::io::Error;
use crate::internal::protocol::{Reader, Status};
use crate::packets::Response;

pub fn handle(r: &mut Reader) -> Result<Response, Error> {
    r.finish()?;
    Ok(Response::new(Status::Ok, b"pong".to_vec()))
}