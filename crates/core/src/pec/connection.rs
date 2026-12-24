//! The connection to an IMAP server: TLS from the first byte, with the
//! certificate checked by the rules and the roots of the system, and no wait
//! without an end.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use rustls_platform_verifier::BuilderVerifierExt;

use super::PecError;

/// How long to wait for a server, and how much to take from it.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// To have a connection, TLS included.
    pub connect: Duration,
    /// For each reading.
    pub read: Duration,
    /// Largest message that is downloaded, in bytes.
    pub message: u64,
    /// For a whole message, however steadily it arrives.
    pub message_time: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            connect: Duration::from_secs(20),
            read: Duration::from_secs(60),
            message: 100 * 1024 * 1024,
            message_time: Duration::from_secs(10 * 60),
        }
    }
}

/// A flow of bytes that fails when it takes too long.
pub(super) trait Stream: Read + Write {
    /// When what is read and written from now on must have ended.
    fn set_deadline(&mut self, deadline: Instant);
}

/// A TCP connection. The deadline is of the whole operation, however little at
/// a time the server sends.
pub(super) struct Socket {
    tcp: TcpStream,
    deadline: Instant,
}

impl Socket {
    fn left(&self) -> io::Result<Duration> {
        left_until(self.deadline)
    }
}

impl Read for Socket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(self.left()?))?;
        self.tcp.read(buffer)
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.tcp.set_write_timeout(Some(self.left()?))?;
        self.tcp.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

impl Stream for Socket {
    fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = deadline;
    }
}

pub(super) type TlsStream = StreamOwned<ClientConnection, Socket>;

impl Stream for TlsStream {
    fn set_deadline(&mut self, deadline: Instant) {
        self.sock.set_deadline(deadline);
    }
}

/// Connects to a server with TLS, checking its certificate.
pub(super) fn open_tls(host: &str, port: u16, limits: &Limits) -> Result<TlsStream, PecError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| PecError::Connection)?
        // Fails if the system has no roots.
        .with_platform_verifier()
        .map_err(|_| PecError::Certificate)?
        .with_no_client_auth();
    tls(open_tcp(host, port, limits)?, host, config)
}

/// Connects to a server. What is sent here can be read on the way: apart from
/// the tests, only [`open_tls`] may use it.
pub(super) fn open_tcp(host: &str, port: u16, limits: &Limits) -> Result<Socket, PecError> {
    let deadline = Instant::now() + limits.connect;
    let addresses = resolve(host, port, deadline)?;
    for (position, address) in addresses.iter().enumerate() {
        // One that does not answer leaves time for the others.
        let others = (addresses.len() - position) as u32;
        let Ok(left) = left_until(deadline) else {
            break;
        };
        if let Ok(tcp) = TcpStream::connect_timeout(address, left / others) {
            // Only a matter of speed.
            let _ = tcp.set_nodelay(true);
            return Ok(Socket { tcp, deadline });
        }
    }
    Err(PecError::Connection)
}

/// The addresses of a server. The system gives no way to limit the wait, so the
/// thread that asks is left behind when it takes too long.
fn resolve(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, PecError> {
    let (sender, receiver) = mpsc::channel();
    let host = host.to_owned();
    thread::Builder::new()
        .spawn(move || {
            let addresses = (host.as_str(), port).to_socket_addrs();
            let _ = sender.send(addresses.map(Vec::from_iter));
        })
        .map_err(|_| PecError::Connection)?;
    let left = left_until(deadline).map_err(|_| PecError::Connection)?;
    match receiver.recv_timeout(left) {
        Ok(Ok(addresses)) => Ok(addresses),
        _ => Err(PecError::Connection),
    }
}

fn left_until(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    // Zero would mean without a limit.
    if left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    Ok(left)
}

/// Agrees on TLS over a connection, within the deadline that it has.
fn tls(mut socket: Socket, host: &str, config: ClientConfig) -> Result<TlsStream, PecError> {
    let name = ServerName::try_from(host.to_owned()).map_err(|_| PecError::Connection)?;
    let mut connection =
        ClientConnection::new(Arc::new(config), name).map_err(|_| PecError::Connection)?;
    while connection.is_handshaking() {
        match connection.complete_io(&mut socket) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(tls_error(&error)),
        }
    }
    Ok(StreamOwned::new(connection, socket))
}

fn tls_error(error: &io::Error) -> PecError {
    let error = error.get_ref().and_then(|error| error.downcast_ref());
    match error {
        Some(
            rustls::Error::InvalidCertificate(_)
            | rustls::Error::NoCertificatesPresented
            | rustls::Error::UnsupportedNameType
            // From the verifier of the system.
            | rustls::Error::Other(_),
        ) => PecError::Certificate,
        _ => PecError::Connection,
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use rustls::pki_types::PrivateKeyDer;
    use rustls::{RootCertStore, ServerConfig, ServerConnection};

    use super::*;

    /// A server with a certificate for `localhost`, and what trusts only that.
    /// It answers a line to the first that it receives.
    fn server() -> (u16, ClientConfig) {
        let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let certificate = certified.cert.der().clone();
        let key = PrivateKeyDer::try_from(certified.signing_key.serialize_der()).unwrap();
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = ServerConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key)
            .unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let connection = ServerConnection::new(Arc::new(config)).unwrap();
            let mut stream = StreamOwned::new(connection, tcp);
            let mut line = [0; 6];
            if stream.read_exact(&mut line).is_ok() {
                assert_eq!(&line, b"ciao\r\n");
                stream.write_all(b"eccomi\r\n").unwrap();
                stream.flush().unwrap();
            }
        });
        let mut roots = RootCertStore::empty();
        roots.add(certificate).unwrap();
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        (port, config)
    }

    #[test]
    fn a_trusted_server_is_talked_to() {
        let (port, config) = server();
        let socket = open_tcp("127.0.0.1", port, &Limits::default()).unwrap();
        let mut stream = tls(socket, "localhost", config).unwrap();
        stream.write_all(b"ciao\r\n").unwrap();
        stream.flush().unwrap();
        let mut answer = [0; 8];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"eccomi\r\n");
    }

    #[test]
    fn a_certificate_for_another_name_is_refused() {
        let (port, config) = server();
        let socket = open_tcp("127.0.0.1", port, &Limits::default()).unwrap();
        let error = tls(socket, "imap.example.test", config).err();
        assert!(matches!(error, Some(PecError::Certificate)), "{error:?}");
    }

    #[test]
    fn a_server_that_does_not_agree_on_tls_is_left_in_time() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let limits = Limits {
            connect: Duration::from_millis(300),
            ..Limits::default()
        };
        let start = Instant::now();
        // The system accepts the connection, and nobody answers.
        let error = open_tls("127.0.0.1", port, &limits).err();
        assert!(matches!(error, Some(PecError::Connection)), "{error:?}");
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn the_limits() {
        let limits = Limits::default();
        assert_eq!(limits.connect.as_secs(), 20);
        assert_eq!(limits.read.as_secs(), 60);
        assert_eq!(limits.message, 104_857_600);
        assert_eq!(limits.message_time.as_secs(), 600);
    }
}
