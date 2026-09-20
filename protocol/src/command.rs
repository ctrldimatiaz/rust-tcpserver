#[derive(Debug, PartialEq)]
// Available commands across the protocol
pub enum Command {
    Get(String),
    Set(String, String),
    Delete(String),
}

#[derive(Debug)]
// Available responses across the protocol
pub enum Response {
    Value(String),
    Ok,
    NotFound,
}

impl Response {
    // Terminated with `\n`: the wire format is newline-delimited, and callers on both
    // ends read a full response with `read_line`.
    pub fn as_bytes(&self) -> Vec<u8> {
        let text = match self {
            Response::Value(v) => v.as_str(),
            Response::Ok => "OK",
            Response::NotFound => "NOT FOUND",
        };

        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'\n');
        bytes
    }
}
