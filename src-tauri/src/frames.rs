//! The format in which the app and the closed workspace exchange data; `workspace/frames.mjs` is the other
//! side. Header length (4 bytes, little endian), JSON header with `files: [{ name, size }]`, file contents.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::workspace::{File, Finished};

#[derive(Serialize)]
struct Request<'a> {
    code: &'a str,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
struct Response {
    output: String,
    // Named explicitly, because serde would otherwise accept a header without it.
    #[serde(deserialize_with = "Option::deserialize")]
    error: Option<String>,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    name: String,
    size: usize,
}

/// What came back is not a frame. The workspace is untrusted, so this can be deliberate.
#[derive(Debug, PartialEq)]
pub struct InvalidFrame;

pub fn encode(code: &str, files: &[File]) -> Vec<u8> {
    let entries = files.iter().map(|file| Entry {
        name: file.name.clone(),
        size: file.bytes.len(),
    });
    let header = Request {
        code,
        files: entries.collect(),
    };
    let header = serde_json::to_vec(&header).expect("text and numbers are always valid JSON");
    let length = u32::try_from(header.len()).expect("the agent's code is far smaller than 4 GiB");
    let mut frame = length.to_le_bytes().to_vec();
    frame.extend(header);
    for file in files {
        frame.extend(&file.bytes);
    }
    frame
}

/// Reads what the workspace sent. Every field is checked against the bytes that are really there.
pub fn decode(frame: &[u8]) -> Result<Finished, InvalidFrame> {
    let (length, rest) = frame.split_first_chunk().ok_or(InvalidFrame)?;
    let length = usize::try_from(u32::from_le_bytes(*length)).map_err(|_| InvalidFrame)?;
    let (header, mut contents) = rest.split_at_checked(length).ok_or(InvalidFrame)?;
    let header: Response = serde_json::from_slice(header).map_err(|_| InvalidFrame)?;
    let mut names = HashSet::new();
    let mut files = Vec::new();
    for Entry { name, size } in header.files {
        let (bytes, rest) = contents.split_at_checked(size).ok_or(InvalidFrame)?;
        contents = rest;
        if !is_plain_path(&name) || !names.insert(name.clone()) {
            return Err(InvalidFrame);
        }
        files.push(File {
            name,
            bytes: bytes.to_vec(),
        });
    }
    Ok(Finished {
        output: header.output,
        error: header.error,
        files,
    })
}

/// Whether the name leads to a place below the working folder.
pub(crate) fn is_plain_path(name: &str) -> bool {
    let plain = |part: &str| !matches!(part, "" | "." | "..") && !part.contains('\0');
    name.split('/').all(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(header: &str, contents: &[u8]) -> Vec<u8> {
        let length = u32::try_from(header.len()).unwrap();
        [&length.to_le_bytes(), header.as_bytes(), contents].concat()
    }

    fn with_files(files: &str) -> Vec<u8> {
        frame(
            &format!(r#"{{"output":"","error":null,"files":{files}}}"#),
            b"abc",
        )
    }

    #[test]
    fn writes_what_the_workspace_reads() {
        let file = File {
            name: "ä.txt".into(),
            bytes: vec![1, 2],
        };
        let header = r#"{"code":"ü","files":[{"name":"ä.txt","size":2}]}"#;
        assert_eq!(encode("ü", &[file]), frame(header, &[1, 2]));
    }

    #[test]
    fn reads_output_error_and_files() {
        let header =
            r#"{"output":"o","error":"e","files":[{"name":"x/ä","size":1},{"name":"b","size":2}]}"#;
        let result = decode(&frame(header, b"xyz")).unwrap();
        assert_eq!(
            (result.output.as_str(), result.error.as_deref()),
            ("o", Some("e"))
        );
        let files: Vec<_> = result
            .files
            .iter()
            .map(|file| (file.name.as_str(), file.bytes.as_slice()))
            .collect();
        assert_eq!(files, [("x/ä", &b"x"[..]), ("b", b"yz")]);
    }

    #[test]
    fn refuses_a_manipulated_frame() {
        let refused = |bytes: &[u8]| assert_eq!(decode(bytes).err(), Some(InvalidFrame));
        assert!(decode(&with_files(r#"[{"name":"a","size":3}]"#)).is_ok());
        refused(b"");
        refused(&[1, 0, 0]);
        refused(&[255, 255, 255, 255, b'{']);
        refused(&frame("{", b""));
        refused(&frame(r#"{"output":"","error":null}"#, b""));
        refused(&frame(r#"{"output":"","files":[]}"#, b""));
        refused(&frame(r#"{"output":1,"error":null,"files":[]}"#, b""));
        refused(&frame(r#"{"output":"","error":1,"files":[]}"#, b""));
        for name in [
            "", "/a", "a/", "a//b", "..", "../a", "a/../b", "./a", "a\\u0000",
        ] {
            refused(&with_files(&format!(r#"[{{"name":"{name}","size":0}}]"#)));
        }
        refused(&with_files("[null]"));
        refused(&with_files(r#"[{"name":1,"size":0}]"#));
        refused(&with_files(r#"[{"name":"a","size":-1}]"#));
        refused(&with_files(r#"[{"name":"a","size":"1"}]"#));
        refused(&with_files(r#"[{"name":"a","size":4}]"#));
        refused(&with_files(
            r#"[{"name":"a","size":2},{"name":"b","size":2}]"#,
        ));
        refused(&with_files(
            r#"[{"name":"a","size":0},{"name":"a","size":0}]"#,
        ));
    }
}
