use std::io::Error;
use crate::internal::protocol::{Reader, Status};
use crate::internal::settings::Settings;
use crate::packets::{Response, Session};

pub fn handle(settings: &Settings, session: &mut Session, r: &mut Reader) -> Result<Response, Error> {
    let user = r.str()?;
    let pass = r.str()?;
    r.finish()?;
    
    session.authed = settings.access.contains(&format!("{user}:{pass}"));
    Ok(if session.authed { Response::ok() } else { Response::status(Status::Unauthorized) })
}