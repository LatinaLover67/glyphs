//! One open microphone, on a thread of its own. It tells when sound arrives, and when it does not anymore.
use crate::ear::Clean;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};
use windows::{
    Win32::{
        Devices::Properties::DEVPKEY_Device_FriendlyName,
        Foundation::{CloseHandle, E_ACCESSDENIED, PROPERTYKEY, WAIT_OBJECT_0},
        Media::Audio::*,
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{Error, GUID, HRESULT, PCWSTR, PWSTR, Result, implement},
};

pub enum Sound {
    Opened { label: String, device: String },
    /// 16 kHz, and how loud it was at the microphone.
    Piece(Vec<f32>, f32),
    /// It did not open, or it is gone.
    Over(String),
}

#[derive(Clone)]
pub enum Want {
    /// The one with this number, or the usual one when it is not there. Empty: the usual one.
    Chosen(String),
    /// Another one than these.
    Spare(Vec<String>),
}

pub struct Input {
    pub id: String,
    pub name: String,
    bluetooth: bool,
}

/// What Windows says when there is no device.
const E_NOTFOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// The part of it that says how it is connected.
const PLUGGED: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc), pid: 2 };
/// What the computer plays is not what somebody says, and opening a Bluetooth microphone would spoil the music in it.
const NO_SPARE: [&str; 14] = [
    "stereo mix", "stereomix", "what u hear", "wave out", "waveout", "loopback", "virtual", "vb-audio", "cable out", "cable in", "streaming microphone", "bluetooth", "hands-free", "handsfree",
];

pub fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

pub fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn text(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0.cast())) };
    s
}

fn about(d: &IMMDevice) -> Result<Input> {
    unsafe {
        let all = d.OpenPropertyStore(STGM_READ)?;
        let get = |k: &PROPERTYKEY| all.GetValue(k).map(|v| v.to_string()).unwrap_or_default();
        let name = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
        Ok(Input { id: text(d.GetId()?), name: get(&name), bluetooth: get(&PLUGGED).to_uppercase().contains("BTH") })
    }
}

pub fn inputs(from: &IMMDeviceEnumerator) -> Result<Vec<Input>> {
    unsafe {
        let all = from.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        Ok((0..all.GetCount()?).filter_map(|i| about(&all.Item(i).ok()?).ok()).collect())
    }
}

pub fn usual(from: &IMMDeviceEnumerator) -> String {
    unsafe { from.GetDefaultAudioEndpoint(eCapture, eConsole).and_then(|d| d.GetId()).map(text).unwrap_or_default() }
}

/// Changes when a microphone comes or goes, or another one becomes the usual one.
pub fn inputs_now() -> String {
    devices().map_or_else(|_| String::new(), |d| std::iter::once(usual(&d)).chain(inputs(&d).unwrap_or_default().into_iter().map(|i| i.id)).collect::<Vec<_>>().join("\n"))
}

/// In words that the app knows from browsers.
pub fn why(e: &Error) -> String {
    let name = match e.code() {
        E_ACCESSDENIED => "NotAllowedError",
        E_NOTFOUND => "NotFoundError",
        AUDCLNT_E_DEVICE_IN_USE | AUDCLNT_E_EXCLUSIVE_MODE_ONLY => "NotReadableError",
        AUDCLNT_E_DEVICE_INVALIDATED => "AbortError",
        _ => "UnknownError",
    };
    let message = match e.code() {
        E_ACCESSDENIED => "Permission denied".into(),
        E_NOTFOUND => "There is no microphone.".into(),
        AUDCLNT_E_DEVICE_IN_USE | AUDCLNT_E_EXCLUSIVE_MODE_ONLY => "Another program keeps it to itself.".into(),
        c => format!("{} ({:#x})", e.message().trim(), c.0),
    };
    format!("{name}: {message}")
}

pub fn format(rate: u32) -> WAVEFORMATEX {
    // Floats, one channel. Windows makes it out of whatever the device gives, or the other way round.
    WAVEFORMATEX { wFormatTag: 3, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 4, nBlockAlign: 4, wBitsPerSample: 32, cbSize: 0 }
}

