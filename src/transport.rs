//! Minimal HTTP/1.1 client. Plain TCP always; TLS via the pure-Rust
//! `rustls` + `rustls-rustcrypto` provider when built with `--features https`
//! (rustls's `ring`/`aws-lc` providers ship ARMv7 asm and cannot run on ARMv6).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub struct Endpoint {
    https: bool,
    host: String,
    port: u16,
    prefix: String,
}

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

impl Endpoint {
    pub fn parse(url: &str) -> Result<Endpoint, String> {
        let url = url.trim().trim_end_matches('/');
        let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err("URL must start with http:// or https://".into());
        };
        let (authority, prefix) = match rest.find('/') {
            Some(i) => (&rest[..i], rest[i..].trim_end_matches('/').to_string()),
            None => (rest, String::new()),
        };
        if authority.is_empty() {
            return Err("URL has no host".into());
        }
        let default_port = if https { 443 } else { 80 };
        let (host, port) = split_host_port(authority, default_port)?;
        Ok(Endpoint {
            https,
            host,
            port,
            prefix,
        })
    }

    fn path(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{}", self.prefix, path)
        } else {
            format!("{}/{}", self.prefix, path)
        }
    }

    fn host_header(&self) -> String {
        let default = if self.https { 443 } else { 80 };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        api_key: Option<&str>,
        body: Option<(&str, &[u8])>,
    ) -> Result<Response, String> {
        let tcp = TcpStream::connect((self.host.as_str(), self.port))
            .map_err(|e| format!("connect {}:{}: {e}", self.host, self.port))?;
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(60)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(30)));
        let _ = tcp.set_nodelay(true);

        let mut stream: Box<dyn ReadWrite> = if self.https {
            #[cfg(feature = "https")]
            {
                Box::new(tls_wrap(tcp, &self.host)?)
            }
            #[cfg(not(feature = "https"))]
            {
                let _ = tcp;
                return Err("HTTPS requested but built without --features https".into());
            }
        } else {
            Box::new(tcp)
        };

        let mut head = String::new();
        head.push_str(&format!("{method} {} HTTP/1.1\r\n", self.path(path)));
        head.push_str(&format!("Host: {}\r\n", self.host_header()));
        head.push_str("Connection: close\r\n");
        head.push_str("User-Agent: immich-pi-frame\r\n");
        head.push_str("Accept: */*\r\n");
        if let Some(k) = api_key {
            head.push_str(&format!("x-api-key: {k}\r\n"));
        }
        if let Some((ctype, body)) = body {
            head.push_str(&format!("Content-Type: {ctype}\r\n"));
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        head.push_str("\r\n");

        stream
            .write_all(head.as_bytes())
            .map_err(|e| format!("write request: {e}"))?;
        if let Some((_, body)) = body {
            stream
                .write_all(body)
                .map_err(|e| format!("write body: {e}"))?;
        }
        stream.flush().map_err(|e| format!("flush: {e}"))?;

        let mut reader = BufReader::new(stream);
        read_response(&mut reader)
    }
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16), String> {
    if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal: [::1]:port
        let end = rest.find(']').ok_or("unterminated IPv6 literal")?;
        let host = rest[..end].to_string();
        let after = &rest[end + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse().map_err(|_| "bad port".to_string())?
        } else {
            default_port
        };
        return Ok((host, port));
    }
    match authority.rsplit_once(':') {
        Some((h, p)) => {
            let port = p.parse().map_err(|_| format!("bad port in {authority:?}"))?;
            Ok((h.to_string(), port))
        }
        None => Ok((authority.to_string(), default_port)),
    }
}

fn read_response<R: BufRead>(reader: &mut R) -> Result<Response, String> {
    let status_line = read_line(reader)?;
    let status = parse_status(&status_line).ok_or("malformed HTTP status line")?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    loop {
        let line = read_line(reader)?;
        if line.is_empty() {
            break;
        }
        if let Some(colon) = line.iter().position(|&b| b == b':') {
            let name = String::from_utf8_lossy(&line[..colon]).trim().to_ascii_lowercase();
            let value = String::from_utf8_lossy(&line[colon + 1..]).trim().to_string();
            match name.as_str() {
                "content-length" => content_length = value.parse().ok(),
                "transfer-encoding" if value.to_ascii_lowercase().contains("chunked") => {
                    chunked = true
                }
                _ => {}
            }
        }
    }

    let body = if chunked {
        read_chunked(reader)?
    } else if let Some(n) = content_length {
        let mut buf = vec![0u8; n];
        reader
            .read_exact(&mut buf)
            .map_err(|e| format!("read body ({n}): {e}"))?;
        buf
    } else {
        let mut buf = Vec::new();
        reader
            .read_to_end(&mut buf)
            .map_err(|e| format!("read body to EOF: {e}"))?;
        buf
    };

    Ok(Response { status, body })
}

