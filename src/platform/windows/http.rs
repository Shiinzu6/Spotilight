//! HTTPS via WinHTTP : aucune redirection suivie, délais courts, réponses bornées.
use crate::ui::wide;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

pub const MAX_REPLY: usize = 8_000_000;
pub enum Failure {
    Network,
    TooLarge,
}
pub struct Reply {
    pub status: u32,
    pub body: Vec<u8>,
    /// En-tête brut, lu uniquement sur une réponse 429.
    pub retry_after: Option<Vec<u16>>,
    /// En-tête Location, lu uniquement sur une réponse 3xx.
    pub location: Option<String>,
}

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Option<Self> {
        (!p.is_null()).then_some(Self(p))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn retry_after(request: *mut c_void) -> Option<Vec<u16>> {
    let mut buffer = [0u16; 128];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_RETRY_AFTER,
            null(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
            null_mut(),
        )
    };
    if ok == 0 || bytes % 2 != 0 {
        return None;
    }
    buffer.get(..bytes as usize / 2).map(<[u16]>::to_vec)
}

/// En-tête Location, de longueur libre : les adresses signées sont longues.
fn location(request: *mut c_void) -> Option<String> {
    let mut bytes = 0u32;
    let query = |buffer: *mut c_void, bytes: &mut u32| unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_LOCATION,
            null(),
            buffer,
            bytes,
            null_mut(),
        )
    };
    // Premier appel sans tampon : Windows donne la taille, zéro final compris.
    query(null_mut(), &mut bytes);
    if !(2..=65536).contains(&bytes) {
        return None;
    }
    let mut buffer = vec![0u16; bytes.div_ceil(2) as usize];
    if query(buffer.as_mut_ptr().cast(), &mut bytes) == 0 {
        return None;
    }
    String::from_utf16(buffer.get(..bytes as usize / 2)?).ok()
}

pub fn request(
    host: &str,
    method: &str,
    path: &str,
    headers: &str,
    post: &str,
    sent: impl FnOnce(),
) -> Result<Reply, Failure> {
    exchange(host, method, path, headers, post, sent, MAX_REPLY, None)
}

