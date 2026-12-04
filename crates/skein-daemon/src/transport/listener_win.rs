//! The Windows half of the socket server: an owner-only named pipe
//! (`skein_pipe::create_server`) with always one instance listening.

use std::io;

use skein_proto::wire::Endpoint;
use tokio::net::windows::named_pipe::NamedPipeServer;

use super::listener::wrong_endpoint;

pub(super) struct Bound {
    name: String,
    /// The instance waiting for the next client.
    next: NamedPipeServer,
}

impl Bound {
    pub(super) fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        let Endpoint::Pipe(name) = endpoint else {
            return Err(wrong_endpoint(endpoint));
        };
        let next = skein_pipe::create_server(name, true).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("cannot create the first pipe instance {name}; another skeind may already own it: {e}"),
            )
        })?;
        Ok(Self {
            name: name.clone(),
            next,
        })
    }

    /// Stops listening: the waiting instance is dropped.
    pub(super) fn close(self) {
        drop(self.next);
    }

    /// Waits for a client, then makes the next instance before handing the
    /// connected one off, so a pipe is always listening.
    pub(super) async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        self.next.connect().await?;
        let fresh = skein_pipe::create_server(&self.name, false)?;
        Ok(std::mem::replace(&mut self.next, fresh))
    }
}
