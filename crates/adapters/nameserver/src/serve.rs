//! The sockets: questions over UDP and over TCP on the same port, each answered by `answer`.

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::NameServer;
use crate::answer::Transport;

/// TCP connections answered at once. One more is closed as it comes: a resolver falls back to another server.
const CONNECTIONS: usize = 256;

/// How long a TCP connection may take to send a whole question, or to take its answer, before it is closed.
const IDLE: Duration = Duration::from_secs(10);

/// The largest question taken over UDP. A larger datagram is cut there, and so cannot be read: FORMERR.
const DATAGRAM: usize = 4096;

/// A name server answering, until this is dropped.
#[derive(Debug)]
pub struct Serving {
    /// Where it answers, over UDP and TCP both.
    pub address: SocketAddr,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Serving {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl NameServer {
    /// Answers on `listen` over UDP and TCP, on the same port, until the `Serving` is dropped. Port 0 takes a
    /// port free for both.
    pub async fn serve(&self, listen: SocketAddr) -> io::Result<Serving> {
        let (udp, tcp) = bind(listen).await?;
        let address = udp.local_addr()?;
        let tasks =
            vec![tokio::spawn(datagrams(self.clone(), udp)), tokio::spawn(connections(self.clone(), tcp))];
        Ok(Serving { address, tasks })
    }
}

/// A UDP socket and a TCP listener on one port. For port 0 the kernel picks UDP's, and another program may
/// hold that port for TCP: then another is tried.
async fn bind(listen: SocketAddr) -> io::Result<(UdpSocket, TcpListener)> {
    let mut last = io::Error::other("no port was free for both UDP and TCP");
    for _ in 0..8 {
        let udp = UdpSocket::bind(listen).await?;
        match TcpListener::bind(udp.local_addr()?).await {
            Ok(tcp) => return Ok((udp, tcp)),
            Err(error) if listen.port() == 0 => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

async fn datagrams(server: NameServer, socket: UdpSocket) {
    let mut buffer = vec![0_u8; DATAGRAM];
    loop {
        // An error here is one datagram's (a resolver gone before its answer): the next is read as ever.
        let Ok((length, from)) = socket.recv_from(&mut buffer).await else { continue };
        let Some(reply) = buffer.get(..length).and_then(|request| server.answer(request, Transport::Udp))
        else {
            continue;
        };
        // An answer that cannot be sent is lost as UDP loses any: the resolver asks again.
        if let Err(error) = socket.send_to(&reply, from).await {
            eprintln!("name server: could not answer {from}: {error}");
        }
    }
}

async fn connections(server: NameServer, listener: TcpListener) {
    let permits = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(error) => {
                // Out of file descriptors, most likely: let some connections close before taking more.
                eprintln!("name server: could not take a connection: {error}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else { continue };
        let server = server.clone();
        tokio::spawn(async move {
            converse(&server, stream).await;
            drop(permit);
        });
    }
}

/// Questions and answers on one connection, each framed by its length (RFC 1035, 4.2.2), until the resolver
/// closes it, goes quiet, or sends something that gets no answer.
async fn converse(server: &NameServer, mut stream: TcpStream) {
    loop {
        let mut length = [0_u8; 2];
        if !matches!(timeout(IDLE, stream.read_exact(&mut length)).await, Ok(Ok(_))) {
            return;
        }
        let mut request = vec![0_u8; usize::from(u16::from_be_bytes(length))];
        if !matches!(timeout(IDLE, stream.read_exact(&mut request)).await, Ok(Ok(_))) {
            return;
        }
        let Some(reply) = server.answer(&request, Transport::Tcp) else { return };
        let Ok(size) = u16::try_from(reply.len()) else { return };
        let framed = [size.to_be_bytes().as_slice(), &reply].concat();
        if !matches!(timeout(IDLE, stream.write_all(&framed)).await, Ok(Ok(()))) {
            return;
        }
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
