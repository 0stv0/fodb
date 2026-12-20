use std::io::{Error};
use std::sync::Arc;
use tokio::io::{BufReader, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::block_in_place;
use crate::internal::protocol::{read_frame, Op, write_frame};
use crate::internal::settings::Settings;
use crate::packets::{dispatch, Session, Response};

pub struct Server {
    settings: Settings,
    listener: TcpListener
}

impl Server {
    pub async fn new(settings: Settings) -> Result<Self, Error> {
        let listener = TcpListener::bind(format!("0.0.0.0:{}", &settings.port)).await?;
        Ok(Self { settings, listener })
    }

    pub async fn start(self: Arc<Self>) -> Result<(), Error> {
        println!("FODB listening on :{}", self.settings.port);
        loop {
            let (socket, peer) = self.listener.accept().await?;
            let server = Arc::clone(&self);

            tokio::spawn(async move {
                println!("New connection: {peer}");

                if let Err(e) = server.handle_connection(socket, peer.to_string()).await {
                    eprintln!("Connection error with {peer}: {e}");
                }
            });
        }
    }

    async fn handle_connection(self: &Self, mut socket: TcpStream, peer: String) -> Result<(), Error> {
        let (r, w)      = socket.split();
        let mut r       = BufReader::new(r);
        let mut w       = BufWriter::new(w);
        let mut session = Session::default();

        while let Some(frame) = read_frame(&mut r).await? {
            let op = Op::try_from(frame.kind);
            let response = match op {
                Ok(op) => block_in_place(|| {
                    dispatch(&self.settings, &mut session, op, &frame.payload)
                }),
                Err(_) => Response::error("unknown op")
            };
            write_frame(&mut w, response.status as u8, frame.id, &response.payload).await?;

            if matches!(op, Ok(Op::Auth)) && !session.authed {
                println!("Bad credentials from {peer}, closing");
                break
            }
        }

        Ok(())
    }
}