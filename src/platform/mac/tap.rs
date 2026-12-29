//! Tap Core Audio limité à Soloist. Deux nombres sortent d'ici, jamais les échantillons.
use super::cf::{Cf, Ref};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{ns_string, NSArray, NSDictionary, NSNumber, NSObject, NSString};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        mpsc::{self, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};

/// Lecture des propriétés CoreAudio.
pub(super) mod hal {
    use super::*;
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }
    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            id: u32,
            a: *const Address,
            n: u32,
            q: *const c_void,
            size: *mut u32,
        ) -> i32;
        fn AudioObjectGetPropertyData(
            id: u32,
            a: *const Address,
            n: u32,
            q: *const c_void,
            size: *mut u32,
            out: *mut c_void,
        ) -> i32;
    }
    const fn code(s: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*s)
    }
    pub const SYSTEM: u32 = 1;
    pub const UID: Address = global(b"uid ");
    pub const NAME: Address = global(b"lnam");
    const HIDDEN: Address = global(b"hidn");
    const DEVICES: Address = global(b"dev#");
    const PROCESS: Address = global(b"id2p");
    const FORMAT: Address = global(b"tfmt");
    const OUTPUTS: Address = Address {
        selector: code(b"stm#"),
        scope: code(b"outp"),
        element: 0,
    };
    const fn global(s: &[u8; 4]) -> Address {
        Address {
            selector: code(s),
            scope: code(b"glob"),
            element: 0,
        }
    }
    /// `T` doit accepter n'importe quels octets.
    unsafe fn value<T: Copy + Default>(id: u32, a: &Address, key: Option<&i32>) -> Option<T> {
        let mut out = T::default();
        let mut size = size_of::<T>() as u32;
        let (n, q) = key.map_or((0, std::ptr::null()), |k| (4, std::ptr::from_ref(k).cast()));
        let status = AudioObjectGetPropertyData(id, a, n, q, &mut size, (&raw mut out).cast());
        (status == 0 && size as usize == size_of::<T>()).then_some(out)
    }
    fn size(id: u32, a: &Address) -> usize {
        let mut n = 0;
        let status = unsafe { AudioObjectGetPropertyDataSize(id, a, 0, std::ptr::null(), &mut n) };
        if status == 0 {
            n as usize
        } else {
            0
        }
    }
    pub fn devices() -> Vec<u32> {
        let mut ids = vec![0u32; size(SYSTEM, &DEVICES) / 4];
        let mut n = (ids.len() * 4) as u32;
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM,
                &DEVICES,
                0,
                std::ptr::null(),
                &mut n,
                ids.as_mut_ptr().cast(),
            )
        };
        ids.truncate(if status == 0 { n as usize / 4 } else { 0 });
        ids
    }
    pub fn has_output(id: u32) -> bool {
        size(id, &OUTPUTS) > 0
    }
    pub fn hidden(id: u32) -> bool {
        unsafe { value::<u32>(id, &HIDDEN, None) }.is_some_and(|v| v != 0)
    }
    pub fn text(id: u32, a: Address) -> Option<String> {
        let p = unsafe { value::<usize>(id, &a, None) }?;
        Cf::own(p as Ref)?.text().filter(|s| !s.is_empty())
    }
    /// Objet audio d'un processus, absent tant qu'il n'a pas ouvert de sortie.
    pub fn process(pid: u32) -> Option<u32> {
        unsafe { value::<u32>(SYSTEM, &PROCESS, Some(&(pid as i32))) }.filter(|id| *id != 0)
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug)]
    pub struct Format {
        pub rate: f64,
        pub id: u32,
        pub flags: u32,
        pub packet: u32,
        pub frames: u32,
        pub frame: u32,
        pub channels: u32,
        pub bits: u32,
        _reserved: u32,
    }
    pub fn format(tap: u32) -> Option<Format> {
        unsafe { value(tap, &FORMAT, None) }
    }
}

