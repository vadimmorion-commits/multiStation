//! Клиент SOCKS5 (RFC 1928) без сторонних крейтов: только `CONNECT` без пароля — этого достаточно для Tor.
//!
//! Имя хоста уходит прокси строкой (`ATYP=3`), узел его сам не разрешает: `.onion` иначе не открыть, а обычное имя
//! не попадает в DNS провайдера. IP-адрес уходит числом (разрешать там нечего).

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Прокси на этом компьютере отвечает сразу; дольше — значит, его нет.
const PROXY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocksError {
    /// До прокси не достучаться (Tor не запущен).
    Unreachable,
    /// По адресу отвечает не SOCKS5.
    NotSocks,
    /// Прокси требует пароль: такой не поддерживается.
    AuthRequired,
    /// Прокси не смог соединиться с адресом (код ответа SOCKS5).
    Refused(u8),
    /// Имя хоста пустое или длиннее 255 байт.
    BadTarget,
}

impl std::fmt::Display for SocksError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SocksError::Unreachable => write!(f, "the SOCKS proxy does not answer"),
            SocksError::NotSocks => write!(f, "the address does not answer as SOCKS5"),
            SocksError::AuthRequired => write!(f, "the SOCKS proxy requires a password"),
            SocksError::Refused(code) => {
                write!(f, "the proxy could not connect (SOCKS5 code {code})")
            }
            SocksError::BadTarget => write!(f, "bad target host name"),
        }
    }
}

async fn read_exact(stream: &mut TcpStream, buf: &mut [u8]) -> Result<(), SocksError> {
    stream
        .read_exact(buf)
        .await
        .map(|_| ())
        .map_err(|_| SocksError::NotSocks)
}

/// TCP до прокси и приветствие «без пароля».
async fn greet(proxy: SocketAddr) -> Result<TcpStream, SocksError> {
    let talk = async {
        let mut stream = TcpStream::connect(proxy)
            .await
            .map_err(|_| SocksError::Unreachable)?;
        stream
            .write_all(&[5, 1, 0])
            .await
            .map_err(|_| SocksError::NotSocks)?;
        let mut reply = [0u8; 2];
        read_exact(&mut stream, &mut reply).await?;
        match reply {
            [5, 0] => Ok(stream),
            [5, _] => Err(SocksError::AuthRequired),
            _ => Err(SocksError::NotSocks),
        }
    };
    tokio::time::timeout(PROXY_TIMEOUT, talk)
        .await
        .unwrap_or(Err(SocksError::Unreachable))
}

/// Отвечает ли по адресу SOCKS5 без пароля. Наружу через прокси ничего не уходит.
pub async fn probe(proxy: SocketAddr) -> Result<(), SocksError> {
    greet(proxy).await.map(|_| ())
}

fn connect_request(host: &str, port: u16) -> Result<Vec<u8>, SocksError> {
    let mut out = vec![5, 1, 0];
    match host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        Ok(IpAddr::V4(ip)) => {
            out.push(1);
            out.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            out.push(4);
            out.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            let len = u8::try_from(host.len()).map_err(|_| SocksError::BadTarget)?;
            if len == 0 {
                return Err(SocksError::BadTarget);
            }
            out.push(3);
            out.push(len);
            out.extend_from_slice(host.as_bytes());
        }
    }
    out.extend_from_slice(&port.to_be_bytes());
    Ok(out)
}

/// Соединение с `host:port` через прокси. Срок на само соединение (Tor строит цепочку долго) задаёт вызывающий.
pub async fn connect(proxy: SocketAddr, host: &str, port: u16) -> Result<TcpStream, SocksError> {
    let request = connect_request(host, port)?;
    let mut stream = greet(proxy).await?;
    stream
        .write_all(&request)
        .await
        .map_err(|_| SocksError::NotSocks)?;
    let mut head = [0u8; 4];
    read_exact(&mut stream, &mut head).await?;
    if head[0] != 5 {
        return Err(SocksError::NotSocks);
    }
    if head[1] != 0 {
        return Err(SocksError::Refused(head[1]));
    }
    // Адрес, с которого прокси соединился, не нужен, но его надо прочитать до данных.
    let skip = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut len = [0u8; 1];
            read_exact(&mut stream, &mut len).await?;
            len[0] as usize
        }
        _ => return Err(SocksError::NotSocks),
    };
    let mut rest = vec![0u8; skip + 2];
    read_exact(&mut stream, &mut rest).await?;
    Ok(stream)
}

