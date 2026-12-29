//! Mesure éphémère des graves du seul arbre de processus Soloist.
//! Les trames restent dans le tampon WASAPI jusqu'à ReleaseBuffer.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{implement, Interface, Ref, HRESULT},
    Win32::{
        Foundation::HANDLE,
        Media::Audio::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::VT_BLOB,
        },
    },
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(mpsc::Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
const RATE: u32 = 48000;
struct Stream {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    event: OwnedHandle,
    filter: Band,
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
impl Stream {
    unsafe fn open(pid: u32) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // VT_BLOB emprunte params sur la pile. Ne jamais laisser PropVariantClear
        // tenter de libérer ce pointeur avec CoTaskMemFree.
        let mut value = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB {
            cbSize: std::mem::size_of_val(&params) as u32,
            pBlobData: std::ptr::addr_of_mut!(params).cast(),
        };
        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
        let op = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*value),
            &handler,
        )
        .ok()?;
        rx.recv_timeout(Duration::from_secs(2)).ok()?;
        let mut hr = HRESULT::default();
        let mut result = None;
        op.GetActivateResult(&mut hr, &mut result).ok()?;
        hr.ok().ok()?;
        let client: IAudioClient = result?.cast().ok()?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let raw = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        if raw.is_null() {
            return None;
        }
        let event = OwnedHandle::from_raw_handle(raw);
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                0,
                0,
                &fmt,
                None,
            )
            .ok()?;
        client.SetEventHandle(HANDLE(event.as_raw_handle())).ok()?;
        let capture = client.GetService::<IAudioCaptureClient>().ok()?;
        client.Start().ok()?;
        Some(Self {
            capture,
            client,
            event,
            filter: Band::default(),
        })
    }
    unsafe fn read(&mut self) -> Option<f32> {
        let mut power = 0.;
        let mut count = 0;
        for _ in 0..12 {
            if self.capture.GetNextPacketSize().ok()? == 0 {
                break;
            }
            let (mut ptr, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.capture
                .GetBuffer(&mut ptr, &mut n, &mut flags, None, None)
                .ok()?;
            if n == 0 {
                break;
            }
            if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                self.filter = Band::default();
            }
            if !ptr.is_null() && flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 {
                for i in 0..n as usize {
                    let p = ptr.cast::<i16>().add(i * 2);
                    let x = (p.read_unaligned() as f32 + p.add(1).read_unaligned() as f32) / 65536.;
                    power += self.filter.energy(x);
                }
            } else {
                self.filter = Band::default();
            }
            count += n;
            self.capture.ReleaseBuffer(n).ok()?;
        }
        Some((power / count.max(1) as f32).sqrt())
    }
}
// Passe-haut 24 Hz, puis deux sections passe-bas Butterworth à 110 Hz.
#[derive(Default)]
struct Band {
    dc: f32,
    z: [[f32; 2]; 2],
}
impl Band {
    fn energy(&mut self, x: f32) -> f32 {
        self.dc += 0.00313666 * (x - self.dc);
        let mut v = x - self.dc;
        for (state, q) in self.z.iter_mut().zip([0.5411961, 1.306563]) {
            let k = 0.007199607_f32;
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

struct Worker {
    tx: mpsc::SyncSender<(u32, Instant)>,
    level: Arc<AtomicU64>,
}
impl Worker {
    fn new() -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel::<(u32, Instant)>(1);
        let level = Arc::new(AtomicU64::new(0));
        let out = level.clone();
        std::thread::Builder::new()
            .name("sillage-graves".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                while let Ok((pid, sent)) = rx.recv() {
                    if sent.elapsed() > Duration::from_millis(500) {
                        continue;
                    }
                    if pid == 0 {
                        continue;
                    }
                    let mut last = Instant::now();
                    if let Some(mut stream) = Stream::open(pid) {
                        loop {
                            match rx.try_recv() {
                                Ok((p, time)) if p == pid => last = time,
                                Err(mpsc::TryRecvError::Empty)
                                    if last.elapsed() < Duration::from_millis(500) => {}
                                _ => break,
                            }
                            let res = WaitForSingleObject(stream.event.as_raw_handle(), 30);
                            let amp = match res {
                                0 => match stream.read() {
                                    Some(v) => v,
                                    None => break,
                                },
                                258 => 0.,
                                _ => break,
                            };
                            out.store(
                                ((pid as u64) << 32) | amp.to_bits() as u64,
                                Ordering::Relaxed,
                            );
                        }
                        out.store(0, Ordering::Relaxed);
                    } else {
                        // Éviter les tentatives répétées sur une machine incompatible.
                        std::thread::sleep(Duration::from_secs(15));
                    }
                }
                CoUninitialize();
            })
            .ok()?;
        Some(Self { tx, level })
    }
}
/// Windows ne demande aucune autorisation pour mesurer Soloist.
pub fn refused() -> bool {
    false
}
pub fn level(pid: u32) -> f32 {
    thread_local! {static WORKER:std::cell::OnceCell<Option<Worker>>=const{std::cell::OnceCell::new()};}
    WORKER.with(|slot| {
        let worker = if pid == 0 {
            slot.get()
        } else {
            Some(slot.get_or_init(Worker::new))
        };
        let Some(Some(worker)) = worker else {
            return 0.;
        };
        let _ = worker.tx.try_send((pid, Instant::now()));
        let v = worker.level.load(Ordering::Relaxed);
        if pid != 0 && (v >> 32) as u32 == pid {
            f32::from_bits(v as u32).min(1.)
        } else {
            0.
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_low_band() {
        let measure = |gain: f32| {
            let mut band = Band::default();
            let mut sum = 0.;
            for i in 0..4800 {
                let t = i as f32 * std::f32::consts::TAU / RATE as f32;
                let p = band.energy((330. * t).sin() * 0.75 + gain * (60. * t).sin());
                if i >= 2400 {
                    sum += p;
                }
            }
            (sum / 2400.).sqrt()
        };
        assert!(measure(0.) < 0.015);
        assert!(measure(0.13) > 0.075);
    }
    #[test]
    #[ignore = "WASAPI Windows, processus de test uniquement"]
    fn process_meter() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            for _ in 0..8 {
                let mut stream = Stream::open(std::process::id()).expect("activation WASAPI");
                assert!(stream.read().is_some());
                drop(stream);
            }
            CoUninitialize();
        }
    }
}
