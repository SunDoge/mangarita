use crate::Error;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomHeader {
    pub name: String,
    pub value: Zeroizing<String>,
}

pub fn validate_headers(headers: &[CustomHeader]) -> Result<(), Error> {
    header_map(headers).map(drop)
}

pub(crate) fn header_map(headers: &[CustomHeader]) -> Result<HeaderMap, Error> {
    let mut map = HeaderMap::new();
    for (index, header) in headers.iter().enumerate() {
        let invalid = |reason| Error::Header {
            row: index + 1,
            reason,
        };
        let name = HeaderName::from_bytes(header.name.as_bytes())
            .map_err(|_| invalid("名称无效，请使用英文请求头名称"))?;
        if matches!(
            name.as_str(),
            "authorization"
                | "x-api-key"
                | "anthropic-version"
                | "host"
                | "content-type"
                | "content-length"
                | "content-encoding"
                | "transfer-encoding"
                | "connection"
                | "proxy-authorization"
                | "proxy-connection"
                | "upgrade"
                | "te"
                | "trailer"
                | "keep-alive"
                | "accept-encoding"
                | "cookie"
                | "expect"
        ) {
            return Err(invalid("此名称由客户端保留"));
        }
        if map.contains_key(&name) {
            return Err(invalid("名称重复"));
        }
        let raw = header.value.as_str();
        if raw.trim().is_empty()
            || raw.trim() != raw
            || !raw.is_ascii()
            || raw.chars().any(char::is_control)
        {
            return Err(invalid("请填写单行、可打印的英文或数字等 ASCII 字符"));
        }
        let mut value = HeaderValue::from_str(raw).map_err(|_| invalid("值无效"))?;
        value.set_sensitive(true);
        map.try_insert(name, value)
            .map_err(|_| invalid("请求头过多"))?;
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn header(name: &str, value: &str) -> CustomHeader {
        CustomHeader {
            name: name.into(),
            value: Zeroizing::new(value.into()),
        }
    }
    #[test]
    fn rejects_invalid_reserved_and_duplicate_headers_without_echoing_values() {
        for name in [
            "",
            "bad name",
            "HOST",
            "Authorization",
            "x-API-Key",
            "Content-Type",
            "anthropic-version",
            "Transfer-Encoding",
        ] {
            assert!(validate_headers(&[header(name, "test")]).is_err());
        }
        for value in ["", "  ", "hidden\r\nx-fake: abc", "hidden\0"] {
            let error = validate_headers(&[header("X-Test", value)]).unwrap_err();
            assert!(!error.to_string().contains("hidden"));
        }
        let a = header("X-Test", "private value");
        assert!(header_map(std::slice::from_ref(&a)).unwrap()["x-test"].is_sensitive());
        assert!(validate_headers(&[a, header("x-test", "other")]).is_err());
    }
}