/// Подставной SOCKS5 на loopback для тестов: настоящей сети и Tor в тестах нет.
#[cfg(test)]
pub(crate) mod fake {
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    /// Что прокси попросили: тип адреса, имя и порт.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Asked {
        pub atyp: u8,
        pub host: String,
        pub port: u16,
    }

    #[derive(Clone)]
    pub struct FakeSocks {
        pub addr: SocketAddr,
        pub asked: Arc<Mutex<Vec<Asked>>>,
    }

    /// `route(host)` — куда на loopback соединить; `None` — ответить «узел недоступен» (код 4).
    pub async fn start(
        route: impl Fn(&str) -> Option<SocketAddr> + Send + Sync + 'static,
    ) -> FakeSocks {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind socks");
        let addr = listener.local_addr().expect("socks addr");
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        let route = Arc::new(route);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let log = Arc::clone(&log);
                let route = Arc::clone(&route);
                tokio::spawn(async move {
                    let _ = serve(stream, log, route.as_ref()).await;
                });
            }
        });
        FakeSocks { addr, asked }
    }

    async fn serve(
        mut client: TcpStream,
        log: Arc<Mutex<Vec<Asked>>>,
        route: &(impl Fn(&str) -> Option<SocketAddr> + Send + Sync),
    ) -> std::io::Result<()> {
        let mut greeting = [0u8; 2];
        client.read_exact(&mut greeting).await?;
        let mut methods = vec![0u8; greeting[1] as usize];
        client.read_exact(&mut methods).await?;
        client.write_all(&[5, 0]).await?;
        let mut head = [0u8; 4];
        client.read_exact(&mut head).await?;
        let host = match head[3] {
            3 => {
                let mut len = [0u8; 1];
                client.read_exact(&mut len).await?;
                let mut name = vec![0u8; len[0] as usize];
                client.read_exact(&mut name).await?;
                String::from_utf8_lossy(&name).into_owned()
            }
            1 => {
                let mut ip = [0u8; 4];
                client.read_exact(&mut ip).await?;
                std::net::Ipv4Addr::from(ip).to_string()
            }
            _ => {
                let mut ip = [0u8; 16];
                client.read_exact(&mut ip).await?;
                std::net::Ipv6Addr::from(ip).to_string()
            }
        };
        let mut port = [0u8; 2];
        client.read_exact(&mut port).await?;
        log.lock().expect("log").push(Asked {
            atyp: head[3],
            host: host.clone(),
            port: u16::from_be_bytes(port),
        });
        let upstream = match route(&host) {
            Some(to) => TcpStream::connect(to).await.ok(),
            None => None,
        };
        let Some(mut upstream) = upstream else {
            client.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Ok(());
        };
        client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        tokio::io::copy_bidirectional(&mut client, &mut upstream).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn domain_name_goes_to_the_proxy_as_a_string() {
        let echo = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_addr = echo.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = echo.accept().await.unwrap();
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).await.unwrap();
            s.write_all(&buf).await.unwrap();
        });
        let proxy = fake::start(move |_| Some(echo_addr)).await;
        // Имя, которого не знает ни один DNS: соединиться можно только если его не разрешали локально.
        let mut stream = connect(proxy.addr, "no-such-host.onion", 80).await.unwrap();
        stream.write_all(b"ping").await.unwrap();
        let mut back = [0u8; 4];
        stream.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"ping");
        assert_eq!(
            proxy.asked.lock().unwrap().as_slice(),
            &[fake::Asked {
                atyp: 3,
                host: "no-such-host.onion".into(),
                port: 80
            }]
        );
    }

    #[test]
    fn ip_literals_go_as_numbers_and_bad_names_are_rejected() {
        assert_eq!(
            connect_request("127.0.0.1", 0x1234).unwrap(),
            [5, 1, 0, 1, 127, 0, 0, 1, 0x12, 0x34]
        );
        let v6 = connect_request("[200::1]", 80).unwrap();
        assert_eq!((v6[3], v6.len()), (4, 4 + 16 + 2));
        assert_eq!(connect_request("", 80), Err(SocksError::BadTarget));
        assert_eq!(
            connect_request(&"a".repeat(256), 80),
            Err(SocksError::BadTarget)
        );
    }

    #[tokio::test]
    async fn closed_port_wrong_server_password_and_refusal_are_told_apart() {
        // Порт занят и сразу освобождён: там никто не слушает.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = free.local_addr().unwrap();
        drop(free);
        assert_eq!(probe(closed).await, Err(SocksError::Unreachable));

        let answer = |bytes: &'static [u8]| async move {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = l.local_addr().unwrap();
            tokio::spawn(async move {
                let (mut s, _) = l.accept().await.unwrap();
                let mut greeting = [0u8; 3];
                let _ = s.read_exact(&mut greeting).await;
                let _ = s.write_all(bytes).await;
            });
            addr
        };
        assert_eq!(probe(answer(b"HT").await).await, Err(SocksError::NotSocks));
        assert_eq!(
            probe(answer(&[5, 0xff]).await).await,
            Err(SocksError::AuthRequired)
        );

        let proxy = fake::start(|_| None).await;
        assert!(probe(proxy.addr).await.is_ok());
        assert_eq!(
            connect(proxy.addr, "gone.onion", 80).await.err(),
            Some(SocksError::Refused(4))
        );
    }
}
