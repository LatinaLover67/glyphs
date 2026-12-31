//! Sound on Windows: the microphones, the loudspeaker and the voice that Windows has.
use crate::{
    ear::Clean,
    mic::{Input, Sound, Want},
    say::RATE,
};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Devices::Properties::DEVPKEY_Device_FriendlyName,
        Foundation::{CloseHandle, E_ACCESSDENIED, PROPERTYKEY, WAIT_OBJECT_0},
        Media::{
            Audio::*,
            Speech::{ISpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpVoice},
        },
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::{Error, GUID, HRESULT, PCWSTR, PWSTR, Result, implement},
};

/// What Windows says when there is no device.
const E_NOTFOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// The part of it that says how it is connected.
const PLUGGED: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc), pid: 2 };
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

fn listed(from: &IMMDeviceEnumerator) -> Result<Vec<Input>> {
    unsafe {
        let all = from.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        Ok((0..all.GetCount()?).filter_map(|i| about(&all.Item(i).ok()?).ok()).collect())
    }
}

fn first(from: &IMMDeviceEnumerator) -> String {
    unsafe { from.GetDefaultAudioEndpoint(eCapture, eConsole).and_then(|d| d.GetId()).map(text).unwrap_or_default() }
}

pub fn inputs() -> Vec<Input> {
    devices().and_then(|d| listed(&d)).unwrap_or_default()
}

pub fn usual() -> String {
    devices().map_or_else(|_| String::new(), |d| first(&d))
}

/// In words that the app knows from browsers.
fn why(e: &Error) -> String {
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

fn format(rate: u32) -> WAVEFORMATEX {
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
            let first = first(&all);
            let mut some: Vec<Input> = listed(&all)?;
            some.retain(|i| !besides.contains(&i.id) && i.helps());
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

pub fn hear(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> std::result::Result<(), String> {
    com();
    listen(want, noise, stop, to).map_err(|e| why(&e))
}

fn listen(want: &Want, noise: bool, stop: &AtomicBool, to: &mut dyn FnMut(Sound) -> bool) -> Result<()> {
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
                    clean.push(sound, |p| wanted &= to(Sound::Piece(p)));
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

/// Says that some device came, went, or became the usual one.
#[implement(IMMNotificationClient)]
struct Watch<F: Fn() + Send + Sync + 'static>(F);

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

/// Calls it whenever some device came, went, or became the usual one, for as long as the program runs.
pub fn watch(on: impl Fn() + Send + Sync + 'static) {
    com();
    if let Ok(all) = devices() {
        let watch: IMMNotificationClient = Watch(on).into();
        let _ = unsafe { all.RegisterEndpointNotificationCallback(&watch) };
        // Both are meant to stay until the end.
        std::mem::forget((all, watch));
    }
}

// ---- What is heard of Glyphs -----------------------------------------------------------------------------

/// The loudspeaker. It closes when it is dropped, and is silent at once.
pub struct Out {
    client: IAudioClient,
    to: IAudioRenderClient,
    room: u32,
    runs: bool,
}

impl Out {
    pub fn open() -> Option<Self> {
        Self::start().ok()
    }
    /// True while something of it can still be heard, and none when it was unplugged.
    pub fn fill(&mut self, from: &mut VecDeque<f32>) -> Option<bool> {
        self.pour(from).ok()
    }
    fn start() -> Result<Self> {
        unsafe {
            let client: IAudioClient = devices()?.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 2_000_000, 0, &format(RATE), None)?;
            Ok(Self { to: client.GetService()?, room: client.GetBufferSize()?, client, runs: false })
        }
    }
    fn pour(&mut self, from: &mut VecDeque<f32>) -> Result<bool> {
        unsafe {
            let still = self.client.GetCurrentPadding()?;
            let n = (self.room - still).min(from.len() as u32);
            if n > 0 {
                let p = self.to.GetBuffer(n)?.cast::<f32>();
                for (i, v) in from.drain(..n as usize).enumerate() {
                    p.add(i).write(v);
                }
                self.to.ReleaseBuffer(n, 0)?;
                if !self.runs {
                    self.client.Start()?;
                    self.runs = true;
                }
            }
            Ok(still + n > 0)
        }
    }
}
impl Drop for Out {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

/// Something the voice of Windows says. It is silent as soon as this is dropped.
pub struct Voice(ISpVoice);

impl Voice {
    pub fn speak(text: &str, rate: f64) -> Option<Self> {
        speaks(text, rate).ok().map(Self)
    }
    pub fn done(&mut self) -> bool {
        unsafe { WaitForSingleObject(self.0.SpeakCompleteEvent(), 0) == WAIT_OBJECT_0 }
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None) };
    }
}

fn speaks(text: &str, rate: f64) -> Result<ISpVoice> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let v: ISpVoice = CoCreateInstance(&SpVoice, None, CLSCTX_ALL)?;
        // Ten steps are three times as fast.
        v.SetRate((rate.max(0.1).log(3.0) * 10.0).round().clamp(-10.0, 10.0) as i32)?;
        v.Speak(PCWSTR(wide.as_ptr()), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None)?;
        Ok(v)
    }
}
