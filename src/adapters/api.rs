use std::ffi::OsString;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::runtime::{Backend, Runtime};

pub(crate) const NAME: &str = "apiwiz_get";
const MAX_URL_BYTES: usize = 2_048;
const MAX_BODY_BYTES: usize = 65_536;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    /// Full URL previously configured by the operator. Additional parameters are unavailable.
    #[schemars(length(min = 1, max = 2048))]
    url: String,
}

#[derive(Debug, Deserialize, JsonSchema, Serialize)]
struct GetResult {
    status: u16,
    /// Text preview. Binary response data can appear as replacement characters.
    body: String,
    body_bytes: usize,
    elapsed_ms: u64,
    truncated: bool,
}

pub(crate) fn tool() -> Tool {
    super::tool::<GetInput, GetResult>(
        NAME,
        "Read an approved HTTP endpoint",
        "Send a GET through ApiWiz to an exact URL configured by the operator. Returns status and up to 64 KiB of text. Redirects are not followed. No custom headers, body or credentials are accepted.",
        true,
    )
    .with_annotations(rmcp::model::ToolAnnotations::from_raw(
        None,
        Some(true),
        None,
        None,
        Some(true),
    ))
}

pub(crate) fn validate_url(candidate: &str) -> Result<(), String> {
    const ERROR: &str = "Use a complete HTTP or HTTPS URL with a host and without credentials, fragments, whitespace or template variables.";
    if candidate.len() > MAX_URL_BYTES
        || candidate
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '{' | '}'))
    {
        return Err(ERROR.into());
    }

    // Require an explicit authority. The WHATWG URL parser otherwise accepts recovery forms
    // such as http:example.com and can reinterpret slashes in malformed addresses.
    let (scheme, rest) = candidate.split_once("://").ok_or(ERROR)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(ERROR.into());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(ERROR.into());
    }
    let url = Url::parse(candidate).map_err(|_| ERROR)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(ERROR.into());
    }
    Ok(())
}

pub(crate) async fn run(
    runtime: &Runtime,
    arguments: Value,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let GetInput { url } = super::input(arguments)?;
    validate_url(&url)?;
    if !runtime.api_urls().contains(&url) {
        return Err("This URL has not been approved by the McpWiz operator.".into());
    }
    let args: Vec<OsString> = [
        "request".into(),
        "GET".into(),
        url.into(),
        "--timeout".into(),
        "15".into(),
        "--max-body-bytes".into(),
        MAX_BODY_BYTES.to_string().into(),
        "--json".into(),
    ]
    .into();
    // Keep diagnostics from the HTTP program out of tool results. The fixed output schema
    // also omits headers and the binary response payload.
    let response = runtime.run(Backend::Api, &args, cancel.clone()).await;
    let response = response.map_err(|_| {
        if cancel.is_cancelled() {
            "ApiWiz request cancelled."
        } else {
            "ApiWiz could not complete the approved GET. Check the backend with wiz_status and verify the endpoint."
        }
    })?;
    super::output(parse(&response.stdout)?)
}

fn parse(bytes: &[u8]) -> Result<GetResult, String> {
    let result: GetResult = serde_json::from_slice(bytes)
        .map_err(|_| "ApiWiz returned an unexpected response envelope.")?;
    // A non-UTF-8 byte is represented by at most three UTF-8 bytes after lossy conversion.
    if !(100..600).contains(&result.status)
        || result.body_bytes > MAX_BODY_BYTES
        || result.body.len() > MAX_BODY_BYTES * 3
    {
        return Err("ApiWiz exceeded its expected HTTP response bounds.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_exact_http_urls_with_explicit_authorities() {
        for url in [
            "https://example.test/health?view=short",
            "http://127.0.0.1:8080/health",
            "http://[::1]:8080/health",
        ] {
            assert!(validate_url(url).is_ok(), "{url}");
        }
        for url in [
            "",
            "https:example.test",
            "http:/example.test/?other=https://example.test/",
            "http:///example.test",
            "http://example.test/a#part",
            "ftp://example.test/",
            "https://@example.test/",
            "https://name:password@example.test/",
            "https://example.test/\\foo",
            "https://example.test/\nabc",
            "https://example.test/{{SECRET}}",
        ] {
            assert!(validate_url(url).is_err(), "{url}");
        }
        assert!(
            super::super::input::<GetInput>(json!({
                "url": "https://example.test/",
                "headers": {"authorization":"private"}
            }))
            .is_err()
        );
    }

    #[test]
    fn keeps_only_the_bounded_result_fields() {
        let value = json!({
            "status": 302,
            "body": "See another page",
            "body_bytes": 16,
            "elapsed_ms": 3,
            "truncated": false,
            "url": "https://example.test/",
            "headers": [{"name": "set-cookie", "value": "private"}],
            "body_base64": "private"
        });
        let result = parse(value.to_string().as_bytes()).unwrap();
        let mapped = super::super::output(result).unwrap();
        assert_eq!(mapped["status"], 302);
        assert!(mapped.get("headers").is_none());
        assert!(mapped.get("body_base64").is_none());
    }
}