fn read_line<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let n = reader
        .read_until(b'\n', &mut buf)
        .map_err(|e| format!("read line: {e}"))?;
    if n == 0 {
        return Ok(Vec::new());
    }
    while matches!(buf.last(), Some(b'\n') | Some(b'\r')) {
        buf.pop();
    }
    Ok(buf)
}

fn parse_status(line: &[u8]) -> Option<u16> {
    let s = String::from_utf8_lossy(line);
    let mut parts = s.split_whitespace();
    let _version = parts.next()?;
    parts.next()?.parse().ok()
}

fn read_chunked<R: BufRead>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line = read_line(reader)?;
        let size_str = String::from_utf8_lossy(&line);
        let size_str = size_str.split(';').next().unwrap_or("").trim().to_string();
        let size = usize::from_str_radix(&size_str, 16)
            .map_err(|_| format!("bad chunk size {size_str:?}"))?;
        if size == 0 {
            // consume optional trailers until blank line
            loop {
                let l = read_line(reader)?;
                if l.is_empty() {
                    break;
                }
            }
            break;
        }
        let mut buf = vec![0u8; size];
        reader
            .read_exact(&mut buf)
            .map_err(|e| format!("read chunk: {e}"))?;
        out.extend_from_slice(&buf);
        let mut crlf = [0u8; 2];
        reader
            .read_exact(&mut crlf)
            .map_err(|e| format!("read chunk CRLF: {e}"))?;
    }
    Ok(out)
}

#[cfg(feature = "https")]
fn tls_wrap(tcp: TcpStream, host: &str) -> Result<rustls::StreamOwned<rustls::ClientConnection, TcpStream>, String> {
    use std::sync::{Arc, OnceLock};

    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    let cfg = CFG
        .get_or_init(|| {
            let provider = Arc::new(rustls_rustcrypto::provider());
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            // Optional private/self-signed CA bundle for LAN instances.
            if let Ok(path) = std::env::var("IMMICH_CA_FILE") {
                match std::fs::read(&path) {
                    Ok(data) => {
                        for cert in rustls_pemfile::certs(&mut &data[..]).flatten() {
                            let _ = roots.add(cert);
                        }
                    }
                    Err(e) => eprintln!("warning: cannot read IMMICH_CA_FILE {path}: {e}"),
                }
            }
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("rustls default protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone();

    let server_name = rustls_pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| format!("invalid TLS server name {host:?}: {e}"))?;
    let conn = rustls::ClientConnection::new(cfg, server_name)
        .map_err(|e| format!("TLS handshake setup: {e}"))?;
    Ok(rustls::StreamOwned::new(conn, tcp))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;

    #[test]
    fn parses_endpoints() {
        let e = Endpoint::parse("http://10.0.0.2:2283/").unwrap();
        assert_eq!((e.https, e.host.as_str(), e.port), (false, "10.0.0.2", 2283));
        assert_eq!(e.prefix, "");

        let e = Endpoint::parse("https://photos.example.com").unwrap();
        assert_eq!((e.https, e.port), (true, 443));

        let e = Endpoint::parse("https://host:8443/immich/").unwrap();
        assert_eq!((e.port, e.prefix.as_str()), (8443, "/immich"));

        assert!(Endpoint::parse("ftp://x").is_err());
        assert!(Endpoint::parse("example.com").is_err());
    }

    #[test]
    fn path_prefixing() {
        let e = Endpoint::parse("http://h:1/api").unwrap();
        assert_eq!(e.path("/assets/x"), "/api/assets/x");
    }

    #[test]
    fn parses_content_length_response() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        let mut r = Cursor::new(&raw[..]);
        let resp = read_response(&mut r).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, b"hello");
    }

    #[test]
    fn parses_chunked_response() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let mut r = Cursor::new(&raw[..]);
        let resp = read_response(&mut r).unwrap();
        assert_eq!(resp.body, b"hello world");
    }

    #[test]
    fn plain_http_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 1024];
            loop {
                let n = s.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi")
                .unwrap();
        });

        let ep = Endpoint::parse(&format!("http://127.0.0.1:{}", addr.port())).unwrap();
        let resp = ep.request("GET", "/api/x", Some("key"), None).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, b"hi");
        server.join().unwrap();
    }
}
