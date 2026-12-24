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
use zeroize::Zeroizing;

use super::connection::{Limits, Stream};
use super::response::{Response, Status, announced, parse};
use super::{Password, PecError, sdi};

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
    /// It is no longer there.
    Gone,
    /// The server has answered in a way that does not let the message be read,
    /// or it is too large. The connection cannot be used any more.
    Unusable,
}

/// Why there is no answer to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The connection has fallen, or the server has not answered in time.
    Lost,
    /// The server says more than it should.
    TooMuch,
}

impl From<Failure> for PecError {
    fn from(failure: Failure) -> PecError {
        match failure {
            Failure::Lost => PecError::Connection,
            Failure::TooMuch => PecError::Protocol,
        }
    }
}

/// How a command ended.
struct Ending {
    status: Status,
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

pub(super) struct Client<S> {
    stream: S,
    limits: Limits,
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

impl<S: Stream> Client<S> {
    /// Waits for the greeting of the server and logs in.
    pub(super) fn log_in(
        stream: S,
        limits: Limits,
        user: &str,
        password: &Password,
    ) -> Result<Client<S>, PecError> {
        let mut client = Client {
            stream,
            limits,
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
                Status::Bye => return Err(PecError::Connection),
                _ => return Err(PecError::Protocol),
            },
            _ => return Err(PecError::Protocol),
        }
        let user = argument(user).ok_or(PecError::Login)?;
        let password = argument(password.expose()).ok_or(PecError::Login)?;
        let command = ["LOGIN ".into(), user, " ".into(), password];
        match client.run(&command, MAX_ANSWER, &mut |_| {})?.status {
            Status::Ok => Ok(client),
            _ => Err(PecError::Login),
        }
    }

    /// Opens a folder for reading only.
    pub(super) fn examine(&mut self, folder: &str) -> Result<Folder, PecError> {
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
            Status::No => return Err(PecError::Folder),
            _ => return Err(PecError::Protocol),
        }
        match (messages, uid_validity) {
            (Some(messages), Some(uid_validity)) => Ok(Folder {
                messages,
                uid_validity,
            }),
            _ => Err(PecError::Protocol),
        }
    }

