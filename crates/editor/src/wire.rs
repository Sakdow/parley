//! The frames of the language server protocol and of the debug adapter protocol: a `Content-Length` header and JSON.

use crate::limits::MAX_MESSAGE_BYTES;
use serde_json::Value;
use std::io::{self, ErrorKind};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc::UnboundedReceiver,
};

/// The next message, or `None` at the end of the stream. Skips the lines that a tool prints between two messages.
pub(crate) async fn read(reader: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Option<Value>> {
    let mut length = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).await? == 0 {
            return Ok(None);
        }
        match (header(&line), length) {
            (Header::Length(value), _) => length = Some(value),
            (Header::End, Some(length)) => return body(reader, length).await.map(Some),
            _ => {}
        }
    }
}

async fn body(reader: &mut (impl AsyncBufRead + Unpin), length: usize) -> io::Result<Value> {
    if length > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(ErrorKind::InvalidData, format!("a message of {length} bytes is too long")));
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

enum Header {
    Length(usize),
    End,
    Other,
}

fn header(line: &[u8]) -> Header {
    let line = line.trim_ascii();
    if line.is_empty() {
        return Header::End;
    }
    let mut parts = line.splitn(2, |byte| *byte == b':');
    match (parts.next(), parts.next()) {
        (Some(name), Some(value)) if name.eq_ignore_ascii_case(b"content-length") => std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .map_or(Header::Other, Header::Length),
        _ => Header::Other,
    }
}

pub(crate) fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    let mut bytes = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    bytes.extend_from_slice(body.as_bytes());
    bytes
}

/// Writes each message of the queue until the queue or the program closes.
pub(crate) async fn write_all(mut writer: impl AsyncWrite + Unpin, mut queue: UnboundedReceiver<Vec<u8>>) {
    while let Some(bytes) = queue.recv().await {
        if writer.write_all(&bytes).await.is_err() || writer.flush().await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn reads_what_it_writes() {
        let mut bytes = frame(&json!({"text": "é🦀"}));
        bytes.extend(frame(&json!([1])));
        let mut reader = bytes.as_slice();
        assert_eq!(read(&mut reader).await.unwrap(), Some(json!({"text": "é🦀"})));
        assert_eq!(read(&mut reader).await.unwrap(), Some(json!([1])));
        assert_eq!(read(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn accepts_other_headers_and_noise() {
        let mut reader: &[u8] =
            b"warning: old config\n\ncontent-length: 2\r\nContent-Type: application/json\r\n\r\n{}tail";
        assert_eq!(read(&mut reader).await.unwrap(), Some(json!({})));
        assert_eq!(read(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn refuses_a_message_that_is_too_long_or_broken() {
        let mut reader: &[u8] = b"Content-Length: 99999999999\r\n\r\n";
        assert!(read(&mut reader).await.is_err());
        let mut reader: &[u8] = b"Content-Length: 3\r\n\r\n{a}";
        assert!(read(&mut reader).await.is_err());
        let mut reader: &[u8] = b"Content-Length: 30\r\n\r\n{}";
        assert!(read(&mut reader).await.is_err());
    }
}
