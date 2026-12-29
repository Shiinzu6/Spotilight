//! Inventaire des sorties audio de Windows.
use crate::audio::Output;
use crate::langue::tr;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::RPC_E_CHANGED_MODE,
    Media::Audio::{
        eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    },
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        StructuredStorage::PropVariantToString, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        STGM_READ,
    },
};

fn endpoint(device: IMMDevice) -> Option<Output> {
    unsafe {
        let ptr = device.GetId().ok()?;
        let id = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let mut buf = [0u16; 512];
        PropVariantToString(&value, &mut buf).ok()?;
        let end = buf.iter().position(|&n| n == 0)?;
        Some(Output {
            id: id.ok()?,
            name: String::from_utf16_lossy(&buf[..end]),
        })
    }
}

pub fn outputs() -> Vec<Output> {
    let mut list = vec![Output {
        id: String::new(),
        name: tr("Par défaut").into(),
    }];
    // Inventaire en lecture seule. Pas de flux ouvert, pas de changement du périphérique Windows.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if init.is_err() && init != RPC_E_CHANGED_MODE {
            return list;
        }
        if let Ok(devices) = CoCreateInstance::<_, IMMDeviceEnumerator>(
            &MMDeviceEnumerator,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            if let Ok(active) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                for i in 0..active.GetCount().unwrap_or(0) {
                    if let Some(output) = active.Item(i).ok().and_then(endpoint) {
                        list.push(output);
                    }
                }
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
    }
    list[1..].sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    list
}
