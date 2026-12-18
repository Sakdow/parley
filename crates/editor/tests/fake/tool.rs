//! A false language server and a false debug adapter. The name of the program chooses the role, so a test puts a link
//! to it where the crate looks for the real tool.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod adapter;
mod server;

use serde_json::Value;
use std::io::{BufRead, Write};

fn main() {
    let mut arguments = std::env::args();
    let program = arguments.next().unwrap_or_default();
    let name = program.rsplit('/').next().unwrap_or_default().to_owned();
    match name.as_str() {
        "dlv" | "node" | "python" => adapter::run(&name),
        _ => server::run(&name),
    }
}

fn read(reader: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        match line.trim().strip_prefix("Content-Length:") {
            Some(value) => length = value.trim().parse().ok()?,
            None if line.trim().is_empty() => break,
            None => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn write(writer: &mut impl Write, message: &Value) {
    let body = message.to_string();
    let _ = write!(writer, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = writer.flush();
}
