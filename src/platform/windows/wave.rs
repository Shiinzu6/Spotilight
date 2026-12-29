//! Crêtes de la session Soloist. Aucun flux audio ni échantillon PCM.
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::Interface,
    Win32::{
        Media::Audio::{
            eRender, AudioSessionStateActive, Endpoints::IAudioMeterInformation,
            IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
            DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
    },
};

struct Meter {
    requests: SyncSender<u32>,
    peak: Arc<AtomicU64>,
}

impl Meter {
    fn start() -> Option<Self> {
        let (requests, rx) = mpsc::sync_channel(1);
        let peak = Arc::new(AtomicU64::new(0));
        let output = Arc::clone(&peak);
        std::thread::Builder::new()
            .name("sillage-meter".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                    // Toutes les interfaces COM sont libérées dans ce même appartement.
                    monitor(rx, &output);
                    CoUninitialize();
                }
            })
            .ok()?;
        Some(Self { requests, peak })
    }
}

// L'interface ne bloque jamais sur Core Audio. Une seule demande en attente,
// même si le périphérique met du temps à répondre lors d'un changement de sortie.
pub fn level(pid: u32) -> f32 {
    thread_local! { static METER: std::cell::OnceCell<Option<Meter>> = const { std::cell::OnceCell::new() }; }
    METER.with(|cell| {
        let meter = if pid == 0 {
            cell.get()
        } else {
            Some(cell.get_or_init(Meter::start))
        };
        let Some(Some(meter)) = meter else {
            return 0.;
        };
        let value = meter.peak.load(Ordering::Relaxed);
        if pid != 0 || value != 0 {
            let _ = meter.requests.try_send(pid);
        }
        if pid == 0 || (value >> 32) as u32 != pid {
            return 0.;
        }
        f32::from_bits(value as u32)
    })
}

fn monitor(rx: Receiver<u32>, peak: &AtomicU64) {
    let mut current = 0;
    let mut meters = Vec::new();
    let mut retry = Instant::now();
    loop {
        let pid = if current == 0 {
            let Ok(pid) = rx.recv() else {
                break;
            };
            pid
        } else {
            match rx.recv_timeout(Duration::from_millis(750)) {
                Ok(pid) => pid,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => 0,
            }
        };
        if pid != current {
            meters.clear();
            current = pid;
            retry = Instant::now();
            peak.store(0, Ordering::Relaxed);
        }
        if pid == 0 {
            continue;
        }
        let now = Instant::now();
        if now >= retry {
            meters = sessions(pid);
            retry = Instant::now() + Duration::from_secs(1);
        }
        let value = meters
            .iter()
            .filter_map(|m| unsafe { m.GetPeakValue() }.ok())
            .fold(0.0_f32, f32::max)
            .min(1.0);
        // Tant que la sortie est vivante, réutiliser les interfaces. En cas de
        // silence prolongé, retrouver la session après un transfert de sortie.
        if value > 0. {
            retry = now + Duration::from_secs(1);
        }
        peak.store(
            (u64::from(pid) << 32) | u64::from(value.to_bits()),
            Ordering::Relaxed,
        );
    }
}

fn sessions(parent: u32) -> Vec<IAudioMeterInformation> {
    let mut result = Vec::new();
    let children = super::process::helper_pids(parent);
    unsafe {
        let Ok(devices) = CoCreateInstance::<_, IMMDeviceEnumerator>(
            &MMDeviceEnumerator,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return result;
        };
        // Soloist peut être configuré sur une sortie autre que celle de Windows.
        let Ok(outputs) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return result;
        };
        for i in 0..outputs.GetCount().unwrap_or(0) {
            let Ok(sessions) = outputs
                .Item(i)
                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None))
                .and_then(|manager| manager.GetSessionEnumerator())
            else {
                continue;
            };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(control) = sessions.GetSession(j) else {
                    continue;
                };
                let Ok(pid) = control
                    .cast::<IAudioSessionControl2>()
                    .and_then(|c| c.GetProcessId())
                else {
                    continue;
                };
                if (pid != parent && !children.contains(&pid))
                    || control.GetState().ok() != Some(AudioSessionStateActive)
                {
                    continue;
                }
                if let Ok(meter) = control.cast::<IAudioMeterInformation>() {
                    result.push(meter);
                }
            }
        }
    }
    result
}
