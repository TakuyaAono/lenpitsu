//! The connection stays even after a D-Bus message with an unknown field or an unknown flag
//! (RUSTSEC-2026-0724; vendor/zbus).
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use zbus::blocking::{MessageIterator, connection::Builder};
use zbus::message::Message;

/// Adds a field with the unknown code 200 at the end of the header.
fn with_unknown_field(m: &Message, body: usize) -> Vec<u8> {
    let b = m.data().bytes();
    let len = u32::from_ne_bytes(b[12..16].try_into().unwrap()) as usize;
    let mut out = b[..16 + len].to_vec();
    let pad = |v: &mut Vec<u8>| v.resize(v.len().next_multiple_of(8), 0);
    pad(&mut out);
    out.extend([200, 1, b's', 0]);
    out.extend(3u32.to_ne_bytes());
    out.extend(b"new\0");
    let len = (out.len() - 16) as u32;
    out[12..16].copy_from_slice(&len.to_ne_bytes());
    pad(&mut out);
    out.extend(&b[b.len() - body..]);
    out
}

fn line(s: &mut UnixStream) -> String {
    let (mut l, mut c) = (Vec::new(), [0]);
    while !l.ends_with(b"\r\n") {
        s.read_exact(&mut c).unwrap();
        if c[0] != 0 {
            l.push(c[0]);
        }
    }
    String::from_utf8(l).unwrap()
}

/// Stands in for the bus. Answers the login exchange, and then sends messages.
fn bus(mut s: UnixStream) -> UnixStream {
    loop {
        let l = line(&mut s);
        let reply = match l.split_whitespace().next() {
            Some("AUTH") => "OK 0123456789abcdef0123456789abcdef\r\n",
            Some("BEGIN") => break,
            _ => "ERROR\r\n",
        };
        s.write_all(reply.as_bytes()).unwrap();
    }
    // Reads only the number of Hello (the reply needs the number of the request)
    let mut head = [0; 16];
    s.read_exact(&mut head).unwrap();
    let word = |i: usize| u32::from_ne_bytes(head[i..i + 4].try_into().unwrap());
    let mut rest = vec![0; (word(12) as usize).next_multiple_of(8) + word(4) as usize];
    s.read_exact(&mut rest).unwrap();
    // The fields are the number that this replies to (5, u) and the form of the body (8, g = s)
    let name = b":1.1";
    let mut hello = vec![head[0], 2, 1, 1];
    hello.extend((name.len() as u32 + 5).to_ne_bytes());
    hello.extend(7u32.to_ne_bytes());
    hello.extend(15u32.to_ne_bytes());
    hello.extend([5, 1, b'u', 0]);
    hello.extend(word(8).to_ne_bytes());
    hello.extend([8, 1, b'g', 0, 1, b's', 0, 0]);
    hello.extend((name.len() as u32).to_ne_bytes());
    hello.extend(name);
    hello.push(0);
    s.write_all(&hello).unwrap();
    s
}

#[test]
fn unknown_fields_and_flags_do_not_close_the_connection() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    theirs.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let server = std::thread::spawn(move || bus(theirs));
    let conn = Builder::async_io_unix_stream(ours).method_timeout(Duration::from_secs(10)).build().unwrap();
    let mut bus = server.join().unwrap();
    let mut got = MessageIterator::from(&conn);

    let signal = |text: &str| Message::signal("/a", "a.b", "C").unwrap().build(&text).unwrap();
    let body = |t: &str| 4 + t.len() + 1;
    let field = signal("field");
    bus.write_all(&with_unknown_field(&field, body("field"))).unwrap();
    let mut flag = signal("flag").data().bytes().to_vec();
    flag[2] |= 0x81;
    bus.write_all(&flag).unwrap();
    bus.write_all(signal("plain").data().bytes()).unwrap();

    for want in ["field", "flag", "plain"] {
        let m = got.next().expect("つなぎが切れた").unwrap_or_else(|e| panic!("{want}: {e}"));
        assert_eq!(m.body().deserialize::<String>().unwrap(), want);
        assert_eq!(m.header().member().unwrap().as_str(), "C");
        // The known flags stay
        assert_eq!(m.primary_header().flags().contains(zbus::message::Flags::NoReplyExpected), want == "flag");
    }
    assert!(!conn.is_closed());
}
