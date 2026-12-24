//! A fake IMAP server on this computer, without TLS, for the tests. It serves
//! one folder of synthetic messages, records what it is asked and misbehaves as
//! told. Included by path, also by the tests of the other crates.
#![allow(dead_code)]

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const USER: &str = "ditta@pec.example.test";
pub const PASSWORD: &str = "segretissima";

/// What is false in the length of a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lie {
    /// Announces more bytes than it sends.
    More,
    /// Announces fewer.
    Fewer,
    /// Announces almost 4 GB.
    Huge,
}

/// What is missing from the answer about a message, which ends with `OK`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Omit {
    /// It says nothing before the download.
    Head,
    /// It says nothing when the body is asked for.
    Body,
    /// The body comes without saying of which message it is.
    BodyUid,
}

/// How many times to answer `NO`, with `ALWAYS` for every time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refusals {
    /// To what is asked before the download, also with other messages.
    pub head: usize,
    pub body: usize,
}

pub const ALWAYS: usize = usize::MAX;

#[derive(Default)]
pub struct Message {
    pub uid: u32,
    pub text: Vec<u8>,
    /// What `RFC822.SIZE` says, if not the truth.
    pub declared_size: Option<u64>,
    pub lie: Option<Lie>,
    pub omit: Option<Omit>,
    pub refusals: Refusals,
    /// Sends the body a hundred bytes at a time, waiting this long after each.
    pub slow: Option<Duration>,
}

/// What the server has and how it behaves; it can change at any time.
pub struct State {
    pub user: String,
    pub password: String,
    /// The name of the only folder, as it travels.
    pub folder: String,
    pub uid_validity: u32,
    pub messages: Vec<Message>,
    /// What it answers to `LOGIN` before closing, with `TAG` for the tag.
    pub login_answer: Option<String>,
    /// Accepts connections and says nothing.
    pub silent: bool,
    /// Falls instead of answering, after so many commands more.
    pub drop_after: Option<usize>,
    /// Falls half way through the n-th body from now, once.
    pub drop_at_body: Option<usize>,
    /// Every command received, with the literals inside.
    commands: Vec<String>,
    connections: usize,
    closed: bool,
}

pub struct ImapServer {
    address: SocketAddr,
    state: Arc<Mutex<State>>,
    listener: Option<JoinHandle<()>>,
}

