//! What an IMAP server says (RFC 3501 and 9051), as far as the download needs
//! it. The server is not trusted: whatever it sends, this neither panics nor
//! recurses, and copies nothing but what it returns.

use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Ok,
    No,
    Bad,
    Bye,
    PreAuth,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Response<'a> {
    /// The server waits for a literal.
    Continue,
    /// The end of the command with this tag.
    Done {
        tag: &'a [u8],
        status: Status,
        /// The first word of the response code, as `UNAVAILABLE`.
        code: Option<&'a [u8]>,
    },
    /// About no command, with the UIDVALIDITY if it is there.
    Status {
        status: Status,
        uid_validity: Option<u32>,
    },
    Exists(u32),
    Search(Vec<u32>),
    Fetch(Fetch<'a>),
    /// Something that is not needed here.
    Other,
}

/// What a `FETCH` response tells of a message.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Fetch<'a> {
    pub uid: Option<u32>,
    pub size: Option<u64>,
    /// `BODY[]`, empty if the server has said `NIL`.
    pub body: Option<Cow<'a, [u8]>>,
    /// `BODY[HEADER.FIELDS (…)]`, empty if the server has said `NIL`.
    pub header: Option<Cow<'a, [u8]>>,
}

/// Reads a whole response, with its literals and its line end. `None` if it is
/// not one, or if it should say something needed here and does not.
pub(super) fn parse(response: &[u8]) -> Option<Response<'_>> {
    let mut input = Input(response.strip_suffix(b"\r\n")?);
    if input.skip(b"+") {
        return Some(Response::Continue);
    }
    if input.skip(b"* ") {
        return untagged(input);
    }
    let tag = input.word();
    if tag.is_empty() || !input.skip(b" ") {
        return None;
    }
    let status = match status(input.word())? {
        status @ (Status::Ok | Status::No | Status::Bad) => status,
        Status::Bye | Status::PreAuth => return None,
    };
    let code = input.skip(b" [").then(|| {
        let ends = |byte: &u8| matches!(byte, b' ' | b']');
        let end = input.0.iter().position(ends).unwrap_or(input.0.len());
        &input.0[..end]
    });
    Some(Response::Done { tag, status, code })
}

/// The number of bytes that follow a line, if it announces a literal.
pub(super) fn announced(line: &[u8]) -> Option<u64> {
    let line = line.strip_suffix(b"}\r\n")?;
    let start = line.iter().rposition(|&byte| byte == b'{')?;
    number(&line[start + 1..])
}

fn untagged(mut input: Input) -> Option<Response> {
    let word = input.word();
    if let Some(status) = status(word) {
        let uid_validity = input.skip(b" [UIDVALIDITY ").then(|| {
            let digits = input.0.split(|&byte| byte == b']').next();
            digits.and_then(number)
        });
        return Some(Response::Status {
            status,
            uid_validity: uid_validity.flatten(),
        });
    }
    if word.eq_ignore_ascii_case(b"SEARCH") {
        return search(input).map(Response::Search);
    }
    // The answer to a search in the form that was not asked for.
    if word.eq_ignore_ascii_case(b"ESEARCH") {
        return None;
    }
    let Some(number) = number::<u32>(word) else {
        return Some(Response::Other);
    };
    if !input.skip(b" ") {
        return None;
    }
    let word = input.word();
    if word.eq_ignore_ascii_case(b"EXISTS") {
        Some(Response::Exists(number))
    } else if word.eq_ignore_ascii_case(b"FETCH") {
        fetch(input).map(Response::Fetch)
    } else {
        Some(Response::Other)
    }
}

fn status(word: &[u8]) -> Option<Status> {
    [
        ("OK", Status::Ok),
        ("NO", Status::No),
        ("BAD", Status::Bad),
        ("BYE", Status::Bye),
        ("PREAUTH", Status::PreAuth),
    ]
    .into_iter()
    .find(|(name, _)| word.eq_ignore_ascii_case(name.as_bytes()))
    .map(|(_, status)| status)
}

fn search(mut input: Input) -> Option<Vec<u32>> {
    let mut found = Vec::new();
    loop {
        input.skip_spaces();
        // `(MODSEQ …)` can follow (RFC 7162).
        if input.0.is_empty() || input.0.starts_with(b"(") {
            return Some(found);
        }
        found.push(number(input.word())?);
    }
}

