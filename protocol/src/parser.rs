use crate::{Command, ParseError};

// Common command parser function across the protocol.
pub fn parse_command(input: &str) -> Result<Command, ParseError> {
    let mut fields = input.split_whitespace();

    match fields.next() {
        Some("GET") => {
            let key = fields.next().ok_or(ParseError::MissingArgument)?;

            Ok(Command::Get(key.to_string()))
        }
        Some("SET") => {
            let key = fields.next().ok_or(ParseError::MissingArgument)?;
            let value = fields.next().ok_or(ParseError::MissingArgument)?;

            Ok(Command::Set(key.to_string(), value.to_string()))
        }
        Some("DELETE") => {
            let key = fields.next().ok_or(ParseError::MissingArgument)?;

            Ok(Command::Delete(key.to_string()))
        }
        _ => Err(ParseError::InvalidCommand),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_with_key_returns_get_command() {
        assert_eq!(
            parse_command("GET foo"),
            Ok(Command::Get("foo".to_string()))
        );
    }

    #[test]
    fn get_without_key_returns_missing_argument() {
        assert_eq!(parse_command("GET"), Err(ParseError::MissingArgument));
    }

    #[test]
    fn get_ignores_extra_arguments() {
        assert_eq!(
            parse_command("GET foo bar"),
            Ok(Command::Get("foo".to_string()))
        );
    }

    #[test]
    fn set_with_key_and_value_returns_set_command() {
        assert_eq!(
            parse_command("SET foo bar"),
            Ok(Command::Set("foo".to_string(), "bar".to_string()))
        );
    }

    #[test]
    fn set_without_value_returns_missing_argument() {
        assert_eq!(parse_command("SET foo"), Err(ParseError::MissingArgument));
    }

    #[test]
    fn set_without_any_arguments_returns_missing_argument() {
        assert_eq!(parse_command("SET"), Err(ParseError::MissingArgument));
    }

    #[test]
    fn set_ignores_extra_arguments() {
        assert_eq!(
            parse_command("SET foo bar baz"),
            Ok(Command::Set("foo".to_string(), "bar".to_string()))
        );
    }

    #[test]
    fn delete_with_key_returns_delete_command() {
        assert_eq!(
            parse_command("DELETE foo"),
            Ok(Command::Delete("foo".to_string()))
        );
    }

    #[test]
    fn delete_without_key_returns_missing_argument() {
        assert_eq!(parse_command("DELETE"), Err(ParseError::MissingArgument));
    }

    #[test]
    fn unknown_command_returns_invalid_command() {
        assert_eq!(parse_command("FOOBAR foo"), Err(ParseError::InvalidCommand));
    }

    #[test]
    fn empty_input_returns_invalid_command() {
        assert_eq!(parse_command(""), Err(ParseError::InvalidCommand));
    }

    #[test]
    fn whitespace_only_input_returns_invalid_command() {
        assert_eq!(parse_command("   "), Err(ParseError::InvalidCommand));
    }

    #[test]
    fn command_is_case_sensitive() {
        assert_eq!(parse_command("get foo"), Err(ParseError::InvalidCommand));
    }

    #[test]
    fn extra_whitespace_between_fields_is_handled() {
        assert_eq!(
            parse_command("SET   foo    bar"),
            Ok(Command::Set("foo".to_string(), "bar".to_string()))
        );
    }
}