#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *const f32,
}
#[repr(C)]
struct Buffers {
    count: u32,
    first: Buffer,
}
type Callback = unsafe extern "C" fn(
    u32,
    *const c_void,
    *const Buffers,
    *const c_void,
    *mut Buffers,
    *const c_void,
    *mut c_void,
) -> i32;
#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioHardwareCreateProcessTap(description: *const AnyObject, out: *mut u32) -> i32;
    fn AudioHardwareDestroyProcessTap(tap: u32) -> i32;
    fn AudioHardwareCreateAggregateDevice(info: Ref, out: *mut u32) -> i32;
    fn AudioHardwareDestroyAggregateDevice(id: u32) -> i32;
    fn AudioDeviceCreateIOProcID(
        id: u32,
        f: Callback,
        client: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn AudioDeviceDestroyIOProcID(id: u32, f: *mut c_void) -> i32;
    fn AudioDeviceStart(id: u32, f: *mut c_void) -> i32;
    fn AudioDeviceStop(id: u32, f: *mut c_void) -> i32;
}

// Passe-haut 24 Hz, puis deux sections passe-bas Butterworth à 110 Hz.
struct Band {
    high: f32,
    k: f32,
    dc: f32,
    z: [[f32; 2]; 2],
}
impl Band {
    fn new(rate: f64) -> Self {
        use std::f64::consts::PI;
        Self {
            high: (1. - (-2. * PI * 24. / rate).exp()) as f32,
            k: (PI * 110. / rate).tan() as f32,
            dc: 0.,
            z: [[0.; 2]; 2],
        }
    }
    fn energy(&mut self, x: f32) -> f32 {
        self.dc += self.high * (x - self.dc);
        let mut v = x - self.dc;
        let k = self.k;
        for (state, q) in self.z.iter_mut().zip([0.5411961, 1.306563]) {
            let norm = 1. / (1. + k / q + k * k);
            let b = k * k * norm;
            let out = b * v + state[0];
            state[0] = 2. * b * v + 2. * (1. - k * k) * norm * out + state[1];
            state[1] = b * v - (1. - k / q + k * k) * norm * out;
            v = out;
        }
        v * v
    }
}

#[derive(Default)]
struct Levels {
    pid: AtomicU32,
    peak: AtomicU32,
    bass: AtomicU32,
    // Trames reçues depuis l'ouverture, et preuve qu'au moins une n'était pas nulle.
    frames: AtomicU64,
    heard: AtomicBool,
    silent: AtomicBool,
}
struct Client {
    band: Band,
    levels: Arc<Levels>,
}
// Thread temps réel : ni allocation, ni verrou, ni copie des échantillons.
unsafe extern "C" fn callback(
    _: u32,
    _: *const c_void,
    input: *const Buffers,
    _: *const c_void,
    _: *mut Buffers,
    _: *const c_void,
    client: *mut c_void,
) -> i32 {
    let client = &mut *client.cast::<Client>();
    let Some(list) = input.as_ref().filter(|l| l.count > 0) else {
        return 0;
    };
    let buffers = std::slice::from_raw_parts(&raw const list.first, list.count as usize);
    let first = &buffers[0];
    let step = first.channels.max(1) as usize;
    let frames = first.bytes as usize / 4 / step;
    if frames == 0 || buffers.iter().any(|b| b.data.is_null()) {
        return 0;
    }
    let (mut peak, mut power) = (0f32, 0f32);
    for i in 0..frames {
        let (mut sum, mut n) = (0f32, 0f32);
        for b in buffers {
            let step = b.channels.max(1) as usize;
            if (i + 1) * step * 4 > b.bytes as usize {
                continue;
            }
            for c in 0..step {
                let x = *b.data.add(i * step + c);
                peak = peak.max(x.abs());
                sum += x;
                n += 1.;
            }
        }
        power += client.band.energy(sum / n.max(1.));
    }
    let l = &client.levels;
    // Essai du message de refus sans toucher à l'autorisation.
    #[cfg(feature = "mesures")]
    let peak = if crate::platform::window::DEAF.load(Relaxed) {
        0.
    } else {
        peak
    };
    if peak > 0. {
        l.heard.store(true, Relaxed);
    }
    l.peak.store(peak.min(1.).to_bits(), Relaxed);
    l.bass
        .store((power / frames as f32).sqrt().min(1.).to_bits(), Relaxed);
    l.frames.fetch_add(frames as u64, Relaxed);
    0
}

