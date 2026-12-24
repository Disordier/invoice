//! An IMAP client that can only read. The commands it can send are `LOGIN`,
//! `EXAMINE`, `UID SEARCH`, `UID FETCH` of what does not mark a message as read,
//! and `LOGOUT`: there is no way to send any other.
//!
//! The server is not trusted: each command has a limit on how long it can take
//! and on how much the server can answer. Nothing of what it says ends up in an
//! error.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::ops::Range;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};
use zeroize::{Zeroize, Zeroizing};

use super::connection::{Limits, Stream};
use super::response::{Response, Status, announced, parse};
use super::{Halt, Password, PecError, sdi};

/// The most that a server can answer to a command, messages apart.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;
/// The most that it can say around a message.
const AROUND_MESSAGE: u64 = 1024 * 1024;
/// A command can take a few times the limit of a reading, plus that limit for
/// each of these pieces received.
const PIECE: u64 = 64 * 1024;
const READS: u32 = 5;
/// How much is kept of the end of what was received.
const TAIL: usize = 4096;
/// How often, while waiting, it is asked whether to stop.
const SLICE: Duration = Duration::from_secs(1);

/// An open folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Folder {
    pub messages: u32,
    pub uid_validity: u32,
}

/// What is known of a message before downloading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Head {
    pub size: u64,
    /// Whether it is a PEC envelope.
    pub envelope: bool,
}

/// What came of asking for a message.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Body {
    Message(Vec<u8>),
    /// The server has said that all is well, without giving it: it is no longer
    /// there, or the server is wrong.
    Missing,
    /// The server has said no.
    Refused,
    /// The server has answered in a way that does not let the message be read,
    /// or it is too large.
    Unreadable,
}

/// Why there is no answer to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The connection has fallen, or the server has not answered in time.
    Lost,
    /// The server says more than it should.
    TooMuch,
    /// It was asked to stop.
    Stopped,
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Halt {
        match failure {
            Failure::Lost => PecError::Connection.into(),
            Failure::TooMuch => PecError::Protocol.into(),
            Failure::Stopped => Halt::Stopped,
        }
    }
}

/// How a command ended.
struct Ending {
    status: Status,
    /// The refusal is only for now.
    temporary: bool,
    /// Something in the answer could not be understood.
    garbled: bool,
}

/// A part of a command.
enum Part<'a> {
    Text(Zeroizing<String>),
    /// Sent as it is, once the server says to go on.
    Literal(&'a [u8]),
}

impl From<&str> for Part<'_> {
    fn from(text: &str) -> Self {
        Part::Text(Zeroizing::new(text.to_owned()))
    }
}

pub(super) struct Client<'a, S> {
    stream: S,
    limits: Limits,
    /// Asked also while waiting for the server.
    stop: &'a dyn Fn() -> bool,
    /// Whether another command can be sent: not after an answer that was not
    /// read to its end, or not understood.
    usable: bool,
    /// What was received; up to `read` it has been dealt with.
    received: Vec<u8>,
    read: usize,
    /// The number of the last command.
    command: u32,
    /// When it was sent and how much has arrived since.
    since: Instant,
    arrived: u64,
    /// The end of what has arrived since.
    tail: Vec<u8>,
}

