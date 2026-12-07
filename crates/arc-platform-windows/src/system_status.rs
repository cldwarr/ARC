//! Volume, network and battery for ARC's own system indicators
//! (docs/windows-compatibility/system-tray.md §3). Documented APIs only, all
//! event-driven:
//!
//! - Volume: Core Audio (`IAudioEndpointVolume` + `IAudioEndpointVolumeCallback`,
//!   `IMMNotificationClient` for default-device changes).
//! - Network: `NotifyNetworkConnectivityHintChange` (Windows 10 2004+), adapter
//!   type from the best route's interface (`GetBestInterface`, `GetIfEntry2`).
//! - Battery: `GetSystemPowerStatus`; change notifications come from the
//!   `arc-shell-events` window (`ShellEvent::PowerChanged`), which calls
//!   [`SystemStatusMonitor::refresh`].
//!
//! One thread (`arc-system-status`, COM STA) owns the COM objects. Callbacks
//! arrive on system threads and only queue a signal; the thread then reads
//! the full status and reports it when it changed.

use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, NO_ERROR};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, FreeMibTable, GetBestInterface, GetIfEntry2, GetIfTable2,
    GetNetworkConnectivityHint, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_ROW2,
    MIB_IF_TABLE2, NotifyNetworkConnectivityHintChange,
};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, MediaConnectStateConnected};
use windows::Win32::Networking::WinSock::{
    NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintConstrainedInternetAccess,
    NetworkConnectivityLevelHintInternetAccess, NetworkConnectivityLevelHintLocalAccess,
    NetworkConnectivityLevelHintNone,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::core::{PCWSTR, implement};

use crate::worker::ComApartment;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    /// 0.0–1.0, as the Windows volume slider.
    pub level: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkKind {
    Ethernet,
    Wifi,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connectivity {
    /// No network.
    None,
    /// A network without internet access.
    Local,
    /// Internet access (possibly constrained, e.g. a captive portal).
    Internet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Network {
    pub connectivity: Connectivity,
    /// The adapter of the default route; `None` when offline.
    pub kind: Option<NetworkKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// 0–100; `None` when Windows does not know.
    pub percent: Option<u8>,
    pub charging: bool,
    pub on_ac: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemStatus {
    /// `None` when there is no default playback device.
    pub volume: Option<Volume>,
    pub network: Network,
    /// `None` on machines without a battery.
    pub battery: Option<Battery>,
}

enum Signal {
    Volume,
    DefaultDeviceChanged,
    Network,
    Refresh,
    SetVolume(f32),
    SetMuted(bool),
    Stop,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    tx: Sender<Signal>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        let _ = self.tx.send(Signal::Volume);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceCallback {
    tx: Sender<Signal>,
}

impl IMMNotificationClient_Impl for DeviceCallback_Impl {
    fn OnDeviceStateChanged(
        &self,
        _id: &PCWSTR,
        _state: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        // Re-binding is not allowed inside the callback; the thread does it.
        if flow == eRender && role == eConsole {
            let _ = self.tx.send(Signal::DefaultDeviceChanged);
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _id: &PCWSTR,
        _key: &windows::Win32::Foundation::PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

unsafe extern "system" fn network_changed(
    context: *const c_void,
    _hint: NL_NETWORK_CONNECTIVITY_HINT,
) {
    // SAFETY: `context` is the Box<Sender> leaked in `run`, freed only after
    // the subscription is cancelled.
    let tx = unsafe { &*context.cast::<Sender<Signal>>() };
    let _ = tx.send(Signal::Network);
}

/// Runs `arc-system-status` until dropped; reports every status change.
pub struct SystemStatusMonitor {
    tx: Sender<Signal>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for SystemStatusMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemStatusMonitor")
            .finish_non_exhaustive()
    }
}

impl SystemStatusMonitor {
    /// `report` runs on the monitor thread with the first status and after
    /// every change.
    pub fn start(report: impl Fn(SystemStatus) + Send + 'static) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread_tx = tx.clone();
        let thread = std::thread::Builder::new()
            .name("arc-system-status".into())
            .spawn(move || run(rx, thread_tx, report))?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }

    /// Re-reads everything (e.g. after a power notification).
    pub fn refresh(&self) {
        let _ = self.tx.send(Signal::Refresh);
    }

    /// Sets the default playback device's volume (0.0–1.0).
    pub fn set_volume(&self, level: f32) {
        let _ = self.tx.send(Signal::SetVolume(level.clamp(0.0, 1.0)));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.tx.send(Signal::SetMuted(muted));
    }
}

impl Drop for SystemStatusMonitor {
    fn drop(&mut self) {
        let _ = self.tx.send(Signal::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The default playback endpoint and its change subscription.
struct Endpoint {
    volume: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Endpoint {
    fn bind(enumerator: &IMMDeviceEnumerator, tx: &Sender<Signal>) -> Option<Self> {
        // SAFETY: COM calls on interfaces owned by this thread.
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let callback: IAudioEndpointVolumeCallback = VolumeCallback { tx: tx.clone() }.into();
            if let Err(err) = volume.RegisterControlChangeNotify(&callback) {
                tracing::warn!(error = %err, "volume change notifications unavailable");
            }
            Some(Self { volume, callback })
        }
    }

    fn read(&self) -> Option<Volume> {
        // SAFETY: COM calls on interfaces owned by this thread.
        unsafe {
            Some(Volume {
                level: self.volume.GetMasterVolumeLevelScalar().ok()?,
                muted: self.volume.GetMute().ok()?.as_bool(),
            })
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: unregisters the callback registered in `bind`.
        let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
    }
}

fn run(rx: Receiver<Signal>, tx: Sender<Signal>, report: impl Fn(SystemStatus)) {
    let _com = ComApartment::enter();

    // SAFETY: creating the enumerator on this COM thread.
    let enumerator: Option<IMMDeviceEnumerator> =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .inspect_err(|err| tracing::warn!(error = %err, "Core Audio unavailable"))
            .ok();
    let device_callback: IMMNotificationClient = DeviceCallback { tx: tx.clone() }.into();
    if let Some(enumerator) = &enumerator {
        // SAFETY: registers a callback object that lives until it is unregistered below.
        if let Err(err) =
            unsafe { enumerator.RegisterEndpointNotificationCallback(&device_callback) }
        {
            tracing::warn!(error = %err, "audio device notifications unavailable");
        }
    }
    let mut endpoint = enumerator.as_ref().and_then(|e| Endpoint::bind(e, &tx));

    let context = Box::into_raw(Box::new(tx.clone()));
    let mut network_handle = HANDLE::default();
    // SAFETY: `context` stays valid until CancelMibChangeNotify2 below.
    let status = unsafe {
        NotifyNetworkConnectivityHintChange(
            Some(network_changed),
            Some(context.cast_const().cast()),
            0,
            &mut network_handle,
        )
    };
    let network_subscribed = status == NO_ERROR;
    if !network_subscribed {
        tracing::warn!(?status, "network change notifications unavailable");
    }

    let mut last: Option<SystemStatus> = None;
    let mut publish = |endpoint: &Option<Endpoint>| {
        let status = SystemStatus {
            volume: endpoint.as_ref().and_then(Endpoint::read),
            network: network(),
            battery: battery(),
        };
        if last != Some(status) {
            last = Some(status);
            report(status);
        }
    };
    publish(&endpoint);
    tracing::info!("arc-system-status started");

    'outer: while let Ok(first) = rx.recv() {
        // Coalesce bursts (a volume drag sends dozens of notifications).
        let mut batch = vec![first];
        loop {
            match rx.recv_timeout(Duration::from_millis(30)) {
                Ok(signal) => batch.push(signal),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break 'outer,
            }
        }
        for signal in batch {
            match signal {
                Signal::Stop => break 'outer,
                Signal::DefaultDeviceChanged => {
                    // Unsubscribe from the old device before binding the new one.
                    drop(endpoint.take());
                    endpoint = enumerator.as_ref().and_then(|e| Endpoint::bind(e, &tx));
                }
                Signal::SetVolume(level) => {
                    if let Some(e) = &endpoint {
                        // SAFETY: COM call on an interface owned by this thread.
                        if let Err(err) =
                            unsafe { e.volume.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
                        {
                            tracing::warn!(error = %err, "could not set the volume");
                        }
                    }
                }
                Signal::SetMuted(muted) => {
                    if let Some(e) = &endpoint {
                        // SAFETY: COM call on an interface owned by this thread.
                        if let Err(err) = unsafe { e.volume.SetMute(muted, std::ptr::null()) } {
                            tracing::warn!(error = %err, "could not change mute");
                        }
                    }
                }
                Signal::Volume | Signal::Network | Signal::Refresh => {}
            }
        }
        publish(&endpoint);
    }

    // SAFETY: cancels the subscription before freeing its context; unregisters
    // the device callback registered above.
    unsafe {
        if network_subscribed {
            let _ = CancelMibChangeNotify2(network_handle);
        }
        drop(Box::from_raw(context));
        if let Some(enumerator) = &enumerator {
            let _ = enumerator.UnregisterEndpointNotificationCallback(&device_callback);
        }
    }
    drop(endpoint);
    tracing::info!("arc-system-status stopped");
}

fn network() -> Network {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: `hint` is a valid out pointer.
    let ok = unsafe { GetNetworkConnectivityHint(&mut hint) } == NO_ERROR;
    let connectivity = match hint.ConnectivityLevel {
        _ if !ok => Connectivity::None,
        l if l == NetworkConnectivityLevelHintInternetAccess
            || l == NetworkConnectivityLevelHintConstrainedInternetAccess =>
        {
            Connectivity::Internet
        }
        l if l == NetworkConnectivityLevelHintLocalAccess => Connectivity::Local,
        l if l == NetworkConnectivityLevelHintNone => Connectivity::None,
        // Unknown / hidden: treat as local until Windows decides.
        _ => Connectivity::Local,
    };
    let kind = (connectivity != Connectivity::None)
        .then(default_route_kind)
        .flatten();
    Network { connectivity, kind }
}

/// The type of the adapter Windows would use to reach the internet. Only a
/// routing-table lookup: nothing is sent.
fn default_route_kind() -> Option<NetworkKind> {
    let mut index = 0u32;
    // 1.1.1.1 in network byte order; any public address selects the default route.
    let destination = u32::from_ne_bytes([1, 1, 1, 1]);
    // SAFETY: `index` is a valid out pointer.
    if unsafe { GetBestInterface(destination, &mut index) } != NO_ERROR.0 {
        return None;
    }
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: index,
        ..Default::default()
    };
    // SAFETY: `row` has InterfaceIndex set and lives for the call.
    if unsafe { GetIfEntry2(&mut row) } != NO_ERROR {
        return None;
    }
    match kind_of(row.Type) {
        // A VPN or other virtual adapter carries the route: show the physical
        // connection underneath, as the Windows taskbar does.
        NetworkKind::Other if !is_hardware(&row) => {
            Some(physical_kind().unwrap_or(NetworkKind::Other))
        }
        kind => Some(kind),
    }
}

fn kind_of(if_type: u32) -> NetworkKind {
    match if_type {
        IF_TYPE_IEEE80211 => NetworkKind::Wifi,
        IF_TYPE_ETHERNET_CSMACD => NetworkKind::Ethernet,
        _ => NetworkKind::Other,
    }
}

/// `InterfaceAndOperStatusFlags.HardwareInterface` (bit 0).
fn is_hardware(row: &MIB_IF_ROW2) -> bool {
    row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
}

/// The connected physical adapter (Ethernet preferred over Wi-Fi), if any.
fn physical_kind() -> Option<NetworkKind> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: `table` is a valid out pointer; on success it is freed below
    // with FreeMibTable and not used afterwards.
    if unsafe { GetIfTable2(&mut table) } != NO_ERROR || table.is_null() {
        return None;
    }
    // SAFETY: GetIfTable2 returned a table of `NumEntries` rows laid out
    // contiguously after the header; it stays alive until FreeMibTable.
    let rows = unsafe {
        std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        )
    };
    let up = |kind: NetworkKind| {
        rows.iter().any(|r| {
            is_hardware(r)
                && r.OperStatus == IfOperStatusUp
                && r.MediaConnectState == MediaConnectStateConnected
                && kind_of(r.Type) == kind
        })
    };
    let kind = if up(NetworkKind::Ethernet) {
        Some(NetworkKind::Ethernet)
    } else if up(NetworkKind::Wifi) {
        Some(NetworkKind::Wifi)
    } else {
        None
    };
    // SAFETY: `table` came from GetIfTable2 and `rows` is not used after this.
    unsafe { FreeMibTable(table.cast()) };
    kind
}

/// `GetSystemPowerStatus` codes.
const BATTERY_FLAG_CHARGING: u8 = 8;
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
const BATTERY_FLAG_UNKNOWN: u8 = 255;

fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` is a valid out pointer.
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    if s.BatteryFlag == BATTERY_FLAG_UNKNOWN || s.BatteryFlag & BATTERY_FLAG_NO_BATTERY != 0 {
        return None;
    }
    Some(Battery {
        percent: (s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent),
        charging: s.BatteryFlag & BATTERY_FLAG_CHARGING != 0,
        on_ac: s.ACLineStatus == 1,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn reports_an_initial_status_and_stops() {
        let (tx, rx) = mpsc::channel();
        let monitor = super::SystemStatusMonitor::start(move |status| {
            let _ = tx.send(status);
        })
        .expect("start");
        let first = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("initial status");
        if let Some(volume) = first.volume {
            assert!((0.0..=1.0).contains(&volume.level));
        }
        monitor.refresh();
        drop(monitor); // must not hang
    }
}
