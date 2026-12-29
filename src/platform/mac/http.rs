//! HTTPS via NSURLSession : proxy du système, aucune redirection suivie, réponses bornées.
use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, AllocAnyThread, DefinedClass,
};
use objc2_foundation::*;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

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

struct State {
    max: usize,
    body: Vec<u8>,
    too_large: bool,
    received: Arc<AtomicUsize>,
    done: Option<Sender<Result<Reply, Failure>>>,
}
struct Transfer {
    state: Mutex<State>,
}
define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SillageTransfer"]
    #[ivars = Transfer]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSURLSessionDelegate for Delegate {}
    unsafe impl NSURLSessionTaskDelegate for Delegate {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn redirect(
            &self,
            _: &NSURLSession,
            _: &NSURLSessionTask,
            _: &NSHTTPURLResponse,
            _: &NSURLRequest,
            next: &block2::DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            next.call((std::ptr::null_mut(),));
        }
        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn complete(&self, _: &NSURLSession, task: &NSURLSessionTask, error: Option<&NSError>) {
            let mut s = self.ivars().state.lock().unwrap();
            let response = task
                .response()
                .and_then(|r| r.downcast::<NSHTTPURLResponse>().ok());
            let result = match response {
                _ if s.too_large => Err(Failure::TooLarge),
                Some(r) if error.is_none() => {
                    let status = r.statusCode() as u32;
                    let retry_after = (status == 429)
                        .then(|| r.valueForHTTPHeaderField(ns_string!("Retry-After")))
                        .flatten()
                        .map(|v| v.to_string().encode_utf16().collect());
                    let location = (300..400)
                        .contains(&status)
                        .then(|| r.valueForHTTPHeaderField(ns_string!("Location")))
                        .flatten()
                        .map(|v| v.to_string());
                    Ok(Reply {
                        status,
                        body: std::mem::take(&mut s.body),
                        retry_after,
                        location,
                    })
                }
                _ => Err(Failure::Network),
            };
            if let Some(done) = s.done.take() {
                let _ = done.send(result);
            }
        }
    }
    unsafe impl NSURLSessionDataDelegate for Delegate {
        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn data(&self, _: &NSURLSession, task: &NSURLSessionDataTask, data: &NSData) {
            let mut s = self.ivars().state.lock().unwrap();
            if s.body.len() + data.length() > s.max {
                s.too_large = true;
                s.body = Vec::new();
                task.cancel();
            } else if !s.too_large {
                s.body.extend(data.to_vec());
                s.received.store(s.body.len(), Ordering::Relaxed);
            }
        }
    }
);

struct Session(Retained<NSURLSession>);
impl Drop for Session {
    fn drop(&mut self) {
        self.0.invalidateAndCancel();
    }
}
// NSURLSession et ses tâches s'emploient depuis n'importe quel thread.
struct Task(Retained<NSURLSessionDataTask>);
impl Drop for Task {
    fn drop(&mut self) {
        // Sans effet sur une tâche terminée.
        self.0.cancel();
    }
}

fn session(idle: f64) -> Session {
    let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    config.setTimeoutIntervalForRequest(idle);
    config.setURLCache(None);
    config.setHTTPCookieStorage(None);
    config.setHTTPShouldSetCookies(false);
    config.setURLCredentialStorage(None);
    config.setWaitsForConnectivity(false);
    Session(NSURLSession::sessionWithConfiguration(&config))
}
/// Tâche, résultat, et octets déjà reçus.
type Pending = (Task, Receiver<Result<Reply, Failure>>, Arc<AtomicUsize>);
fn start(
    session: &Session,
    url: &str,
    method: &str,
    headers: &str,
    post: &str,
    max: usize,
) -> Option<Pending> {
    let url = NSURL::URLWithString(&NSString::from_str(url))?;
    let request = NSMutableURLRequest::requestWithURL(&url);
    request.setHTTPMethod(&NSString::from_str(method));
    request.setValue_forHTTPHeaderField(
        Some(ns_string!(concat!("Sillage/", env!("CARGO_PKG_VERSION")))),
        ns_string!("User-Agent"),
    );
    for (name, value) in headers.split("\r\n").filter_map(|l| l.split_once(": ")) {
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str(value)),
            &NSString::from_str(name),
        );
    }
    if !post.is_empty() || matches!(method, "POST" | "PUT") {
        // Un corps vide impose « Content-Length: 0 », exigé par Spotify.
        request.setHTTPBody(Some(&NSData::with_bytes(post.as_bytes())));
    }
    let (tx, rx) = channel();
    let received = Arc::new(AtomicUsize::new(0));
    let delegate = Delegate::alloc().set_ivars(Transfer {
        state: Mutex::new(State {
            max,
            body: Vec::new(),
            too_large: false,
            received: received.clone(),
            done: Some(tx),
        }),
    });
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    let task = session.0.dataTaskWithRequest(&request);
    task.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    task.resume();
    Some((Task(task), rx, received))
}

pub fn request(
    host: &str,
    method: &str,
    path: &str,
    headers: &str,
    post: &str,
    sent: impl FnOnce(),
) -> Result<Reply, Failure> {
    fetch(
        &format!("https://{host}{path}"),
        method,
        headers,
        post,
        sent,
    )
}
fn fetch(
    url: &str,
    method: &str,
    headers: &str,
    post: &str,
    sent: impl FnOnce(),
) -> Result<Reply, Failure> {
    objc2::rc::autoreleasepool(|_| {
        // Quinze secondes au plus sans recevoir d'octet, trente-sept en tout.
        let session = session(15.);
        let (_task, rx, _) =
            start(&session, url, method, headers, post, MAX_REPLY).ok_or(Failure::Network)?;
        sent();
        rx.recv_timeout(Duration::from_secs(37))
            .unwrap_or(Err(Failure::Network))
    })
}

