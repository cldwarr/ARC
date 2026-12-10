//! Wi‑Fi for ARC's own network panel: Native Wifi (`wlanapi`), documented.
//!
//! - List: `WlanScan` (asynchronous: the next read sees fresher results) and
//!   `WlanGetAvailableNetworkList`, merged by SSID (Windows lists a network
//!   once per profile and once without).
//! - Connect: a saved profile by name; otherwise a new profile from
//!   [`profile_xml`] (open, WPA2/WPA3 personal) and then connect. Enterprise
//!   networks need Windows Settings.
//! - Since Windows 11 24H2 the network list needs the location permission for
//!   desktop apps; without it the list fails with `ERROR_ACCESS_DENIED`, which
//!   is reported as [`WifiList::denied`].
//!
//! Passwords are passed straight into the profile and never logged.

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK,
    DOT11_AUTH_ALGO_WPA3_SAE, DOT11_AUTH_ALGORITHM, WLAN_AVAILABLE_NETWORK,
    WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
    WlanCloseHandle, WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, WlanSetProfile,
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile,
};
use windows::core::{GUID, HSTRING, PCWSTR};

use crate::PlatformError;

/// A network in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0–100.
    pub signal: u8,
    pub secured: bool,
    /// Windows has a saved profile for it.
    pub known: bool,
    pub connected: bool,
    /// ARC can join it with at most a password (not enterprise).
    pub supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WifiList {
    /// A Wi‑Fi adapter exists.
    pub present: bool,
    /// The list needs the location permission (Windows 11 24H2+).
    pub denied: bool,
    pub networks: Vec<WifiNetwork>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Auth {
    Open,
    WpaPsk,
    Wpa2Psk,
    Wpa3Sae,
    Other,
}

fn auth_of(algorithm: DOT11_AUTH_ALGORITHM, secured: bool) -> Auth {
    match algorithm {
        DOT11_AUTH_ALGO_80211_OPEN if !secured => Auth::Open,
        DOT11_AUTH_ALGO_WPA_PSK => Auth::WpaPsk,
        DOT11_AUTH_ALGO_RSNA_PSK => Auth::Wpa2Psk,
        DOT11_AUTH_ALGO_WPA3_SAE => Auth::Wpa3Sae,
        _ => Auth::Other,
    }
}

/// An open WLAN client handle, closed on drop.
struct Client(HANDLE);

impl Client {
    fn open() -> Result<Self, PlatformError> {
        let mut version = 0u32;
        let mut handle = HANDLE::default();
        // SAFETY: out-parameters point to locals.
        let err = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
        if err != 0 {
            return Err(PlatformError::win32("WlanOpenHandle", err));
        }
        Ok(Self(handle))
    }

    /// The first Wi‑Fi interface.
    fn interface(&self) -> Result<Option<GUID>, PlatformError> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: the list is allocated by wlanapi and freed exactly once.
        unsafe {
            let err = WlanEnumInterfaces(self.0, None, &mut list);
            if err != 0 || list.is_null() {
                return Err(PlatformError::win32("WlanEnumInterfaces", err));
            }
            let guid =
                ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(list as *const _);
            Ok(guid)
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the handle came from WlanOpenHandle and is closed once.
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

fn ssid_of(network: &WLAN_AVAILABLE_NETWORK) -> String {
    let len = (network.dot11Ssid.uSSIDLength as usize).min(32);
    String::from_utf8_lossy(&network.dot11Ssid.ucSSID[..len]).into_owned()
}

fn wide_str(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Raw networks in range (one entry per profile).
struct Entry {
    ssid: String,
    profile: Option<String>,
    signal: u8,
    secured: bool,
    connected: bool,
    auth: Auth,
}

/// `ERROR_BAD_COMMAND`: the adapter is busy (a scan is starting); retried.
const BUSY: u32 = 22;

fn entries(client: &Client, guid: &GUID) -> Result<Vec<Entry>, u32> {
    let mut attempt = 0;
    loop {
        match entries_once(client, guid) {
            Err(BUSY) if attempt < 3 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            result => return result,
        }
    }
}

fn entries_once(client: &Client, guid: &GUID) -> Result<Vec<Entry>, u32> {
    let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    // SAFETY: the list is allocated by wlanapi, read within its item count and
    // freed exactly once.
    unsafe {
        let err = WlanGetAvailableNetworkList(client.0, guid, 0, None, &mut list);
        if err != 0 || list.is_null() {
            return Err(err);
        }
        let count = (*list).dwNumberOfItems as usize;
        let first = (*list).Network.as_ptr();
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let n = &*first.add(i);
            let ssid = ssid_of(n);
            if ssid.is_empty() {
                continue; // hidden network
            }
            let secured = n.bSecurityEnabled.as_bool();
            out.push(Entry {
                ssid,
                profile: (n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0)
                    .then(|| wide_str(&n.strProfileName))
                    .filter(|p| !p.is_empty()),
                signal: n.wlanSignalQuality.min(100) as u8,
                secured,
                connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                auth: auth_of(n.dot11DefaultAuthAlgorithm, secured),
            });
        }
        WlanFreeMemory(list as *const _);
        Ok(out)
    }
}

/// Pure: one network per SSID, the connected one first, then by signal.
fn merge(entries: Vec<Entry>) -> Vec<WifiNetwork> {
    let mut out: Vec<WifiNetwork> = Vec::new();
    for e in entries {
        let supported = e.profile.is_some() || e.auth != Auth::Other;
        if let Some(n) = out.iter_mut().find(|n| n.ssid == e.ssid) {
            n.signal = n.signal.max(e.signal);
            n.known |= e.profile.is_some();
            n.connected |= e.connected;
            n.secured |= e.secured;
            n.supported |= supported;
        } else {
            out.push(WifiNetwork {
                ssid: e.ssid,
                signal: e.signal,
                secured: e.secured,
                known: e.profile.is_some(),
                connected: e.connected,
                supported,
            });
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    out
}

/// Networks in range. With `scan`, also asks the adapter for a new scan
/// (results show up on a later call, a few seconds on).
pub fn networks(scan: bool) -> Result<WifiList, PlatformError> {
    let client = Client::open()?;
    let Some(guid) = client.interface()? else {
        return Ok(WifiList::default());
    };
    if scan {
        // SAFETY: plain call with a valid handle and interface.
        let _ = unsafe { WlanScan(client.0, &guid, None, None, None) };
    }
    match entries(&client, &guid) {
        Ok(entries) => Ok(WifiList {
            present: true,
            denied: false,
            networks: merge(entries),
        }),
        Err(err) if err == ERROR_ACCESS_DENIED.0 => Ok(WifiList {
            present: true,
            denied: true,
            networks: Vec::new(),
        }),
        Err(err) => Err(PlatformError::win32("WlanGetAvailableNetworkList", err)),
    }
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Whether `password` is a valid WPA personal key: 8–63 characters, or 64
/// hex digits.
pub fn valid_passphrase(password: &str) -> bool {
    let len = password.chars().count();
    (8..=63).contains(&len) || (len == 64 && password.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Pure: a WLAN profile for a personal network (the Native Wifi schema).
fn profile_xml(ssid: &str, auth: Auth, password: Option<&str>) -> Option<String> {
    let name = xml_escape(ssid);
    let hex: String = ssid.bytes().map(|b| format!("{b:02X}")).collect();
    let (authentication, encryption) = match auth {
        Auth::Open => ("open", "none"),
        Auth::WpaPsk => ("WPAPSK", "TKIP"),
        Auth::Wpa2Psk => ("WPA2PSK", "AES"),
        Auth::Wpa3Sae => ("WPA3SAE", "AES"),
        Auth::Other => return None,
    };
    let key = match (auth, password) {
        (Auth::Open, _) => String::new(),
        (_, Some(p)) if valid_passphrase(p) => {
            let kind = if p.len() == 64 {
                "networkKey"
            } else {
                "passPhrase"
            };
            format!(
                "<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
                xml_escape(p)
            )
        }
        _ => return None,
    };
    Some(format!(
        "<?xml version=\"1.0\"?>\
<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
<name>{name}</name>\
<SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID></SSIDConfig>\
<connectionType>ESS</connectionType><connectionMode>auto</connectionMode>\
<MSM><security><authEncryption><authentication>{authentication}</authentication>\
<encryption>{encryption}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM>\
</WLANProfile>"
    ))
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("no Wi‑Fi adapter")]
    NoAdapter,
    #[error("the network is not in range")]
    NotInRange,
    #[error("a password is needed")]
    NeedsPassword,
    #[error("the password is not a valid network key")]
    BadPassword,
    #[error("the network needs Windows Settings (enterprise sign-in)")]
    Unsupported,
    #[error(transparent)]
    Platform(#[from] PlatformError),
}

/// Starts joining `ssid` (asynchronous: the result shows in [`networks`]).
/// Returns whether ARC created a new profile, which [`forget`] can remove if
/// joining fails.
pub fn connect(ssid: &str, password: Option<&str>) -> Result<bool, ConnectError> {
    let client = Client::open()?;
    let guid = client.interface()?.ok_or(ConnectError::NoAdapter)?;
    let entries = entries(&client, &guid)
        .map_err(|e| PlatformError::win32("WlanGetAvailableNetworkList", e))?;
    let mut same = entries.iter().filter(|e| e.ssid == ssid).peekable();
    let first = same.peek().ok_or(ConnectError::NotInRange)?;
    let auth = first.auth;
    let known = entries
        .iter()
        .find(|e| e.ssid == ssid && e.profile.is_some())
        .and_then(|e| e.profile.clone());

    let (profile, created) = match (known, password) {
        // A saved network, and no new password to replace it with.
        (Some(profile), None) => (profile, false),
        (_, password) => {
            if auth == Auth::Other {
                return Err(ConnectError::Unsupported);
            }
            if auth != Auth::Open {
                match password {
                    None => return Err(ConnectError::NeedsPassword),
                    Some(p) if !valid_passphrase(p) => return Err(ConnectError::BadPassword),
                    Some(_) => {}
                }
            }
            let xml = profile_xml(ssid, auth, password).ok_or(ConnectError::BadPassword)?;
            let mut reason = 0u32;
            // SAFETY: strings outlive the call; `reason` is a local.
            let err = unsafe {
                WlanSetProfile(
                    client.0,
                    &guid,
                    0,
                    &HSTRING::from(xml),
                    PCWSTR::null(),
                    true,
                    None,
                    &mut reason,
                )
            };
            if err != 0 {
                return Err(PlatformError::win32(
                    "WlanSetProfile",
                    format!("{err} (reason {reason})"),
                )
                .into());
            }
            (ssid.to_owned(), true)
        }
    };

    let profile_w = HSTRING::from(profile.as_str());
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(profile_w.as_ptr()),
        dot11BssType: dot11_BSS_type_infrastructure,
        ..Default::default()
    };
    // SAFETY: `params` and the profile name outlive the call.
    let err = unsafe { WlanConnect(client.0, &guid, &params, None) };
    if err != 0 {
        return Err(PlatformError::win32("WlanConnect", err).into());
    }
    Ok(created)
}

/// Disconnects the Wi‑Fi adapter.
pub fn disconnect() -> Result<(), PlatformError> {
    let client = Client::open()?;
    let Some(guid) = client.interface()? else {
        return Ok(());
    };
    // SAFETY: plain call with a valid handle and interface.
    let err = unsafe { WlanDisconnect(client.0, &guid, None) };
    if err != 0 {
        return Err(PlatformError::win32("WlanDisconnect", err));
    }
    Ok(())
}

/// Removes the saved profile named `ssid` (a failed new connection).
pub fn forget(ssid: &str) -> Result<(), PlatformError> {
    let client = Client::open()?;
    let Some(guid) = client.interface()? else {
        return Ok(());
    };
    // SAFETY: the name outlives the call.
    let err = unsafe { WlanDeleteProfile(client.0, &guid, &HSTRING::from(ssid), None) };
    if err != 0 {
        return Err(PlatformError::win32("WlanDeleteProfile", err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(ssid: &str, signal: u8, profile: bool, connected: bool) -> Entry {
        Entry {
            ssid: ssid.into(),
            profile: profile.then(|| ssid.to_owned()),
            signal,
            secured: true,
            connected,
            auth: Auth::Wpa2Psk,
        }
    }

    #[test]
    fn merges_by_ssid_and_sorts() {
        let merged = merge(vec![
            entry("Cafe", 40, false, false),
            entry("Home", 70, true, false),
            entry("Home", 75, false, false),
            entry("Work", 30, true, true),
        ]);
        let names: Vec<&str> = merged.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["Work", "Home", "Cafe"]);
        assert_eq!(merged[1].signal, 75);
        assert!(merged[1].known);
    }

    #[test]
    fn passphrase_rules() {
        assert!(!valid_passphrase("short"));
        assert!(valid_passphrase("eight888"));
        assert!(valid_passphrase(&"a".repeat(63)));
        assert!(!valid_passphrase(&"z".repeat(64)));
        assert!(valid_passphrase(&"ab".repeat(32)));
    }

    #[test]
    fn profile_escapes_and_encodes() {
        let xml = profile_xml("A&B <net>", Auth::Wpa2Psk, Some("p\"ss<word>")).expect("xml");
        assert!(xml.contains("<name>A&amp;B &lt;net&gt;</name>"));
        assert!(xml.contains("<hex>412642203C6E65743E</hex>"));
        assert!(xml.contains("<keyMaterial>p&quot;ss&lt;word&gt;</keyMaterial>"));
        assert!(xml.contains("WPA2PSK"));
        assert!(profile_xml("x", Auth::Wpa2Psk, Some("short")).is_none());
        assert!(profile_xml("x", Auth::Other, Some("longenough")).is_none());
        let open = profile_xml("Free", Auth::Open, None).expect("open");
        assert!(
            open.contains("<authentication>open</authentication>") && !open.contains("sharedKey")
        );
    }
}

#[cfg(test)]
mod live {
    /// Reads only: lists networks (prints counts, not names).
    #[test]
    #[ignore = "needs a Wi-Fi adapter"]
    fn lists_networks() {
        let list = super::networks(true).expect("list");
        eprintln!(
            "present={} denied={} networks={} known={}",
            list.present,
            list.denied,
            list.networks.len(),
            list.networks.iter().filter(|n| n.known).count()
        );
    }
}
