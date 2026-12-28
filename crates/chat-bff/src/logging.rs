use tracing_subscriber::EnvFilter;

use crate::config::LogFormat;

/// rmcp logs each failed attempt to connect as an error, and mcp.rs says when a server goes.
const DEFAULT: &str = "rmcp=off,info";

/// Logs to stdout; `RUST_LOG` overrides the level.
pub fn init(format: LogFormat) {
    let env = std::env::var("RUST_LOG").ok();
    let filter = filter_for(env.as_deref());
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    match format {
        LogFormat::Json => builder.json().init(),
        LogFormat::Pretty => builder.init(),
    }
}

/// The filter for the `RUST_LOG` value, falling back to the default when it is
/// unset or does not parse.
fn filter_for(value: Option<&str>) -> EnvFilter {
    value.map_or_else(
        || EnvFilter::new(DEFAULT),
        |value| EnvFilter::try_new(value).unwrap_or_else(|_| EnvFilter::new(DEFAULT)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_for_falls_back_to_info_when_unset_or_invalid() {
        assert_eq!(format!("{}", filter_for(None)), DEFAULT);
        assert_eq!(format!("{}", filter_for(Some("foo=notalevel"))), DEFAULT);
    }

    #[test]
    fn filter_for_keeps_a_valid_value() {
        assert_eq!(format!("{}", filter_for(Some("debug"))), "debug");
        assert_eq!(
            format!("{}", filter_for(Some("chat_bff=trace"))),
            "chat_bff=trace"
        );
    }

    #[test]
    fn filter_for_keeps_an_empty_value_empty() {
        // A set-but-empty `RUST_LOG` parses, so it does not fall back to `info`.
        assert_eq!(format!("{}", filter_for(Some(""))), "");
    }
}