/// GET d'un fichier d'au plus `max` octets, cinq minutes au plus, sans suivre de
/// redirection. `progress` reçoit le nombre d'octets déjà reçus.
pub fn download(
    host: &str,
    path: &str,
    max: usize,
    progress: &mut dyn FnMut(usize),
) -> Result<Reply, Failure> {
    pull(&format!("https://{host}{path}"), max, progress)
}
fn pull(url: &str, max: usize, progress: &mut dyn FnMut(usize)) -> Result<Reply, Failure> {
    objc2::rc::autoreleasepool(|_| {
        let session = session(15.);
        let (_task, rx, received) =
            start(&session, url, "GET", "", "", max).ok_or(Failure::Network)?;
        let begin = Instant::now();
        let mut shown = 0;
        loop {
            let reply = rx.recv_timeout(Duration::from_millis(100));
            let now = received.load(Ordering::Relaxed);
            if now != shown {
                shown = now;
                progress(now);
            }
            match reply {
                Ok(reply) => return reply,
                Err(RecvTimeoutError::Timeout) if begin.elapsed() < Duration::from_secs(300) => {}
                Err(_) => return Err(Failure::Network),
            }
        }
    })
}

// Une session réutilisable par thread, qui garde ses connexions ouvertes.
#[derive(Default)]
pub struct Images {
    session: Option<Session>,
}
impl Images {
    pub fn get(
        &mut self,
        host: &str,
        resource: &str,
        max: usize,
        current: &dyn Fn() -> bool,
    ) -> Option<Vec<u8>> {
        if !current() {
            return None;
        }
        objc2::rc::autoreleasepool(|_| {
            let session = self.session.get_or_insert_with(|| session(4.));
            let url = format!("https://{host}/{resource}");
            let (_task, rx, _) = start(session, &url, "GET", "", "", max)?;
            let begin = Instant::now();
            loop {
                match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(reply) => return Some(reply.ok()?.body),
                    Err(RecvTimeoutError::Timeout)
                        if current() && begin.elapsed() < Duration::from_secs(13) => {}
                    Err(_) => return None,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    fn serve(answer: Vec<u8>) -> (String, thread::JoinHandle<String>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/essai?a=b%20c", server.local_addr().unwrap());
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
            let _ = client.write_all(&answer);
            String::from_utf8(input).unwrap()
        });
        (url, worker)
    }
    #[test]
    fn spotify_quota_header_through_nsurlsession() {
        let (url, worker) = serve(
            b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 57968\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        );
        let mut sent = false;
        let reply = fetch(&url, "PUT", "Authorization: Bearer essai\r\n", "", || {
            sent = true
        })
        .ok()
        .unwrap();
        let input = worker.join().unwrap();
        assert!(sent && input.starts_with("PUT /essai?a=b%20c HTTP/1.1\r\n"));
        assert!(input.contains("Authorization: Bearer essai\r\n"));
        assert!(input.contains("Content-Length: 0\r\n"));
        assert_eq!(reply.status, 429);
        assert_eq!(
            crate::account::parse_retry_after(&reply.retry_after.unwrap()),
            Some(57968)
        );
    }
    #[test]
    fn redirects_are_returned_and_large_replies_refused() {
        let (url, worker) = serve(
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        );
        let reply = fetch(&url, "GET", "", "", || {}).ok().unwrap();
        worker.join().unwrap();
        assert_eq!(reply.status, 302);
        assert_eq!(reply.location.as_deref(), Some("http://127.0.0.1:1/"));
        let size = MAX_REPLY + 1;
        let mut answer =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n")
                .into_bytes();
        answer.resize(answer.len() + size, 0);
        let (url, worker) = serve(answer);
        assert!(matches!(
            fetch(&url, "GET", "", "", || {}),
            Err(Failure::TooLarge)
        ));
        worker.join().unwrap();
    }
    #[test]
    fn downloads_are_bounded_and_report_progress() {
        let answer = |size: usize| {
            let mut a =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n")
                    .into_bytes();
            a.resize(a.len() + size, 7);
            a
        };
        let (url, worker) = serve(answer(300_000));
        let mut seen = Vec::new();
        let reply = pull(&url, 300_000, &mut |n| seen.push(n)).ok().unwrap();
        worker.join().unwrap();
        assert_eq!((reply.status, reply.body.len()), (200, 300_000));
        assert!(reply.location.is_none());
        assert!(seen.is_sorted() && seen.last() == Some(&300_000));
        let (url, worker) = serve(answer(300_001));
        assert!(matches!(
            pull(&url, 300_000, &mut |_| {}),
            Err(Failure::TooLarge)
        ));
        worker.join().unwrap();
        // Réponse coupée avant la fin : jamais rendue comme complète.
        let mut cut = answer(300_000);
        cut.truncate(1000);
        let (url, worker) = serve(cut);
        assert!(matches!(
            pull(&url, 300_000, &mut |_| {}),
            Err(Failure::Network)
        ));
        worker.join().unwrap();
        // Redirection de GitHub : rendue à l'appelant, jamais suivie.
        let (url, worker) = serve(
            b"HTTP/1.1 302 Found\r\nLocation: https://exemple.test/a?b=c%20d\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        );
        let reply = pull(&url, 10, &mut |_| {}).ok().unwrap();
        worker.join().unwrap();
        assert_eq!(reply.status, 302);
        assert_eq!(
            reply.location.as_deref(),
            Some("https://exemple.test/a?b=c%20d")
        );
    }
}
