//! Talking to other computers.

use std::{net::IpAddr, sync::LazyLock, time::Duration};

use reqwest::{Client, Response, StatusCode, Url, header, redirect::Policy};

use crate::{
    error::{Error, Result},
    system::VERSION,
};

pub static AGENT: LazyLock<String> =
    LazyLock::new(|| format!("Listenarr/{VERSION} (+https://github.com/BestYohman/Listenarr)"));

fn build(policy: Policy) -> reqwest::ClientBuilder {
    Client::builder()
        .user_agent(AGENT.as_str())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .pool_idle_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(2)
        .redirect(policy)
}

/// For addresses that are set by an administrator.
pub static CLIENT: LazyLock<Client> =
    LazyLock::new(|| build(Policy::limited(5)).build().unwrap_or_default());

/// Where a new address says something, such as a torrent that is a magnet link.
pub static STAY: LazyLock<Client> =
    LazyLock::new(|| build(Policy::none()).build().unwrap_or_default());

/// What went wrong, without the address, which can have a key in it.
pub fn explain(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return "It took too long to answer.".to_owned();
    }
    if error.is_connect() {
        return "It could not be reached.".to_owned();
    }
    if let Some(status) = error.status() {
        return explain_status(status);
    }
    if error.is_decode() {
        return "It answered with something that cannot be understood.".to_owned();
    }
    let mut source = std::error::Error::source(error);
    let mut text = "The request failed".to_owned();
    while let Some(cause) = source {
        text = cause.to_string();
        source = cause.source();
    }
    hide_keys(&text)
}

pub fn explain_status(status: StatusCode) -> String {
    match status.as_u16() {
        401 | 403 => format!("It refused the key or password (HTTP {}).", status.as_u16()),
        404 => "There is nothing at this address (HTTP 404).".to_owned(),
        429 => "It was asked too often (HTTP 429).".to_owned(),
        500..=599 => format!("It has a problem of its own (HTTP {}).", status.as_u16()),
        code => format!("It answered with HTTP {code}."),
    }
}

/// Takes the values of keys and passwords out of a text before it goes to the log or a page.
pub fn hide_keys(text: &str) -> String {
    static KEY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b((?:api[_-]?key|token|access_token|password|passwd|passkey|torrent_pass|authkey|r|mam_id|user|secret)=)[^&\s]+",
        )
        .unwrap()
    });
    KEY.replace_all(text, "${1}hidden").into_owned()
}

/// How long the other side asks to wait.
pub fn retry_after(response: &Response) -> Option<Duration> {
    let value = response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim();
    if let Ok(seconds) = value.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let at =
        time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822).ok()?;
    Duration::try_from(at - time::OffsetDateTime::now_utc()).ok()
}

/// The whole answer, but never more than `most` bytes.
pub async fn read(mut response: Response, most: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(part) = response.chunk().await? {
        if bytes.len() + part.len() > most {
            return Err(Error::bad("The answer is too large."));
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || a == 0
                || a >= 240
                || a == 100 && (64..128).contains(&b)
                || a == 198 && (18..20).contains(&b))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || first & 0xFE00 == 0xFC00
                || first & 0xFFC0 == 0xFE80)
        }
    }
}

/// For addresses that came from somewhere else, such as covers: never to this computer or the home network.
pub async fn get_public(address: &str) -> Result<Response> {
    let mut url = Url::parse(address).map_err(|_| Error::bad("The address is not complete."))?;
    for _ in 0..5 {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::bad("Only web addresses can be opened."));
        }
        let host = url
            .host_str()
            .unwrap_or_default()
            .trim_matches(['[', ']'])
            .to_owned();
        let port = url.port_or_known_default().unwrap_or(443);
        let addresses: Vec<_> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|_| Error::bad("It could not be reached."))?
            .collect();
        if addresses.is_empty() || !addresses.iter().all(|address| is_public(address.ip())) {
            return Err(Error::bad("This address is not on the internet."));
        }
        // Connects to what was just checked, and does not look the name up again.
        let client = build(Policy::none())
            .resolve_to_addrs(&host, &addresses)
            .build()?;
        let response = client.get(url.clone()).send().await?;
        if !response.status().is_redirection() {
            return Ok(response.error_for_status()?);
        }
        let next = response
            .headers()
            .get(header::LOCATION)
            .and_then(|next| next.to_str().ok())
            .unwrap_or_default();
        url = url
            .join(next)
            .map_err(|_| Error::bad("It leads nowhere."))?;
    }
    Err(Error::bad(
        "It leads from one address to another without end.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_home_network() {
        for (address, expected) in [
            ("8.8.8.8", true),
            ("192.168.1.2", false),
            ("10.0.0.1", false),
            ("127.0.0.1", false),
            ("169.254.1.1", false),
            ("100.100.1.1", false),
            ("::1", false),
            ("fd00::1", false),
            ("::ffff:192.168.1.1", false),
            ("2606:4700::1111", true),
        ] {
            assert_eq!(is_public(address.parse().unwrap()), expected, "{address}");
        }
    }

    #[test]
    fn hides_keys() {
        assert_eq!(
            hide_keys("error for https://x.org/api?t=search&apikey=abc123&q=dune"),
            "error for https://x.org/api?t=search&apikey=hidden&q=dune"
        );
    }
}