/// Ouvert par étapes. Chaque ressource est rendue dans l'ordre inverse.
struct Stream {
    tap: u32,
    device: u32,
    proc_: *mut c_void,
    client: Option<Box<Client>>,
    rate: f64,
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            if !self.proc_.is_null() {
                AudioDeviceStop(self.device, self.proc_);
                AudioDeviceDestroyIOProcID(self.device, self.proc_);
            }
            if self.device != 0 {
                AudioHardwareDestroyAggregateDevice(self.device);
            }
            if self.tap != 0 {
                AudioHardwareDestroyProcessTap(self.tap);
            }
        }
    }
}
impl Stream {
    fn open(objects: &[u32], levels: &Arc<Levels>) -> Option<Self> {
        let mut s = Self {
            tap: 0,
            device: 0,
            proc_: std::ptr::null_mut(),
            client: None,
            rate: 0.,
        };
        unsafe {
            let ids: Vec<_> = objects.iter().map(|&id| NSNumber::new_u32(id)).collect();
            let ids = NSArray::from_retained_slice(&ids);
            let description: Option<Retained<NSObject>> = {
                let raw: *mut NSObject = msg_send![class!(CATapDescription), alloc];
                let raw: *mut NSObject = msg_send![raw, initStereoMixdownOfProcesses: &*ids];
                Retained::from_raw(raw)
            };
            let description = description?;
            let _: () = msg_send![&description, setName: ns_string!("Spotilight · Soie Live")];
            let _: () = msg_send![&description, setPrivate: true];
            // Soloist reste audible.
            let _: () = msg_send![&description, setMuteBehavior: 0isize];
            let status =
                AudioHardwareCreateProcessTap(Retained::as_ptr(&description).cast(), &mut s.tap);
            if status != 0 || s.tap == 0 {
                return None;
            }
            let format = hal::format(s.tap)?;
            // Flottants 32 bits, le seul format documenté pour un tap.
            if format.bits != 32 || format.flags & 1 == 0 || format.rate < 8000. {
                return None;
            }
            s.rate = format.rate;
            let uuid: Retained<NSObject> = msg_send![&description, UUID];
            let uuid: Retained<NSString> = msg_send![&uuid, UUIDString];
            let on = NSNumber::new_i32(1);
            let entry = dictionary(&[("uid", &uuid), ("drift", &on)]);
            let taps = NSArray::from_retained_slice(&[entry]);
            let name = NSString::from_str("Spotilight · Soie Live");
            let uid = NSString::from_str(&format!("local.sillage.soie.{uuid}"));
            let info = dictionary(&[
                ("name", &name),
                ("uid", &uid),
                ("private", &on),
                ("tapautostart", &on),
                ("taps", &taps),
            ]);
            let status =
                AudioHardwareCreateAggregateDevice(Retained::as_ptr(&info).cast(), &mut s.device);
            if status != 0 || s.device == 0 {
                return None;
            }
            let client = s.client.insert(Box::new(Client {
                band: Band::new(s.rate),
                levels: levels.clone(),
            }));
            let client: *mut Client = &mut **client;
            if AudioDeviceCreateIOProcID(s.device, callback, client.cast(), &mut s.proc_) != 0
                || AudioDeviceStart(s.device, s.proc_) != 0
            {
                return None;
            }
        }
        Some(s)
    }
}
fn dictionary(pairs: &[(&str, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let keys: Vec<_> = pairs.iter().map(|(k, _)| NSString::from_str(k)).collect();
    let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let values: Vec<&AnyObject> = pairs.iter().map(|(_, v)| *v).collect();
    NSDictionary::from_slices(&keys, &values)
}

fn objects(pid: u32) -> Vec<u32> {
    std::iter::once(pid)
        .chain(super::process::helper_pids(pid))
        .filter_map(hal::process)
        .collect()
}
fn listen(rx: &mpsc::Receiver<(u32, Instant)>, levels: &Arc<Levels>) {
    const IDLE: Duration = Duration::from_millis(500);
    while let Ok((pid, sent)) = rx.recv() {
        if sent.elapsed() > IDLE {
            continue;
        }
        let mut last = Instant::now();
        let mut checked: Option<Instant> = None;
        let mut current = Vec::new();
        let mut stream: Option<Stream> = None;
        let (mut frames, mut moved) = (0, Instant::now());
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok((p, time)) if p == pid => last = time,
                Err(mpsc::RecvTimeoutError::Timeout) if last.elapsed() < IDLE => {}
                _ => break,
            }
            let n = levels.frames.load(Relaxed);
            if n != frames {
                (frames, moved) = (n, Instant::now());
            } else if moved.elapsed() > Duration::from_millis(150) {
                levels.peak.store(0, Relaxed);
                levels.bass.store(0, Relaxed);
            }
            // Cinq secondes de zéros pendant la lecture : autorisation refusée.
            if let Some(s) = &stream {
                let deaf = !levels.heard.load(Relaxed) && n as f64 > s.rate * 5.;
                levels.silent.store(deaf, Relaxed);
                #[cfg(feature = "mesures")]
                eprintln!(
                    "graves {:.4} crête {:.4} muet {deaf}",
                    f32::from_bits(levels.bass.load(Relaxed)),
                    f32::from_bits(levels.peak.load(Relaxed))
                );
            }
            if checked.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
                continue;
            }
            checked = Some(Instant::now());
            // Soloist peut ouvrir ou changer de sortie en cours de lecture.
            let found = objects(pid);
            let stuck = stream.is_some() && moved.elapsed() > Duration::from_secs(3);
            if found != current || stuck {
                stream = None;
                levels.frames.store(0, Relaxed);
                levels.heard.store(false, Relaxed);
                levels.pid.store(pid, Relaxed);
                (frames, moved) = (0, Instant::now());
                if !found.is_empty() {
                    stream = Stream::open(&found, levels);
                }
                // Un échec d'ouverture sera retenté à la vérification suivante.
                current = if stream.is_some() { found } else { Vec::new() };
            }
        }
        drop(stream);
        levels.pid.store(0, Relaxed);
        levels.peak.store(0, Relaxed);
        levels.bass.store(0, Relaxed);
        levels.silent.store(false, Relaxed);
    }
}