fn open(want: &Want) -> Result<(IMMDevice, Input)> {
    let all = devices()?;
    match want {
        Want::Chosen(id) => {
            let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
            let chosen = (!id.is_empty()).then(|| unsafe { all.GetDevice(PCWSTR(wide.as_ptr())) }.ok()).flatten().filter(|d| unsafe { d.GetState() }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE));
            let d = match chosen {
                Some(d) => d,
                None => unsafe { all.GetDefaultAudioEndpoint(eCapture, eConsole)? },
            };
            let i = about(&d)?;
            Ok((d, i))
        }
        Want::Spare(besides) => {
            let first = usual(&all);
            let mut some: Vec<Input> = inputs(&all)?;
            some.retain(|i| !besides.contains(&i.id) && !i.bluetooth && !NO_SPARE.iter().any(|n| i.name.to_lowercase().contains(n)));
            some.sort_by_key(|i| i.id != first);
            for i in some {
                let wide: Vec<u16> = i.id.encode_utf16().chain([0]).collect();
                if let Ok(d) = unsafe { all.GetDevice(PCWSTR(wide.as_ptr())) } && let Ok(c) = unsafe { d.Activate::<IAudioClient>(CLSCTX_ALL, None) } && start(&c).is_ok() {
                    let _ = unsafe { c.Stop() };
                    return Ok((d, i));
                }
            }
            Err(E_NOTFOUND.into())
        }
    }
}

fn start(c: &IAudioClient) -> Result<()> {
    unsafe {
        let how = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, how, 1_000_000, 0, &format(48_000), None)
    }
}

fn hear(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<()> {
    com();
    let (device, input) = open(want)?;
    unsafe {
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        start(&client)?;
        let more = CreateEventW(None, false, false, None)?;
        let done = (|| -> Result<()> {
            client.SetEventHandle(more)?;
            let from: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            if !to(Sound::Opened { label: input.name, device: input.id }) {
                return Ok(());
            }
            let mut clean = Clean::new(noise);
            let mut wanted = true;
            while wanted && !stop.load(Ordering::Relaxed) {
                // Also without news it looks now and then, because a device that is gone says nothing.
                if WaitForSingleObject(more, 200) != WAIT_OBJECT_0 {
                    client.GetCurrentPadding()?;
                }
                while from.GetNextPacketSize()? > 0 {
                    let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                    from.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                    let nothing;
                    let sound = if silent {
                        nothing = vec![0f32; n as usize];
                        &nothing[..]
                    } else {
                        std::slice::from_raw_parts(data.cast::<f32>(), n as usize)
                    };
                    clean.push(sound, |p, raw| wanted &= to(Sound::Piece(p, raw)));
                    from.ReleaseBuffer(n)?;
                }
            }
            Ok(())
        })();
        let _ = client.Stop();
        let _ = CloseHandle(more);
        done
    }
}

/// A sound file as if it were a microphone, for the tests: 16 bits, one channel, 48 kHz. After it there is silence.
fn hear_file(path: &str, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<()> {
    let all = std::fs::read(path).map_err(|_| Error::from(E_NOTFOUND))?;
    if !to(Sound::Opened { label: "A file".into(), device: "file".into() }) {
        return Ok(());
    }
    let (mut clean, begun, mut at, mut wanted) = (Clean::new(noise), std::time::Instant::now(), 0usize, true);
    let sound = all.get(44..).unwrap_or_default().as_chunks::<2>().0;
    while wanted && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let until = (begun.elapsed().as_secs_f64() * 48_000.0) as usize;
        let part: Vec<f32> = (at..until).map(|i| sound.get(i).map_or(0.0, |b| i16::from_le_bytes(*b) as f32 / 32768.0)).collect();
        at = until;
        clean.push(&part, |p, raw| wanted &= to(Sound::Piece(p, raw)));
    }
    Ok(())
}

/// Closes with the last one who holds it.
pub struct Open(Arc<AtomicBool>);
impl Drop for Open {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn listen(want: Want, noise: bool, id: u64, to: Sender<(u64, Sound)>, file: Option<String>) -> Open {
    let stop = Arc::new(AtomicBool::new(false));
    let mine = stop.clone();
    std::thread::spawn(move || {
        let mut tell = |s| to.send((id, s)).is_ok();
        let done = match (&file, &want) {
            (Some(f), Want::Chosen(_)) => hear_file(f, noise, &mine, &mut tell),
            _ => hear(&want, noise, &mine, &mut tell),
        };
        let _ = to.send((id, Sound::Over(done.err().map_or_else(String::new, |e| why(&e)))));
    });
    Open(stop)
}

/// Says that some device came, went, or became the usual one.
#[implement(IMMNotificationClient)]
pub struct Watch<F: Fn() + Send + Sync + 'static>(pub F);

impl<F: Fn() + Send + Sync + 'static> IMMNotificationClient_Impl for Watch_Impl<F> {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