impl ImapServer {
    /// Serves these messages, with UIDs from 1, in the folder `INBOX`.
    pub fn start(messages: impl IntoIterator<Item = String>) -> ImapServer {
        let state = Arc::new(Mutex::new(State {
            user: USER.into(),
            password: PASSWORD.into(),
            folder: "INBOX".into(),
            uid_validity: 7,
            messages: Vec::new(),
            login_answer: None,
            silent: false,
            drop_after: None,
            drop_at_body: None,
            commands: Vec::new(),
            connections: 0,
            closed: false,
        }));
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let shared = state.clone();
        let listener = thread::spawn(move || {
            for stream in listener.incoming() {
                if lock(&shared).closed {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let shared = shared.clone();
                // An error is the client that has gone away.
                thread::spawn(move || drop(serve(stream, &shared)));
            }
        });
        let server = ImapServer {
            address,
            state,
            listener: Some(listener),
        };
        for message in messages {
            server.add(message);
        }
        server
    }

    pub fn host(&self) -> String {
        self.address.ip().to_string()
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Adds a message after the others and returns its UID.
    pub fn add(&self, text: String) -> u32 {
        let mut state = self.state();
        let uid = state.messages.last().map_or(1, |last| last.uid + 1);
        state.messages.push(Message {
            uid,
            text: text.into(),
            ..Message::default()
        });
        uid
    }

    /// The commands received since the last time, without their tags.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.state().commands)
    }

    /// How many connections there have been.
    pub fn connections(&self) -> usize {
        self.state().connections
    }
}

impl Drop for ImapServer {
    fn drop(&mut self) {
        self.state().closed = true;
        // Wakes the thread up.
        let _ = TcpStream::connect(self.address);
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn serve(stream: TcpStream, state: &Mutex<State>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    // It answers in many small pieces, which would each wait for the client.
    stream.set_nodelay(true)?;
    let mut input = BufReader::new(stream.try_clone()?);
    let mut output = stream;
    let silent = {
        let mut state = lock(state);
        state.connections += 1;
        state.silent
    };
    if silent {
        // Until the client gives up.
        io::copy(&mut input, &mut io::sink())?;
        return Ok(());
    }
    output.write_all(b"* OK [CAPABILITY IMAP4rev1] server finto \xc3\xa8 pronto\r\n")?;
    let mut logged_in = false;
    let mut selected = false;
    while let Some(line) = command(&mut input, &mut output)? {
        let text = String::from_utf8_lossy(&line).into_owned();
        let (tag, rest) = text.split_once(' ').unwrap_or((&text, ""));
        let falls = {
            let mut state = lock(state);
            state.commands.push(rest.to_owned());
            match &mut state.drop_after {
                Some(0) => true,
                Some(left) => {
                    *left -= 1;
                    false
                }
                None => false,
            }
        };
        if falls {
            return output.shutdown(Shutdown::Both);
        }
        let upper = rest.to_ascii_uppercase();
        let result = if upper == "LOGOUT" {
            output.write_all(b"* BYE arrivederci\r\n")?;
            write!(output, "{tag} OK fatto\r\n")?;
            return output.shutdown(Shutdown::Both);
        } else if upper == "NOOP" || upper == "CAPABILITY" {
            "OK fatto".to_owned()
        } else if upper.starts_with("LOGIN ") {
            let state = lock(state);
            if let Some(answer) = &state.login_answer {
                output.write_all(answer.replace("TAG", tag).as_bytes())?;
                return output.shutdown(Shutdown::Both);
            }
            let given = arguments(&line[tag.len() + 7..]);
            logged_in = given == [state.user.as_bytes(), state.password.as_bytes()];
            match logged_in {
                true => "OK entrato".into(),
                // As a server that says too much.
                false => format!("NO [AUTHENTICATIONFAILED] {} SERVER-DICE no", state.user),
            }
        } else if upper.starts_with("EXAMINE ") && logged_in {
            let state = lock(state);
            selected = arguments(&line[tag.len() + 9..]) == [state.folder.as_bytes()];
            if selected {
                write!(
                    output,
                    "* FLAGS (\\Answered \\Seen)\r\n* {} EXISTS\r\n* 0 RECENT\r\n\
                     * OK [UNSEEN 1] prima da leggere\r\n\
                     * OK [UIDVALIDITY {}] valida\r\n* OK [UIDNEXT 9999] prossimo\r\n",
                    state.messages.len(),
                    state.uid_validity
                )?;
                "OK [READ-ONLY] aperta".into()
            } else {
                format!("NO {} SERVER-DICE non c'è", state.user)
            }
        } else if upper.starts_with("UID SEARCH UID ") && selected {
            let found = in_set(&lock(state), rest[15..].trim());
            let found: String = found.iter().map(|uid| format!(" {uid}")).collect();
            write!(output, "* SEARCH{found}\r\n")?;
            "OK cercato".into()
        } else if upper.starts_with("UID FETCH ") && selected {
            let (set, items) = rest[10..].split_once(' ').unwrap();
            let uids = in_set(&lock(state), set);
            // Nobody has asked for these, and they can come at any time.
            output.write_all(b"* OK ancora qui\r\n* 1 FETCH (FLAGS (\\Seen))\r\n")?;
            if refuses(&mut lock(state), &uids, items) {
                write!(output, "{tag} NO SERVER-DICE no\r\n")?;
                continue;
            }
            for uid in uids {
                if !fetch(&mut output, state, uid, items)? {
                    return output.shutdown(Shutdown::Both);
                }
            }
            "OK dato".into()
        } else {
            "BAD comando non previsto".into()
        };
        write!(output, "{tag} {result}\r\n")?;
    }
    Ok(())
}

/// Reads a command, without its line end but with the literals inside.
fn command(input: &mut impl BufRead, output: &mut impl Write) -> io::Result<Option<Vec<u8>>> {
    let mut command = Vec::new();
    loop {
        if input.read_until(b'\n', &mut command)? == 0 {
            return Ok(None);
        }
        let literal = command
            .strip_suffix(b"}\r\n")
            .and_then(|start| start.rsplit(|&byte| byte == b'{').next())
            .and_then(|digits| str::from_utf8(digits).ok()?.parse::<usize>().ok());
        let Some(length) = literal else {
            while command.last().is_some_and(|byte| b"\r\n".contains(byte)) {
                command.pop();
            }
            return Ok(Some(command));
        };
        output.write_all(b"+ avanti\r\n")?;
        let start = command.len();
        command.resize(start + length, 0);
        input.read_exact(&mut command[start..])?;
    }
}

/// The strings of a command: atoms, quoted or literals.
fn arguments(mut text: &[u8]) -> Vec<Vec<u8>> {
    let mut arguments = Vec::new();
    while let Some(&first) = text.first() {
        let mut argument = Vec::new();
        match first {
            b' ' => {
                text = &text[1..];
                continue;
            }
            b'"' => {
                let mut at = 1;
                while text[at] != b'"' {
                    at += usize::from(text[at] == b'\\');
                    argument.push(text[at]);
                    at += 1;
                }
                text = &text[at + 1..];
            }
            b'{' => {
                let end = text.iter().position(|&byte| byte == b'}').unwrap();
                let length: usize = str::from_utf8(&text[1..end]).unwrap().parse().unwrap();
                let start = end + 3;
                argument.extend(&text[start..start + length]);
                text = &text[start + length..];
            }
            _ => {
                let end = text.iter().position(|&byte| byte == b' ');
                let (atom, rest) = text.split_at(end.unwrap_or(text.len()));
                argument.extend(atom);
                text = rest;
            }
        }
        arguments.push(argument);
    }
    arguments
}

/// The UIDs of a set as `1,3:5` or `8:*`, which holds the last message even
/// when 8 is past it.
fn in_set(state: &State, set: &str) -> Vec<u32> {
    let last = state.messages.last().map_or(0, |message| message.uid);
    let number = |text: &str| match text {
        "*" => last,
        text => text.parse().unwrap(),
    };
    let ranges: Vec<_> = set
        .split(',')
        .map(|range| {
            let (from, to) = range.split_once(':').unwrap_or((range, range));
            let (from, to) = (number(from), number(to));
            from.min(to)..=from.max(to)
        })
        .collect();
    let uids = state.messages.iter().map(|message| message.uid);
    uids.filter(|uid| ranges.iter().any(|range| range.contains(uid)))
        .collect()
}

/// Whether one of the messages is not to be given this time.
fn refuses(state: &mut State, uids: &[u32], items: &str) -> bool {
    let head = items.contains("HEADER");
    let mut refused = false;
    for message in &mut state.messages {
        let left = match head {
            true => &mut message.refusals.head,
            false => &mut message.refusals.body,
        };
        if uids.contains(&message.uid) && *left > 0 {
            refused = true;
            if *left != ALWAYS {
                *left -= 1;
            }
        }
    }
    refused
}

/// Sends what is asked of a message; `false` if the server is to fall.
fn fetch(output: &mut TcpStream, state: &Mutex<State>, uid: u32, items: &str) -> io::Result<bool> {
    let mut state = lock(state);
    let position = state.messages.iter().position(|m| m.uid == uid).unwrap();
    let message = &state.messages[position];
    let number = position + 1;
    let text = message.text.clone();
    let omit = message.omit;
    if let Some((_, fields)) = items.split_once("BODY.PEEK[HEADER.FIELDS (") {
        if omit == Some(Omit::Head) {
            return Ok(true);
        }
        let wanted = fields.split(')').next().unwrap().to_ascii_lowercase();
        let size = message.declared_size.unwrap_or(text.len() as u64);
        let whole = String::from_utf8_lossy(&text);
        let headers = whole.split("\r\n\r\n").next().unwrap();
        let mut found: String = headers
            .split("\r\n")
            .filter(|line| line.to_ascii_lowercase().starts_with(&format!("{wanted}:")))
            .map(|line| format!("{line}\r\n"))
            .collect();
        found.push_str("\r\n");
        write!(
            output,
            "* {number} FETCH (UID {uid} RFC822.SIZE {size} \
             BODY[HEADER.FIELDS (\"X-TRASPORTO\")] {{{}}}\r\n{found})\r\n",
            found.len()
        )?;
        return Ok(true);
    }
    if omit == Some(Omit::Body) {
        return Ok(true);
    }
    let lie = message.lie;
    let slow = message.slow;
    let falls = match &mut state.drop_at_body {
        Some(1) => {
            state.drop_at_body = None;
            true
        }
        Some(left) => {
            *left -= 1;
            false
        }
        None => false,
    };
    drop(state);
    let announced = match lie {
        None => text.len() as u64,
        Some(Lie::More) => text.len() as u64 + 1000,
        Some(Lie::Fewer) => text.len() as u64 / 2,
        Some(Lie::Huge) => 4_000_000_000,
    };
    write!(output, "* {number} FETCH (BODY[] {{{announced}}}\r\n")?;
    if falls {
        output.write_all(&text[..text.len() / 2])?;
        return Ok(false);
    }
    match slow {
        Some(pause) => {
            for piece in text.chunks(100) {
                output.write_all(piece)?;
                thread::sleep(pause);
            }
        }
        None => output.write_all(&text)?,
    }
    if omit != Some(Omit::BodyUid) {
        write!(output, " UID {uid}")?;
    }
    output.write_all(b" FLAGS ())\r\n")?;
    Ok(true)
}