    /// The UIDs greater than `last`, in ascending order.
    pub(super) fn uids_after(&mut self, last: u32) -> Result<Vec<u32>, PecError> {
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
        complete(&ending)?;
        // `n:*` always holds the last message, also when it comes before `n`.
        uids.retain(|&uid| uid >= first);
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Looks at some messages without downloading them; those that are no longer
    /// there are missing.
    pub(super) fn heads(&mut self, uids: &[u32]) -> Result<BTreeMap<u32, Head>, PecError> {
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
        })?;
        complete(&ending)?;
        found
            .into_iter()
            .map(|(uid, head)| match head {
                (Some(size), Some(envelope)) => Ok((uid, Head { size, envelope })),
                // Not to be taken for a message that is of no interest.
                _ => Err(PecError::Protocol),
            })
            .collect()
    }

    /// Downloads a message, leaving it as it is on the server.
    pub(super) fn body(&mut self, uid: u32) -> Result<Body, PecError> {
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
            Err(Failure::Lost) if self.has_ended() => Ok(Body::Unusable),
            Err(Failure::Lost) => Err(PecError::Connection),
            Err(Failure::TooMuch) => Ok(Body::Unusable),
            // It may be so only for now: the message is not given up.
            Ok(ending) if ending.status != Status::Ok => Err(PecError::Protocol),
            Ok(ending) => Ok(match body {
                Some(message) => Body::Message(message),
                None if ending.garbled => Body::Unusable,
                None => Body::Gone,
            }),
        }
    }

    /// Takes leave of the server, without waiting for long.
    pub(super) fn log_out(mut self) {
        self.limits.read = self.limits.read.min(Duration::from_secs(5));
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
        self.command += 1;
        self.since = Instant::now();
        self.arrived = 0;
        self.tail.clear();
        let mut garbled = false;

        let mut line = Zeroizing::new(self.tag());
        line.push(' ');
        for part in command {
            match part {
                Part::Text(text) => line.push_str(text),
                Part::Literal(bytes) => {
                    line.push_str(&format!("{{{}}}\r\n", bytes.len()));
                    self.send(line.as_bytes())?;
                    line.clear();
                    let refused = self.wait(most, true, &mut garbled, on)?;
                    if let Some(status) = refused {
                        return Ok(Ending { status, garbled });
                    }
                    self.send(bytes)?;
                }
            }
        }
        line.push_str("\r\n");
        self.send(line.as_bytes())?;
        loop {
            if let Some(status) = self.wait(most, false, &mut garbled, on)? {
                return Ok(Ending { status, garbled });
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
    ) -> Result<Option<Status>, Failure> {
        let own = self.tag();
        loop {
            let response = self.response(most)?;
            match parse(&self.received[response]) {
                Some(Response::Continue) if literal => return Ok(None),
                Some(Response::Done { tag, status }) if tag == own.as_bytes() => {
                    return Ok(Some(status));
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
        let whole = read.saturating_mul(pieces.saturating_add(READS));
        let end = (Instant::now() + read).min(self.since + whole);
        self.stream.set_deadline(end);
        let mut buffer = [0; 16 * 1024];
        let count = loop {
            match self.stream.read(&mut buffer) {
                Ok(0) => return Err(Failure::Lost),
                Ok(count) => break count,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(Failure::Lost),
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

/// Fails unless the server has done what it was asked and it was understood.
fn complete(ending: &Ending) -> Result<(), PecError> {
    if ending.status != Status::Ok || ending.garbled {
        return Err(PecError::Protocol);
    }
    Ok(())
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

    fn client(input: &str, step: usize) -> Client<Script> {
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
            let heads = client.heads(&[3, 5, 9]).unwrap();
            let head = |size, envelope| Head { size, envelope };
            assert_eq!(
                Vec::from_iter(heads),
                [(3, head(10, true)), (5, head(7, false))]
            );
            let body = b"a\r\nA0003 OK {5}\r\n\r\n".to_vec();
            assert_eq!(client.body(3).unwrap(), Body::Message(body));
            assert_eq!(client.body(5).unwrap(), Body::Gone);
            assert!(matches!(client.body(9), Err(PecError::Protocol)));
        }
    }

    #[test]
    fn a_body_that_cannot_be_read() {
        // Shorter than announced, with the end of the command inside or cut.
        for announced in [15, 30, 60, 900] {
            let text = format!(
                "* 1 FETCH (UID 1 BODY[] {{{announced}}}\r\n0123456789)\r\nA0001 OK fatto\r\n"
            );
            assert_eq!(client(&text, 100).body(1).unwrap(), Body::Unusable);
        }
        // The connection has fallen before the end.
        for text in ["* 1 FETCH (UID 1 BODY[] {30}\r\n01234", "", "* BYE\r\n"] {
            let error = client(text, 100).body(1).unwrap_err();
            assert!(matches!(error, PecError::Connection), "{error:?}");
        }
        // Too large; the rest is not read.
        let text = "* 1 FETCH (UID 1 BODY[] {99999999}\r\n0123456789";
        assert_eq!(client(text, 100).body(1).unwrap(), Body::Unusable);
        // Longer than announced.
        let text = "* 1 FETCH (UID 1 BODY[] {3}\r\n0123\r\nabc OK\r\n)\r\nA0001 OK fatto\r\n";
        assert_eq!(client(text, 100).body(1).unwrap(), Body::Unusable);
    }

    #[test]
    fn a_server_that_never_stops_is_left() {
        let mut client = client("* OK ancora qui\r\n", 100_000);
        client.stream.endless = true;
        let error = client.uids_after(0).unwrap_err();
        assert!(matches!(error, PecError::Protocol), "{error:?}");
        client.limits.read = Duration::ZERO;
        client.stream.input = Cursor::new(b"senza fine ".to_vec());
        assert!(client.heads(&[1]).is_err());
        assert!(client.received.len() as u64 <= MAX_ANSWER + 16 * 1024);
    }

    #[test]
    fn what_is_missing_is_an_error() {
        let protocol = |error: PecError| assert!(matches!(error, PecError::Protocol), "{error:?}");
        protocol(client("A0001 BAD boh\r\n", 100).uids_after(0).unwrap_err());
        let text = "* ESEARCH (TAG \"A0001\") UID ALL 1:3\r\nA0001 OK fatto\r\n";
        protocol(client(text, 100).uids_after(0).unwrap_err());
        let text = "* 1 FETCH (UID 1 RFC822.SIZE 3)\r\nA0001 OK fatto\r\n";
        protocol(client(text, 100).heads(&[1]).unwrap_err());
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
            Client::log_in(stream, Limits::default(), "io", &password)
        };
        let ready = "* OK pronto\r\n+ vai\r\nA0001 OK fatto\r\n";
        let client = log_in(ready, "a \"b\\ è").unwrap();
        assert_eq!(
            String::from_utf8(client.stream.output).unwrap(),
            "A0001 LOGIN \"io\" {8}\r\na \"b\\ è\r\n"
        );
        // Refused before it was sent.
        let refused = "* OK pronto\r\nA0001 NO no\r\n";
        assert!(matches!(log_in(refused, "\""), Err(PecError::Login)));
        assert!(matches!(log_in(ready, "a\0"), Err(PecError::Login)));
        assert!(matches!(
            log_in("* BYE\r\n", "a"),
            Err(PecError::Connection)
        ));
        assert!(matches!(
            log_in("* PREAUTH ciao\r\n", "a"),
            Err(PecError::Protocol)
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
