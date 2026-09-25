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
    pub fn as_string(&self) -> String {
        match self {
            Response::Value(v) => format!("Value: {}", v),
            Response::Ok => String::from("OK"),
            Response::NotFound => String::from("NOT FOUND"),
        }
    }
}