fn fetch(mut input: Input) -> Option<Fetch> {
    let mut fetch = Fetch::default();
    input.skip_spaces();
    if !input.skip(b"(") {
        return None;
    }
    loop {
        input.skip_spaces();
        if input.skip(b")") {
            input.skip_spaces();
            return input.0.is_empty().then_some(fetch);
        }
        let name = input.item_name()?;
        let is = |other: &str| name.eq_ignore_ascii_case(other.as_bytes());
        if !input.skip(b" ") {
            return None;
        }
        if is("UID") {
            fetch.uid = Some(number(input.word())?);
        } else if is("RFC822.SIZE") {
            fetch.size = Some(number(input.word())?);
        } else if is("BODY[]") {
            fetch.body = Some(input.string()?);
        } else if starts_with(name, b"BODY[HEADER.FIELDS ") {
            fetch.header = Some(input.string()?);
        } else {
            input.value()?;
        }
    }
}

fn starts_with(text: &[u8], start: &[u8]) -> bool {
    text.get(..start.len())
        .is_some_and(|found| found.eq_ignore_ascii_case(start))
}

fn number<T: std::str::FromStr>(digits: &[u8]) -> Option<T> {
    // `parse` alone would take a sign.
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    str::from_utf8(digits).ok()?.parse().ok()
}