impl<'a, S: Stream> Client<'a, S> {
    /// Waits for the greeting of the server and logs in.
    pub(super) fn log_in(
        stream: S,
        limits: Limits,
        user: &str,
        password: &Password,
        stop: &'a dyn Fn() -> bool,
    ) -> Result<Client<'a, S>, Halt> {
        let mut client = Client {
            stream,
            limits,
            stop,
            usable: true,
            received: Vec::new(),
            read: 0,
            command: 0,
            since: Instant::now(),
            arrived: 0,
            tail: Vec::new(),
        };
        let greeting = client.response(MAX_ANSWER)?;
        match parse(&client.received[greeting]) {
            Some(Response::Status { status, .. }) => match status {
                Status::Ok => {}
                Status::Bye => return Err(PecError::Unavailable.into()),
                _ => return Err(PecError::Protocol.into()),
            },
            _ => return Err(PecError::Protocol.into()),
        }
        let user = argument(user).ok_or(PecError::Login)?;
        let password = argument(password.expose()).ok_or(PecError::Login)?;
        let command = ["LOGIN ".into(), user, " ".into(), password];
        let mut bye = false;
        let ending = client.run(&command, MAX_ANSWER, &mut |response| {
            if let Response::Status { status, .. } = response {
                bye |= status == Status::Bye;
            }
        });
        match ending {
            // It has closed without judging the password.
            Err(Failure::Lost) if bye => Err(PecError::Unavailable.into()),
            Err(failure) => Err(failure.into()),
            Ok(ending) => match ending.status {
                Status::Ok => Ok(client),
                Status::No if ending.temporary => Err(PecError::Unavailable.into()),
                Status::No => Err(PecError::Login.into()),
                _ => Err(PecError::Protocol.into()),
            },
        }
    }

    /// Opens a folder for reading only.
    pub(super) fn examine(&mut self, folder: &str) -> Result<Folder, Halt> {
        let folder = encoded_folder(folder);
        let command = [
            "EXAMINE ".into(),
            argument(&folder).ok_or(PecError::Folder)?,
        ];
        let (mut messages, mut uid_validity) = (None, None);
        let ending = self.run(&command, MAX_ANSWER, &mut |response| match response {
            Response::Exists(count) => messages = Some(count),
            Response::Status {
                uid_validity: Some(value),
                ..
            } => uid_validity = Some(value),
            _ => {}
        })?;
        match ending.status {
            Status::Ok => {}
            Status::No if ending.temporary => return Err(PecError::Unavailable.into()),
            Status::No => return Err(PecError::Folder.into()),
            _ => return Err(PecError::Protocol.into()),
        }
        match (messages, uid_validity) {
            (Some(messages), Some(uid_validity)) => Ok(Folder {
                messages,
                uid_validity,
            }),
            _ => Err(PecError::Protocol.into()),
        }
    }

    /// Whether another command can be sent.
    pub(super) fn is_usable(&self) -> bool {
        self.usable
    }

    /// The UIDs greater than `last`, in ascending order.
    pub(super) fn uids_after(&mut self, last: u32) -> Result<Vec<u32>, Halt> {
        let Some(first) = last.checked_add(1) else {
            return Ok(Vec::new());
        };
        let command = format!("UID SEARCH UID {first}:*");
        let mut uids = Vec::new();
        let ending = self.run(&[command.as_str().into()], MAX_ANSWER, &mut |response| {
            if let Response::Search(found) = response {
                uids.extend(found);
            }
        })?;
        if !ending.is_complete() {
            return Err(PecError::Protocol.into());
        }
        // `n:*` always holds the last message, also when it comes before `n`.
        uids.retain(|&uid| uid >= first);
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Looks at some messages without downloading them; those of which the server
    /// says nothing are missing. `None` if it refuses, or does not answer in full
    /// and clearly: one of the messages may be the cause.
    pub(super) fn heads(&mut self, uids: &[u32]) -> Result<Option<BTreeMap<u32, Head>>, Halt> {
        let set: Vec<String> = uids.iter().map(u32::to_string).collect();
        let command = format!(
            "UID FETCH {} (UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS ({})])",
            set.join(","),
            sdi::ENVELOPE_HEADER
        );
        let mut found: BTreeMap<u32, (Option<u64>, Option<bool>)> = BTreeMap::new();
        let ending = self.run(&[command.as_str().into()], MAX_ANSWER, &mut |response| {
            if let Response::Fetch(fetch) = response
                && let Some(uid) = fetch.uid
                && uids.contains(&uid)
            {
                // The server can tell of a message in more than one response.
                let head = found.entry(uid).or_default();
                head.0 = fetch.size.or(head.0);
                let envelope = fetch.header.map(|header| sdi::is_envelope(&header));
                head.1 = envelope.or(head.1);
            }
        });
        match ending {
            Err(Failure::Lost) if self.has_ended() => return Ok(None),
            Err(Failure::TooMuch) => return Ok(None),
            Err(failure) => return Err(failure.into()),
            Ok(ending) if !ending.is_complete() => return Ok(None),
            Ok(_) => {}
        }
        let heads = found.into_iter().map(|(uid, (size, envelope))| {
            let head = Head {
                size: size?,
                envelope: envelope?,
            };
            Some((uid, head))
        });
        Ok(heads.collect())
    }

    /// Downloads a message, leaving it as it is on the server.
    pub(super) fn body(&mut self, uid: u32) -> Result<Body, Halt> {
        let command = format!("UID FETCH {uid} (UID BODY.PEEK[])");
        let most = self.limits.message.saturating_add(AROUND_MESSAGE);
        let mut body = None;
        let ending = self.run(&[command.as_str().into()], most, &mut |response| {
            if let Response::Fetch(fetch) = response
                && fetch.uid == Some(uid)
                && let Some(bytes) = fetch.body
            {
                body = Some(bytes.into_owned());
            }
        });
        match ending {
            // The wait was for the rest of a literal shorter than announced.
            Err(Failure::Lost) if self.has_ended() => Ok(Body::Unreadable),
            Err(Failure::TooMuch) => Ok(Body::Unreadable),
            Err(failure) => Err(failure.into()),
            Ok(ending) if ending.status != Status::Ok => Ok(Body::Refused),
            Ok(ending) => Ok(match body {
                Some(message) => Body::Message(message),
                None if ending.garbled => Body::Unreadable,
                None => Body::Missing,
            }),
        }
    }

    /// Takes leave of the server, without waiting for long.
    pub(super) fn log_out(mut self) {
        if !self.usable {
            return;
        }
        self.limits.read = self.limits.read.min(Duration::from_secs(5));
        // It may be because of it that the download ends.
        self.stop = &|| false;
        let _ = self.run(&["LOGOUT".into()], AROUND_MESSAGE, &mut |_| {});
    }

    /// Sends a command, shows every response about it to `on` and returns how it
    /// ended. The server can answer with `most` bytes.
    fn run(
        &mut self,
        command: &[Part],
        most: u64,
        on: &mut dyn FnMut(Response),
    ) -> Result<Ending, Failure> {
        let ending = self.exchange(command, most, on);
        // What was not understood may be the rest of a literal longer than
        // announced.
        self.usable = matches!(&ending, Ok(ending) if !ending.garbled);
        ending
    }

    fn exchange(
        &mut self,
        command: &[Part],
        most: u64,
        on: &mut dyn FnMut(Response),
    ) -> Result<Ending, Failure> {
        self.command += 1;
        self.since = Instant::now();
        self.arrived = 0;
        self.tail.clear();
        let mut garbled = false;

        let tag = self.tag();
        let texts = command.iter().map(|part| match part {
            Part::Text(text) => text.len(),
            Part::Literal(_) => 0,
        });
        // With a space, and a line end or the length of a literal. The password
        // can be in it, and growing would leave copies of it behind.
        let length = tag.len() + texts.sum::<usize>() + 32;
        let mut line = Zeroizing::new(String::with_capacity(length));
        let capacity = line.capacity();
        line.push_str(&tag);
        line.push(' ');
        for part in command {
            match part {
                Part::Text(text) => line.push_str(text),
                Part::Literal(bytes) => {
                    line.push_str(&format!("{{{}}}\r\n", bytes.len()));
                    self.send(line.as_bytes())?;
                    line.zeroize();
                    if let Some(ending) = self.wait(most, true, &mut garbled, on)? {
                        return Ok(ending);
                    }
                    self.send(bytes)?;
                }
            }
        }
        line.push_str("\r\n");
        debug_assert!(line.capacity() == capacity);
        self.send(line.as_bytes())?;
        line.zeroize();
        loop {
            if let Some(ending) = self.wait(most, false, &mut garbled, on)? {
                return Ok(ending);
            }
        }
    }

    /// Reads responses until the end of the command or, if `literal`, until the
    /// server says to go on, which gives `None`.
    fn wait(
        &mut self,
        most: u64,
        literal: bool,
        garbled: &mut bool,
        on: &mut dyn FnMut(Response),
    ) -> Result<Option<Ending>, Failure> {
        let own = self.tag();
        loop {
            let response = self.response(most)?;
            match parse(&self.received[response]) {
                Some(Response::Continue) if literal => return Ok(None),
                Some(Response::Done { tag, status, code }) if tag == own.as_bytes() => {
                    return Ok(Some(Ending {
                        status,
                        temporary: code.is_some_and(is_temporary),
                        garbled: *garbled,
                    }));
                }
                None | Some(Response::Continue | Response::Done { .. }) => *garbled = true,
                Some(response) => on(response),
            }
        }
    }

    fn tag(&self) -> String {
        format!("A{:04}", self.command)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.stream.set_deadline(Instant::now() + self.limits.read);
        let sent = self.stream.write_all(bytes);
        sent.and_then(|()| self.stream.flush())
            .map_err(|_| Failure::Lost)
    }

    /// Reads a response with its literals, and returns where it is in
    /// `received`. A literal that goes past `most`, counted from the start of the
    /// command, is not read.
    fn response(&mut self, most: u64) -> Result<Range<usize>, Failure> {
        if self.read == self.received.len() {
            // Gives back the memory of a message.
            self.received = Vec::new();
            self.read = 0;
        } else if self.read as u64 > PIECE {
            self.received.drain(..self.read);
            self.read = 0;
        }
        let start = self.read;
        // Where the line being read starts, and up to where it has no end.
        let (mut line, mut seen) = (start, start);
        loop {
            let Some(end) = self.received[seen..].iter().position(|&b| b == b'\n') else {
                seen = self.received.len();
                self.receive(most)?;
                continue;
            };
            let end = seen + end + 1;
            let Some(length) = announced(&self.received[line..end]) else {
                self.read = end;
                return Ok(start..end);
            };
            let here = (self.received.len() - end) as u64;
            if length.saturating_sub(here) > most.saturating_sub(self.arrived) {
                return Err(Failure::TooMuch);
            }
            // It fits in `most`, and so in the memory.
            line = end + length as usize;
            seen = line;
            while self.received.len() < line {
                self.receive(most)?;
            }
        }
    }

    /// Waits for the server to send something.
    fn receive(&mut self, most: u64) -> Result<(), Failure> {
        if self.arrived >= most {
            return Err(Failure::TooMuch);
        }
        let read = self.limits.read;
        let pieces = u32::try_from(self.arrived / PIECE).unwrap_or(u32::MAX);
        let whole = read
            .saturating_mul(pieces.saturating_add(READS))
            .min(self.limits.message_time);
        let end = (Instant::now() + read).min(self.since + whole);
        let mut buffer = [0; 16 * 1024];
        let count = loop {
            if (self.stop)() {
                return Err(Failure::Stopped);
            }
            self.stream.set_deadline(end.min(Instant::now() + SLICE));
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(Failure::Lost),
                Ok(count) => break count,
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted => {}
                    // The first on Unix, the second on Windows.
                    ErrorKind::WouldBlock | ErrorKind::TimedOut if Instant::now() < end => {}
                    _ => return Err(Failure::Lost),
                },
            }
        };
        let bytes = &buffer[..count];
        self.arrived += count as u64;
        self.received.extend(bytes);
        self.tail.extend(bytes);
        let excess = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..excess);
        Ok(())
    }

    /// Whether the last line received ends the command, even if it was taken for
    /// a part of something else.
    fn has_ended(&self) -> bool {
        let Some(text) = self.tail.strip_suffix(b"\r\n") else {
            return false;
        };
        let start = text
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |at| at + 1);
        text[start..].starts_with(format!("{} ", self.tag()).as_bytes())
    }
}