/// GET d'un fichier d'au plus `max` octets, cinq minutes au plus, sans suivre de
/// redirection. `progress` reçoit le nombre d'octets déjà reçus.
pub fn download(
    host: &str,
    path: &str,
    max: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<Reply, Failure> {
    let end = Instant::now() + Duration::from_secs(300);
    let headers = "Accept: */*\r\n";
    exchange(
        host,
        "GET",
        path,
        headers,
        "",
        || {},
        max,
        Some((end, progress)),
    )
}

/// `long` : heure limite et suivi d'un téléchargement.
#[allow(clippy::too_many_arguments)]
fn exchange(
    host: &str,
    method: &str,
    path: &str,
    headers: &str,
    post: &str,
    sent: impl FnOnce(),
    max: usize,
    mut long: Option<(Instant, &mut dyn FnMut(usize))>,
) -> Result<Reply, Failure> {
    let mut data = Vec::new();
    let mut status = 0u32;
    let mut retry = None;
    let mut target = None;
    let handle = |p| Handle::new(p).ok_or(Failure::Network);
    unsafe {
        let s = handle(WinHttpOpen(
            wide(concat!("Sillage/", env!("CARGO_PKG_VERSION"))).as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(s.0, 5000, 7000, 10000, 15000);
        let c = handle(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
        let r = handle(WinHttpOpenRequest(
            c.0,
            wide(method).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        let n = post.len() as u32;
        let body = if post.is_empty() {
            null()
        } else {
            post.as_ptr().cast()
        };
        let mut size = 4;
        if WinHttpSetOption(
            r.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(r.0, wide(headers).as_ptr(), u32::MAX, body, n, n, 0) == 0
        {
            return Err(Failure::Network);
        }
        sent();
        if WinHttpReceiveResponse(r.0, null_mut()) == 0
            || WinHttpQueryHeaders(
                r.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut size,
                null_mut(),
            ) == 0
        {
            return Err(Failure::Network);
        }
        if status == 429 {
            retry = retry_after(r.0);
        }
        if (300..400).contains(&status) {
            target = location(r.0);
        }
        let mut buf = [0u8; 16384];
        loop {
            let mut n = 0;
            let mut wanted = buf.len() as u32;
            if let Some((end, _)) = &long {
                // Attend au plus 15 s les premiers octets et ne lit qu'eux, pour
                // revenir souvent contrôler l'heure limite.
                let mut ready = 0;
                if Instant::now() >= *end || WinHttpQueryDataAvailable(r.0, &mut ready) == 0 {
                    return Err(Failure::Network);
                }
                if ready == 0 {
                    break;
                }
                wanted = wanted.min(ready);
            }
            if WinHttpReadData(r.0, buf.as_mut_ptr().cast(), wanted, &mut n) == 0 {
                return Err(Failure::Network);
            }
            if n == 0 {
                break;
            }
            if data.len() + n as usize > max {
                return Err(Failure::TooLarge);
            }
            data.extend_from_slice(&buf[..n as usize]);
            if let Some((_, progress)) = &mut long {
                progress(data.len());
            }
        }
    }
    Ok(Reply {
        status,
        body: data,
        retry_after: retry,
        location: target,
    })
}

// Une session et une connexion réutilisables par thread, jamais partagées.
#[derive(Default)]
pub struct Images {
    connection: Option<(String, Handle)>,
    session: Option<Handle>,
}

impl Images {
    fn connect(&mut self, host: &str) -> Option<&Handle> {
        if self
            .connection
            .as_ref()
            .is_none_or(|(name, _)| name != host)
        {
            unsafe {
                if self.session.is_none() {
                    let session = Handle::new(WinHttpOpen(
                        wide(concat!("Sillage/", env!("CARGO_PKG_VERSION"))).as_ptr(),
                        WINHTTP_ACCESS_TYPE_NO_PROXY,
                        null(),
                        null(),
                        0,
                    ))?;
                    WinHttpSetTimeouts(session.0, 3000, 3000, 3000, 4000);
                    self.session = Some(session);
                }
                let handle = Handle::new(WinHttpConnect(
                    self.session.as_ref()?.0,
                    wide(host).as_ptr(),
                    443,
                    0,
                ))?;
                self.connection = Some((host.to_owned(), handle));
            }
        }
        Some(&self.connection.as_ref()?.1)
    }

    pub fn get(
        &mut self,
        host: &str,
        resource: &str,
        max: usize,
        current: &dyn Fn() -> bool,
    ) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        unsafe {
            let c = self.connect(host)?;
            let r = Handle::new(WinHttpOpenRequest(
                c.0,
                null(),
                wide(&format!("/{resource}")).as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(
                r.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                4,
            ) == 0
                || !current()
                || WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(r.0, null_mut()) == 0
            {
                return None;
            }
            let mut buf = [0u8; 16384];
            loop {
                if !current() {
                    return None;
                }
                let mut n = 0;
                if WinHttpReadData(r.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                    return None;
                }
                if n == 0 {
                    break;
                }
                if bytes.len() + n as usize > max {
                    return None;
                }
                bytes.extend_from_slice(&buf[..n as usize]);
            }
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };
    #[test]
    fn quota_and_location_headers_through_winhttp() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let worker = thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut input = Vec::new();
            while !input.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                input.push(byte[0]);
                assert!(input.len() < 16384);
            }
            let target = format!("https://example.com/{}", "a".repeat(3000));
            client.write_all(format!("HTTP/1.1 429 Too Many Requests\r\nRetry-After: 57968\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).unwrap();
        });
        unsafe {
            let s = Handle::new(WinHttpOpen(
                wide("Spotilight test").as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                null(),
                null(),
                0,
            ))
            .unwrap();
            WinHttpSetTimeouts(s.0, 3000, 3000, 3000, 3000);
            let c = Handle::new(WinHttpConnect(s.0, wide("127.0.0.1").as_ptr(), port, 0)).unwrap();
            let r = Handle::new(WinHttpOpenRequest(
                c.0,
                wide("GET").as_ptr(),
                wide("/").as_ptr(),
                null(),
                null(),
                null(),
                0,
            ))
            .unwrap();
            assert_ne!(WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0), 0);
            assert_ne!(WinHttpReceiveResponse(r.0, null_mut()), 0);
            assert_eq!(
                crate::account::parse_retry_after(&retry_after(r.0).unwrap()),
                Some(57968)
            );
            let target = location(r.0).unwrap();
            assert!(target.starts_with("https://example.com/a") && target.len() == 3020);
        }
        worker.join().unwrap();
    }
}