struct Worker {
    tx: SyncSender<(u32, Instant)>,
    levels: Arc<Levels>,
}
thread_local! {
    static WORKER: std::cell::OnceCell<Option<Worker>> = const { std::cell::OnceCell::new() };
}
fn start() -> Option<Worker> {
    let (tx, rx) = mpsc::sync_channel(1);
    let levels = Arc::new(Levels::default());
    let shared = levels.clone();
    std::thread::Builder::new()
        .name("sillage-graves".into())
        .spawn(move || objc2::rc::autoreleasepool(|_| listen(&rx, &shared)))
        .ok()?;
    Some(Worker { tx, levels })
}
fn read(pid: u32, pick: impl Fn(&Levels) -> &AtomicU32) -> f32 {
    WORKER.with(|cell| {
        // Rien ne démarre tant qu'aucune lecture n'est suivie.
        let worker = if pid == 0 {
            cell.get()
        } else {
            Some(cell.get_or_init(start))
        };
        let Some(Some(w)) = worker else { return 0. };
        if pid == 0 {
            return 0.;
        }
        let _ = w.tx.try_send((pid, Instant::now()));
        if w.levels.pid.load(Relaxed) == pid {
            f32::from_bits(pick(&w.levels).load(Relaxed))
        } else {
            0.
        }
    })
}
pub fn peak(pid: u32) -> f32 {
    read(pid, |l| &l.peak)
}
pub fn bass(pid: u32) -> f32 {
    read(pid, |l| &l.bass)
}
/// Le tap tourne mais ne livre que des zéros depuis plusieurs secondes.
pub fn silent() -> bool {
    WORKER.with(|cell| matches!(cell.get(), Some(Some(w)) if w.levels.silent.load(Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn low_band_is_the_same_at_every_rate() {
        for rate in [44100., 48000., 96000., 192000.] {
            let measure = |gain: f32| {
                let mut band = Band::new(rate);
                let mut sum = 0.;
                let n = (rate / 10.) as usize;
                for i in 0..n {
                    let t = i as f32 * std::f32::consts::TAU / rate as f32;
                    let p = band.energy((330. * t).sin() * 0.75 + gain * (60. * t).sin());
                    if i >= n / 2 {
                        sum += p;
                    }
                }
                (sum / (n - n / 2) as f32).sqrt()
            };
            assert!(measure(0.) < 0.015);
            assert!(measure(0.13) > 0.075);
        }
        // Mêmes coefficients que la version Windows à 48 kHz.
        let band = Band::new(48000.);
        assert!((band.high - 0.00313666).abs() < 1e-6 && (band.k - 0.007199607).abs() < 1e-6);
    }
}