impl Ending {
    /// Whether the server has done what it was asked and it was understood.
    fn is_complete(&self) -> bool {
        self.status == Status::Ok && !self.garbled
    }
}

/// Whether a response code (RFC 3501 and 5530) says that the same request may be
/// granted later.
fn is_temporary(code: &[u8]) -> bool {
    ["UNAVAILABLE", "ALERT", "INUSE", "LIMIT", "SERVERBUG"]
        .iter()
        .any(|known| code.eq_ignore_ascii_case(known.as_bytes()))
}

/// A string as the argument of a command. `None` if IMAP has no way to say it.
fn argument(text: &str) -> Option<Part<'_>> {
    if text.contains('\0') {
        return None;
    }
    let plain = |byte: u8| matches!(byte, b' '..=b'~') && !matches!(byte, b'"' | b'\\');
    Some(if text.bytes().all(plain) {
        let mut quoted = Zeroizing::new(String::with_capacity(text.len() + 2));
        quoted.push('"');
        quoted.push_str(text);
        quoted.push('"');
        Part::Text(quoted)
    } else {
        Part::Literal(text.as_bytes())
    })
}

/// The name of a folder in the modified UTF-7 of RFC 3501, 5.1.3.
fn encoded_folder(name: &str) -> String {
    let encoder = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);
    let mut encoded = String::new();
    let mut other = Vec::new();
    let flush = |other: &mut Vec<u8>, encoded: &mut String| {
        if !other.is_empty() {
            encoded.push('&');
            encoder.encode_string(&other, encoded);
            encoded.push('-');
            other.clear();
        }
    };
    for c in name.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut other, &mut encoded);
            encoded.push(c);
            if c == '&' {
                encoded.push('-');
            }
        } else {
            let mut units = [0; 2];
            for unit in c.encode_utf16(&mut units) {
                other.extend(unit.to_be_bytes());
            }
        }
    }
    flush(&mut other, &mut encoded);
    encoded
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor, Read, Write};

    use super::*;

    /// A server that has said everything beforehand.
    struct Script {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
        /// Bytes given at each reading.
        step: usize,
        endless: bool,
    }

    impl Read for Script {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let end = buffer.len().min(self.step);
            let count = self.input.read(&mut buffer[..end])?;
            if count == 0 && self.endless {
                self.input.set_position(0);
                return self.read(buffer);
            }
            Ok(count)
        }
    }

    impl Write for Script {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.output.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Stream for Script {
        fn set_deadline(&mut self, _: Instant) {}
    }

    fn client(input: &str, step: usize) -> Client<'static, Script> {
        Client {
            stream: Script {
                input: Cursor::new(input.into()),
                output: Vec::new(),
                step,
                endless: false,
            },
            limits: Limits {
                message: 1000,
                ..Limits::default()
            },
            stop: &|| false,
            usable: true,
            received: Vec::new(),
            read: 0,
            command: 0,
            since: Instant::now(),
            arrived: 0,
            tail: Vec::new(),
        }
    }

    #[test]
    fn answers_in_pieces_and_with_something_else_in_between() {
        let text = "* 9 EXISTS\r\n* SEARCH 5 3\r\n* OK [ALERT] {boh}\r\n* SEARCH 2 5 9\r\n\
                    A0001 OK fatto\r\n\
                    * 2 FETCH (FLAGS (\\Seen))\r\n* BOH\r\n\
                    * 2 FETCH (UID 3 RFC822.SIZE 10)\r\n\
                    * 1 EXPUNGE\r\n\
                    * 2 FETCH (UID 3 BODY[HEADER.FIELDS (X-Trasporto)] {35}\r\n\
                    x-trasporto: \r\n Posta-Certificata\r\n)\r\n\
                    * 3 FETCH (BODY[HEADER.FIELDS (X-Trasporto)] {2}\r\n\r\n UID 5 RFC822.SIZE 7)\r\n\
                    * 4 FETCH (UID 77 RFC822.SIZE 7)\r\n\
                    A0002 OK fatto\r\n\
                    * 2 FETCH (UID 4 BODY[] {1}\r\nx)\r\n\
                    * 2 FETCH (UID 3 BODY[] {19}\r\na\r\nA0003 OK {5}\r\n\r\n)\r\nA0003 OK fatto\r\n\
                    A0004 OK fatto\r\nA0005 NO non ora\r\n";
        for step in [1, 7, 10_000] {
            let mut client = client(text, step);
            assert_eq!(client.uids_after(2).unwrap(), [3, 5, 9]);
            let heads = client.heads(&[3, 5, 9]).unwrap().unwrap();
            let head = |size, envelope| Head { size, envelope };
            assert_eq!(
                Vec::from_iter(heads),
                [(3, head(10, true)), (5, head(7, false))]
            );
            let body = b"a\r\nA0003 OK {5}\r\n\r\n".to_vec();
            assert_eq!(client.body(3).unwrap(), Body::Message(body));
            assert_eq!(client.body(5).unwrap(), Body::Missing);
            assert_eq!(client.body(9).unwrap(), Body::Refused);
            assert!(client.is_usable());
        }
    }

    #[test]
    fn a_body_that_cannot_be_read() {
        // Shorter than announced, with the end of the command inside or cut.
        for announced in [15, 30, 60, 900] {
            let text = format!(
                "* 1 FETCH (UID 1 BODY[] {{{announced}}}\r\n0123456789)\r\nA0001 OK fatto\r\n"
            );
            assert_eq!(client(&text, 100).body(1).unwrap(), Body::Unreadable);
        }
        // The connection has fallen before the end.
        for text in ["* 1 FETCH (UID 1 BODY[] {30}\r\n01234", "", "* BYE\r\n"] {
            let error = client(text, 100).body(1).unwrap_err();
            assert!(
                matches!(error, Halt::Failed(PecError::Connection)),
                "{error:?}"
            );
        }
        // Too large; the rest is not read.
        let text = "* 1 FETCH (UID 1 BODY[] {99999999}\r\n0123456789";
        assert_eq!(client(text, 100).body(1).unwrap(), Body::Unreadable);
        // Longer than announced.
        let text = "* 1 FETCH (UID 1 BODY[] {3}\r\n0123\r\nabc OK\r\n)\r\nA0001 OK fatto\r\n";
        assert_eq!(client(text, 100).body(1).unwrap(), Body::Unreadable);
    }

    #[test]
    fn a_server_that_never_stops_is_left() {
        let mut client = client("* OK ancora qui\r\n", 100_000);
        client.stream.endless = true;
        let error = client.uids_after(0).unwrap_err();
        assert!(
            matches!(error, Halt::Failed(PecError::Protocol)),
            "{error:?}"
        );
        client.limits.read = Duration::ZERO;
        client.stream.input = Cursor::new(b"senza fine ".to_vec());
        assert_eq!(client.heads(&[1]).unwrap(), None);
        assert!(!client.is_usable());
        assert!(client.received.len() as u64 <= MAX_ANSWER + 16 * 1024);
    }

    #[test]
    fn what_is_missing_is_an_error() {
        let protocol = |error: Halt| {
            assert!(
                matches!(error, Halt::Failed(PecError::Protocol)),
                "{error:?}"
            )
        };
        protocol(client("A0001 BAD boh\r\n", 100).uids_after(0).unwrap_err());
        let text = "* ESEARCH (TAG \"A0001\") UID ALL 1:3\r\nA0001 OK fatto\r\n";
        protocol(client(text, 100).uids_after(0).unwrap_err());
        let text = "* 1 FETCH (UID 1 RFC822.SIZE 3)\r\nA0001 OK fatto\r\n";
        assert_eq!(client(text, 100).heads(&[1]).unwrap(), None);
        let text = "* 1 EXISTS\r\nA0001 OK [READ-ONLY] fatto\r\n";
        protocol(client(text, 100).examine("INBOX").unwrap_err());
        // Nothing is asked after the last UID there can be.
        assert_eq!(client("", 1).uids_after(u32::MAX).unwrap(), []);
    }

    #[test]
    fn strings_that_need_a_literal_are_sent_as_literals() {
        let log_in = |input: &str, password: &str| {
            let stream = client(input, 100).stream;
            let password = Password::new(password.into());
            Client::log_in(stream, Limits::default(), "io", &password, &|| false)
        };
        let ready = "* OK pronto\r\n+ vai\r\nA0001 OK fatto\r\n";
        let client = log_in(ready, "a \"b\\ è").unwrap();
        assert_eq!(
            String::from_utf8(client.stream.output).unwrap(),
            "A0001 LOGIN \"io\" {8}\r\na \"b\\ è\r\n"
        );
        // Refused before it was sent.
        let refused = "* OK pronto\r\nA0001 NO no\r\n";
        assert!(matches!(
            log_in(refused, "\""),
            Err(Halt::Failed(PecError::Login))
        ));
        assert!(matches!(
            log_in(ready, "a\0"),
            Err(Halt::Failed(PecError::Login))
        ));
        assert!(matches!(
            log_in("* BYE\r\n", "a"),
            Err(Halt::Failed(PecError::Unavailable))
        ));
        assert!(matches!(
            log_in("* PREAUTH ciao\r\n", "a"),
            Err(Halt::Failed(PecError::Protocol))
        ));
    }

    #[test]
    fn the_names_of_folders() {
        for (name, encoded) in [
            ("INBOX", "INBOX"),
            ("a&b", "a&-b"),
            ("~peter/mail/台北/日本語", "~peter/mail/&U,BTFw-/&ZeVnLIqe-"),
            ("Più", "Pi&APk-"),
            ("😀", "&2D3eAA-"),
            ("a\r\nb", "a&AA0ACg-b"),
        ] {
            assert_eq!(encoded_folder(name), encoded);
        }
    }
}
