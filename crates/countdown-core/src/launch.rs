//! Command line arguments.

/// Returns the value of `--port N`. Other arguments, `--no-browser` included, are ignored.
pub fn port(args: impl IntoIterator<Item = String>) -> Result<Option<u16>, String> {
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg != "--port" {
            continue;
        }
        let value = args.next().ok_or("--port needs a number")?;
        return match value.parse::<u16>() {
            Ok(port) if port > 0 => Ok(Some(port)),
            _ => Err(format!(
                "--port needs a number from 1 to 65535, not {value:?}"
            )),
        };
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Option<u16>, String> {
        port(args.iter().map(ToString::to_string))
    }

    #[test]
    fn reads_the_port_and_ignores_the_rest() {
        assert_eq!(parse(&["app.exe"]), Ok(None));
        assert_eq!(parse(&["app.exe", "--no-browser", "--what"]), Ok(None));
        assert_eq!(
            parse(&["app.exe", "--no-browser", "--port", "5123"]),
            Ok(Some(5123))
        );
        for bad in [&["--port"][..], &["--port", "0"], &["--port", "70000"]] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