/// What is left to read.
struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    /// Goes past `expected`, in any case, if it comes next.
    fn skip(&mut self, expected: &[u8]) -> bool {
        let found = starts_with(self.0, expected);
        if found {
            self.0 = &self.0[expected.len()..];
        }
        found
    }

    fn skip_spaces(&mut self) {
        self.0 = self.0.trim_ascii_start();
    }

    /// Takes the first `length` bytes, if there are.
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    /// What comes before the next space, parenthesis, quote or end.
    fn word(&mut self) -> &'a [u8] {
        let ends = |byte: &u8| matches!(byte, b' ' | b'(' | b')' | b'"' | b'\r' | b'\n');
        let end = self.0.iter().position(ends).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(end);
        self.0 = rest;
        word
    }

    /// The name of an item of `FETCH`, with its section but not the origin.
    fn item_name(&mut self) -> Option<&'a [u8]> {
        let ends = |byte: &u8| matches!(byte, b' ' | b'(' | b')' | b'[');
        let mut end = self.0.iter().position(ends)?;
        if self.0[end] == b'[' {
            end += self.0[end..].iter().position(|&byte| byte == b']')? + 1;
        }
        let name = self.take(end)?;
        if self.0.starts_with(b"<") {
            let end = self.0.iter().position(|&byte| byte == b'>')?;
            self.take(end + 1)?;
        }
        (!name.is_empty()).then_some(name)
    }

    /// A string, quoted or literal; `NIL` is empty.
    fn string(&mut self) -> Option<Cow<'a, [u8]>> {
        if self.skip(b"NIL") {
            return Some(Cow::Borrowed(b""));
        }
        if self.0.starts_with(b"{") {
            let end = self.0.iter().position(|&byte| byte == b'\n')? + 1;
            let length = announced(self.take(end)?)?;
            return self.take(usize::try_from(length).ok()?).map(Cow::Borrowed);
        }
        if !self.skip(b"\"") {
            return None;
        }
        let mut text = Vec::new();
        loop {
            match self.take(1)? {
                b"\"" => return Some(Cow::Owned(text)),
                b"\\" => text.extend(self.take(1)?),
                byte => text.extend(byte),
            }
        }
    }

    /// Goes past a value of any kind.
    fn value(&mut self) -> Option<()> {
        let mut depth = 0_usize;
        loop {
            self.skip_spaces();
            match self.0.first()? {
                b'(' => {
                    depth += 1;
                    self.take(1)?;
                }
                b')' => {
                    depth = depth.checked_sub(1)?;
                    self.take(1)?;
                }
                b'"' | b'{' => {
                    self.string()?;
                }
                _ if self.word().is_empty() => return None,
                _ => {}
            }
            if depth == 0 {
                return Some(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fetched(text: &str) -> Option<Fetch<'_>> {
        match parse(text.as_bytes())? {
            Response::Fetch(fetch) => Some(fetch),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_statuses() {
        let done = |status, code| {
            Some(Response::Done {
                tag: b"A1",
                status,
                code,
            })
        };
        assert_eq!(
            parse(b"A1 OK [READ-ONLY] aperta\r\n"),
            done(Status::Ok, Some(b"READ-ONLY"))
        );
        assert_eq!(
            parse(b"A1 NO [BADCHARSET (x)] no\r\n"),
            done(Status::No, Some(b"BADCHARSET"))
        );
        assert_eq!(parse(b"A1 no [\r\n"), done(Status::No, Some(b"")));
        assert_eq!(parse(b"A1 no\r\n"), done(Status::No, None));
        assert_eq!(parse(b"A1 BAD \xff\r\n"), done(Status::Bad, None));
        assert_eq!(parse(b"+ avanti\r\n"), Some(Response::Continue));
        assert_eq!(parse(b"+\r\n"), Some(Response::Continue));
        let status = |status, uid_validity| {
            Some(Response::Status {
                status,
                uid_validity,
            })
        };
        assert_eq!(
            parse(b"* OK [UIDVALIDITY 42] UIDs valid\r\n"),
            status(Status::Ok, Some(42))
        );
        assert_eq!(
            parse(b"* ok [UIDVALIDITY boh]\r\n"),
            status(Status::Ok, None)
        );
        assert_eq!(
            parse("* OK [ALERT]è tardi\r\n".as_bytes()),
            status(Status::Ok, None)
        );
        assert_eq!(parse(b"* BYE\r\n"), status(Status::Bye, None));
    }

    #[test]
    fn the_numbers() {
        assert_eq!(parse(b"* 3 EXISTS\r\n"), Some(Response::Exists(3)));
        assert_eq!(parse(b"* 3 EXPUNGE\r\n"), Some(Response::Other));
        assert_eq!(parse(b"* CAPABILITY X\r\n"), Some(Response::Other));
        let search = |uids: &[u32]| Some(Response::Search(uids.to_vec()));
        assert_eq!(parse(b"* SEARCH\r\n"), search(&[]));
        assert_eq!(parse(b"* SEARCH 2 84  882 \r\n"), search(&[2, 84, 882]));
        assert_eq!(parse(b"* SEARCH 2 (MODSEQ 9)\r\n"), search(&[2]));
        assert_eq!(parse(b"* SEARCH 2 x\r\n"), None);
        assert_eq!(parse(b"* SEARCH +2\r\n"), None);
        assert_eq!(parse(b"* SEARCH 4294967296\r\n"), None);
        assert_eq!(parse(b"* ESEARCH (TAG \"A1\") UID ALL 1:3\r\n"), None);
    }

    #[test]
    fn the_messages_in_any_form() {
        let fetch = fetched(
            "* 1 FETCH (FLAGS (\\Seen $x) BODY[HEADER.FIELDS (\"X-TRASPORTO\")] {6}\r\nab)\r\n( \
             RFC822.SIZE 5000000000 X-ODD ((\"a)\\\"\" {2}\r\n)) (NIL)) z) UID 7 )\r\n",
        )
        .unwrap();
        assert_eq!((fetch.uid, fetch.size), (Some(7), Some(5_000_000_000)));
        assert_eq!(fetch.header.as_deref(), Some(&b"ab)\r\n("[..]));
        assert_eq!(fetch.body, None);

        let fetch = fetched("* 1 fetch (uid 7 body[] \"a\\\"b\\\\\")\r\n").unwrap();
        assert_eq!(fetch.body.as_deref(), Some(&b"a\"b\\"[..]));
        let fetch = fetched("* 1 FETCH (BODY[]<0> NIL)\r\n").unwrap();
        assert_eq!(fetch.body.as_deref(), Some(&b""[..]));
        // Another part of a message is not the message.
        let fetch = fetched("* 1 FETCH (BODY[TEXT] \"x\" BODY[1] \"y\")\r\n").unwrap();
        assert_eq!(fetch, Fetch::default());
    }

    #[test]
    fn what_is_not_a_response() {
        for text in [
            "",
            "\r\n",
            "A1 OK",
            "A1\r\n",
            "A1 BYE\r\n",
            "Content-Type: text/plain\r\n",
            "* 1\r\n",
            "* 1 FETCH\r\n",
            "* 1 FETCH (\r\n",
            "* 1 FETCH ()x\r\n",
            "* 1 FETCH (UID)\r\n",
            "* 1 FETCH (UID x)\r\n",
            "* 1 FETCH (BODY[ {1}\r\na)\r\n",
            "* 1 FETCH (BODY[] {9}\r\na)\r\n",
            "* 1 FETCH (BODY[] {99999999999999999999}\r\na)\r\n",
            "* 1 FETCH (BODY[] {1}\r\nab)\r\n",
            "* 1 FETCH (BODY[] \"a\\)\r\n",
            "* 1 FETCH (X \")\r\n",
            "* 1 FETCH (X ()\r\n",
            "* 1 FETCH (X )\r\n",
        ] {
            assert_eq!(parse(text.as_bytes()), None, "{text:?}");
        }
    }

    #[test]
    fn parentheses_without_end() {
        let mut text = b"* 1 FETCH (BODYSTRUCTURE ".to_vec();
        text.extend(vec![b'('; 5_000_000]);
        text.extend(b"\r\n");
        assert_eq!(parse(&text), None);
    }

    #[test]
    fn literals() {
        assert_eq!(announced(b"* 1 FETCH (BODY[] {12}\r\n"), Some(12));
        assert_eq!(announced(b"{0}\r\n"), Some(0));
        for line in [
            "{12}", "{}x\r\n", "{+1}\r\n", "12}\r\n", "{-1}\r\n", "{a}\r\n",
        ] {
            assert_eq!(announced(line.as_bytes()), None, "{line}");
        }
    }
}
