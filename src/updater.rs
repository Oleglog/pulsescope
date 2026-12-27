use serde::Deserialize;
use std::cmp::Ordering;
use std::ffi::{c_void, OsStr};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TokenUIAccess, TOKEN_QUERY};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

const REPO_API_LATEST: &str = "https://api.github.com/repos/Oleglog/pulsescope/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/Oleglog/pulsescope/releases";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UIACCESS_INSTALL_SUBDIR: &str = "PulseScope";

static UIA_INSTALLING: AtomicBool = AtomicBool::new(false);
static UIA_STATUS: OnceLock<Mutex<String>> = OnceLock::new();

fn uia_status_lock() -> &'static Mutex<String> {
    UIA_STATUS.get_or_init(|| Mutex::new(String::new()))
}

fn set_uia_status(msg: impl Into<String>) {
    if let Ok(mut g) = uia_status_lock().lock() {
        *g = msg.into();
    }
    REV.fetch_add(1, AtomicOrdering::Release);
}

pub fn uiaccess_status_message() -> String {
    uia_status_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn is_uiaccess_active() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| unsafe {
        let mut tok: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 || tok.is_null() {
            return false;
        }
        let mut val: u32 = 0;
        let mut ret: u32 = 0;
        let ok = GetTokenInformation(
            tok,
            TokenUIAccess,
            (&mut val as *mut u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
            &mut ret,
        ) != 0;
        CloseHandle(tok);
        ok && val != 0
    })
}

pub fn is_in_program_files(path: &Path) -> bool {
    let norm = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    if norm.starts_with("c:\\program files\\") || norm.starts_with("c:\\program files (x86)\\") {
        return true;
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(pf) = std::env::var_os(var) {
            let mut prefix = pf.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
            if !prefix.ends_with('\\') {
                prefix.push('\\');
            }
            if !prefix.is_empty() && norm.starts_with(&prefix) {
                return true;
            }
        }
    }
    false
}

pub fn uiaccess_install_path() -> PathBuf {
    let base = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    base.join(UIACCESS_INSTALL_SUBDIR).join("pulsescope.exe")
}

pub fn manifest_four_part_version(v: &str) -> String {
    let trimmed = v.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts: Vec<u32> = core
        .split('.')
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u32>().unwrap_or(0))
        .take(4)
        .collect();
    while parts.len() < 4 {
        parts.push(0);
    }
    format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], parts[3])
}

fn to_wide_os(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

const UIACCESS_PS_TEMPLATE: &str = r#"$ErrorActionPreference = 'Stop'
try { Wait-Process -Id __PID__ -ErrorAction SilentlyContinue } catch {}
Start-Sleep -Milliseconds 350

$src = __SRC__
$dst = __DST__
$bak = "$dst.bak"
$deleteSrc = __DEL_SRC__
$createShortcut = __SHORTCUT__

$dstDir = Split-Path -Parent $dst
New-Item -ItemType Directory -Path $dstDir -Force | Out-Null

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class PulseScopePeManifest {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    public static extern IntPtr BeginUpdateResourceW(string file, bool deleteExisting);
    [DllImport("kernel32.dll", SetLastError=true)]
    public static extern bool UpdateResourceW(IntPtr hUpdate, IntPtr type, IntPtr name, ushort lang, byte[] data, uint cb);
    [DllImport("kernel32.dll", SetLastError=true)]
    public static extern bool EndUpdateResourceW(IntPtr hUpdate, bool discard);

    public static void Embed(string exePath, byte[] xml) {
        IntPtr h = BeginUpdateResourceW(exePath, false);
        if (h == IntPtr.Zero) throw new Exception("BeginUpdateResourceW failed: " + Marshal.GetLastWin32Error());
        bool ok = UpdateResourceW(h, (IntPtr)24, (IntPtr)1, 1033, xml, (uint)xml.Length);
        if (!ok) {
            int err = Marshal.GetLastWin32Error();
            EndUpdateResourceW(h, true);
            throw new Exception("UpdateResourceW failed: " + err);
        }
        if (!EndUpdateResourceW(h, false)) {
            throw new Exception("EndUpdateResourceW failed: " + Marshal.GetLastWin32Error());
        }
    }
}
"@

$manifestXml = @'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="__VER4__" processorArchitecture="amd64" name="PulseScope" type="win32" />
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="true" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" />
    </application>
  </compatibility>
</assembly>
'@

try {
    $samePath = [string]::Equals([System.IO.Path]::GetFullPath($src), [System.IO.Path]::GetFullPath($dst), [System.StringComparison]::OrdinalIgnoreCase)
    if (Test-Path -LiteralPath $dst) {
        Copy-Item -LiteralPath $dst -Destination $bak -Force
    }
    if (-not $samePath) {
        Copy-Item -LiteralPath $src -Destination $dst -Force
    }

    $xmlBytes = [System.Text.Encoding]::UTF8.GetBytes($manifestXml)
    [PulseScopePeManifest]::Embed($dst, $xmlBytes)

    $certSubject = 'CN=PulseScope Local UIAccess'
    $cert = Get-ChildItem Cert:\LocalMachine\My | Where-Object { $_.Subject -eq $certSubject -and $_.HasPrivateKey } | Sort-Object NotAfter -Descending | Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Subject $certSubject -Type CodeSigningCert -CertStoreLocation 'Cert:\LocalMachine\My' -NotAfter (Get-Date).AddYears(10)
    }
    $thumb = $cert.Thumbprint
    $hasRoot = @(Get-ChildItem Cert:\LocalMachine\Root | Where-Object { $_.Thumbprint -eq $thumb }).Count -gt 0
    $hasPub = @(Get-ChildItem Cert:\LocalMachine\TrustedPublisher | Where-Object { $_.Thumbprint -eq $thumb }).Count -gt 0
    if (-not $hasRoot -or -not $hasPub) {
        $cerPath = Join-Path $env:TEMP ("pulsescope_uia_" + $PID + ".cer")
        try {
            Export-Certificate -Cert $cert -FilePath $cerPath -Force | Out-Null
            if (-not $hasRoot) { Import-Certificate -FilePath $cerPath -CertStoreLocation 'Cert:\LocalMachine\Root' | Out-Null }
            if (-not $hasPub) { Import-Certificate -FilePath $cerPath -CertStoreLocation 'Cert:\LocalMachine\TrustedPublisher' | Out-Null }
        } finally {
            Remove-Item -LiteralPath $cerPath -Force -ErrorAction SilentlyContinue
        }
    }

    $sig = Set-AuthenticodeSignature -FilePath $dst -Certificate $cert
    if ($sig.Status -ne 'Valid') {
        throw "Authenticode signature invalid: $($sig.Status) $($sig.StatusMessage)"
    }

    if ($createShortcut) {
        try {
            $ws = New-Object -ComObject WScript.Shell
            foreach ($dir in @([Environment]::GetFolderPath('Desktop'), (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'))) {
                if ($dir -and (Test-Path -LiteralPath $dir)) {
                    $lnk = $ws.CreateShortcut((Join-Path $dir 'PulseScope.lnk'))
                    $lnk.TargetPath = $dst
                    $lnk.WorkingDirectory = $dstDir
                    $lnk.Description = 'PulseScope (UIAccess)'
                    $lnk.Save()
                }
            }
        } catch {}
    }
} catch {
    if (Test-Path -LiteralPath $bak) {
        Copy-Item -LiteralPath $bak -Destination $dst -Force -ErrorAction SilentlyContinue
    }
} finally {
    if ($deleteSrc) {
        Remove-Item -LiteralPath $src -Force -ErrorAction SilentlyContinue
    }
}

Start-Process -FilePath $dst
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#;

fn build_uiaccess_ps_script(
    pid: u32,
    src_exe: &str,
    dst_exe: &str,
    version: &str,
    delete_src: bool,
    create_shortcut: bool,
) -> String {
    let body = UIACCESS_PS_TEMPLATE
        .replace("__PID__", &pid.to_string())
        .replace("__SRC__", &ps_quote(src_exe))
        .replace("__DST__", &ps_quote(dst_exe))
        .replace("__VER4__", &manifest_four_part_version(version))
        .replace("__DEL_SRC__", if delete_src { "$true" } else { "$false" })
        .replace("__SHORTCUT__", if create_shortcut { "$true" } else { "$false" });
    format!("\u{FEFF}{body}")
}

fn spawn_elevated_ps1(script_path: &Path) -> bool {
    let verb = to_wide_os("runas");
    let file = to_wide_os("powershell.exe");
    let params_s = format!(
        "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"",
        script_path.to_string_lossy()
    );
    let params = to_wide_os(&params_s);
    let res = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            ptr::null(),
            SW_HIDE,
        )
    };
    (res as usize) > 32
}

pub fn install_uiaccess_self() {
    if is_uiaccess_active() {
        return;
    }
    if UIA_INSTALLING
        .compare_exchange(false, true, AtomicOrdering::AcqRel, AtomicOrdering::Acquire)
        .is_err()
    {
        return;
    }
    let Ok(current_exe) = std::env::current_exe() else {
        UIA_INSTALLING.store(false, AtomicOrdering::Release);
        set_uia_status("Не найден путь к текущему .exe");
        return;
    };
    let dst_exe = uiaccess_install_path();
    let pid = std::process::id();
    let script_path = std::env::temp_dir().join(format!("pulsescope_uiaccess_install_{pid}.ps1"));
    let script = build_uiaccess_ps_script(
        pid,
        &current_exe.to_string_lossy(),
        &dst_exe.to_string_lossy(),
        env!("CARGO_PKG_VERSION"),
        false,
        true,
    );
    if fs::write(&script_path, script).is_err() {
        UIA_INSTALLING.store(false, AtomicOrdering::Release);
        set_uia_status("Не удалось создать скрипт установки");
        return;
    }
    if !spawn_elevated_ps1(&script_path) {
        let _ = fs::remove_file(&script_path);
        UIA_INSTALLING.store(false, AtomicOrdering::Release);
        set_uia_status("Отменено (нужны права администратора)");
        return;
    }
    set_uia_status("Установка в Program Files (UIAccess)...");
    EXIT_REQUESTED.store(true, AtomicOrdering::Release);
}

#[derive(Debug, Clone, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate {
        latest: String,
    },
    Available {
        latest: String,
        notes: String,
        download_url: String,
        expected_sha256: Option<String>,
        asset_size: u64,
    },
    Downloading {
        latest: String,
        pct: u8,
    },
    Installing {
        latest: String,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct UpdateSnapshot {
    pub current: &'static str,
    pub status: UpdateStatus,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

struct Shared {
    status: UpdateStatus,
    busy: bool,
}

static SHARED: OnceLock<Arc<Mutex<Shared>>> = OnceLock::new();
static REV: AtomicU64 = AtomicU64::new(1);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn take_exit_request() -> bool {
    EXIT_REQUESTED.swap(false, AtomicOrdering::AcqRel)
}

fn shared() -> &'static Arc<Mutex<Shared>> {
    SHARED.get_or_init(|| {
        Arc::new(Mutex::new(Shared {
            status: UpdateStatus::Idle,
            busy: false,
        }))
    })
}

fn set_status(status: UpdateStatus, busy: bool) {
    if let Ok(mut g) = shared().lock() {
        g.status = status;
        g.busy = busy;
    }
    REV.fetch_add(1, AtomicOrdering::Release);
}

pub fn state_rev() -> u64 {
    REV.load(AtomicOrdering::Acquire)
}

pub fn snapshot() -> UpdateSnapshot {
    let status = shared()
        .lock()
        .map(|g| g.status.clone())
        .unwrap_or_default();
    UpdateSnapshot {
        current: env!("CARGO_PKG_VERSION"),
        status,
    }
}

pub fn open_releases_page() {
    let _ = Command::new("explorer").arg(RELEASES_PAGE_URL).spawn();
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u64> {
        let trimmed = s.trim().trim_start_matches(['v', 'V']);
        let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
        core.split('.')
            .filter(|p| !p.is_empty())
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let max_len = va.len().max(vb.len()).max(3);
    for i in 0..max_len {
        let pa = va.get(i).copied().unwrap_or(0);
        let pb = vb.get(i).copied().unwrap_or(0);
        match pa.cmp(&pb) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

pub fn is_allowed_download_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => return false,
    };
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('?')
        || authority.contains('#')
    {
        return false;
    }
    let host = authority.to_ascii_lowercase();
    let path_only = path_and_query
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match host.as_str() {
        "github.com" => path_only.starts_with("/oleglog/pulsescope/releases/download/"),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => {
            path_only.len() > 1 && !path_only.contains("..")
        }
        _ => false,
    }
}

fn fetch_release_binary(agent: &ureq::Agent, initial_url: &str) -> Result<ureq::Response, String> {
    let mut current = initial_url.to_string();
    for _ in 0..5 {
        if !is_allowed_download_url(&current) {
            return Err("Отклонён небезопасный адрес загрузки".to_string());
        }
        match agent.get(&current).call() {
            Ok(resp) => {
                let code = resp.status();
                if matches!(code, 301 | 302 | 303 | 307 | 308) {
                    let Some(loc) = resp.header("Location") else {
                        return Err("Пустой редирект при загрузке".to_string());
                    };
                    current = loc.trim().to_string();
                    continue;
                }
                return Ok(resp);
            }
            Err(_) => return Err("Ошибка загрузки с GitHub".to_string()),
        }
    }
    Err("Слишком много редиректов при загрузке".to_string())
}

fn summarize_notes(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let cleaned = t
            .trim_start_matches(['-', '*', '•', ' '])
            .replace("**", "")
            .replace('`', "");
        if !cleaned.is_empty() {
            lines.push(cleaned);
            if lines.len() >= 3 {
                break;
            }
        }
    }
    let joined = lines.join(" · ");
    let mut chars = joined.chars();
    let truncated: String = chars.by_ref().take(180).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

pub fn check_for_updates() {
    {
        let Ok(mut g) = shared().lock() else {
            return;
        };
        if g.busy {
            return;
        }
        g.busy = true;
        g.status = UpdateStatus::Checking;
    }
    REV.fetch_add(1, AtomicOrdering::Release);

    let _ = thread::Builder::new()
        .name("pulsescope-update-check".to_string())
        .spawn(|| {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(10))
                .user_agent(concat!("PulseScope/", env!("CARGO_PKG_VERSION")))
                .build();

            let resp = agent
                .get(REPO_API_LATEST)
                .set("Accept", "application/vnd.github+json")
                .call();

            let body = match resp {
                Ok(r) => match r.into_json::<GhRelease>() {
                    Ok(rel) => rel,
                    Err(_) => {
                        set_status(
                            UpdateStatus::Error("Не удалось прочитать ответ GitHub".to_string()),
                            false,
                        );
                        return;
                    }
                },
                Err(ureq::Error::Status(404, _)) => {
                    set_status(
                        UpdateStatus::UpToDate {
                            latest: env!("CARGO_PKG_VERSION").to_string(),
                        },
                        false,
                    );
                    return;
                }
                Err(_) => {
                    set_status(
                        UpdateStatus::Error("Нет связи с GitHub".to_string()),
                        false,
                    );
                    return;
                }
            };

            let latest_clean = body.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
            if compare_versions(env!("CARGO_PKG_VERSION"), &latest_clean) != Ordering::Less {
                set_status(
                    UpdateStatus::UpToDate {
                        latest: latest_clean,
                    },
                    false,
                );
                return;
            }

            let Some(asset) = body
                .assets
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case("pulsescope.exe"))
            else {
                set_status(
                    UpdateStatus::Error(format!(
                        "В релизе v{latest_clean} нет файла pulsescope.exe"
                    )),
                    false,
                );
                return;
            };

            if !is_allowed_download_url(&asset.browser_download_url) {
                set_status(
                    UpdateStatus::Error("Отклонён небезопасный адрес загрузки".to_string()),
                    false,
                );
                return;
            }

            let expected_sha256 = asset.digest.as_deref().and_then(|d| {
                let s = d.trim();
                s.strip_prefix("sha256:")
                    .or_else(|| s.strip_prefix("SHA256:"))
                    .map(|h| h.trim().to_ascii_lowercase())
                    .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            });
            if expected_sha256.is_none() {
                set_status(
                    UpdateStatus::Error(
                        "В релизе нет SHA256 — установка отклонена".to_string(),
                    ),
                    false,
                );
                return;
            }

            set_status(
                UpdateStatus::Available {
                    latest: latest_clean,
                    notes: summarize_notes(&body.body),
                    download_url: asset.browser_download_url.clone(),
                    expected_sha256,
                    asset_size: asset.size,
                },
                false,
            );
        });
}

pub fn download_and_install() {
    let target = {
        let Ok(mut g) = shared().lock() else {
            return;
        };
        if g.busy {
            return;
        }
        let UpdateStatus::Available {
            ref latest,
            ref download_url,
            ref expected_sha256,
            asset_size,
            ..
        } = g.status
        else {
            return;
        };
        let t = (
            latest.clone(),
            download_url.clone(),
            expected_sha256.clone(),
            asset_size,
        );
        g.busy = true;
        g.status = UpdateStatus::Downloading {
            latest: t.0.clone(),
            pct: 0,
        };
        t
    };
    REV.fetch_add(1, AtomicOrdering::Release);

    let (latest, url, expected_sha, expected_size) = target;
    let _ = thread::Builder::new()
        .name("pulsescope-update-dl".to_string())
        .spawn(move || {
            if !is_allowed_download_url(&url) {
                set_status(
                    UpdateStatus::Error("Небезопасный URL обновления".to_string()),
                    false,
                );
                return;
            }
            let Ok(current_exe) = std::env::current_exe() else {
                set_status(
                    UpdateStatus::Error("Не найден путь к текущему .exe".to_string()),
                    false,
                );
                return;
            };
            let staged_path = std::env::temp_dir()
                .join(format!("pulsescope_update_{}.exe", std::process::id()));

            let Some(ref expected_sha_hex) = expected_sha else {
                set_status(
                    UpdateStatus::Error(
                        "Отсутствует SHA256 для проверки целостности".to_string(),
                    ),
                    false,
                );
                return;
            };
            let agent = ureq::AgentBuilder::new()
                .redirects(0)
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(30))
                .user_agent(concat!("PulseScope/", env!("CARGO_PKG_VERSION")))
                .build();

            let resp = match fetch_release_binary(&agent, &url) {
                Ok(r) => r,
                Err(msg) => {
                    set_status(UpdateStatus::Error(msg), false);
                    return;
                }
            };

            let total_size = resp
                .header("Content-Length")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(expected_size);

            let mut reader = resp.into_reader();
            let mut file = match File::create(&staged_path) {
                Ok(f) => f,
                Err(_) => {
                    set_status(
                        UpdateStatus::Error("Не удалось создать временный файл".to_string()),
                        false,
                    );
                    return;
                }
            };

            let mut hasher = Sha256::new();
            let mut buf = [0u8; 32 * 1024];
            let mut downloaded: u64 = 0;
            let mut last_pct: u8 = 0;
            let mut magic = [0u8; 2];
            let mut magic_len: usize = 0;

            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if magic_len < 2 {
                            let take = (2 - magic_len).min(n);
                            magic[magic_len..magic_len + take].copy_from_slice(&buf[..take]);
                            magic_len += take;
                        }
                        hasher.update(&buf[..n]);
                        if file.write_all(&buf[..n]).is_err() {
                            let _ = fs::remove_file(&staged_path);
                            set_status(
                                UpdateStatus::Error("Ошибка записи временного файла".to_string()),
                                false,
                            );
                            return;
                        }
                        downloaded = downloaded.saturating_add(n as u64);
                        if let Some(raw_pct) = downloaded.saturating_mul(100).checked_div(total_size) {
                            let pct = raw_pct.min(99) as u8;
                            if pct >= last_pct.saturating_add(2) || pct == 99 {
                                last_pct = pct;
                                set_status(
                                    UpdateStatus::Downloading {
                                        latest: latest.clone(),
                                        pct,
                                    },
                                    true,
                                );
                            }
                        }
                    }
                    Err(_) => {
                        let _ = fs::remove_file(&staged_path);
                        set_status(
                            UpdateStatus::Error("Загрузка прервана".to_string()),
                            false,
                        );
                        return;
                    }
                }
            }
            let _ = file.flush();
            drop(file);

            if downloaded < 64 * 1024 || magic != *b"MZ" {
                let _ = fs::remove_file(&staged_path);
                set_status(
                    UpdateStatus::Error("Скачанный файл повреждён".to_string()),
                    false,
                );
                return;
            }

            let actual_sha = hasher.finalize_hex();
            if actual_sha != *expected_sha_hex {
                let _ = fs::remove_file(&staged_path);
                set_status(
                    UpdateStatus::Error("Не совпала контрольная сумма SHA256".to_string()),
                    false,
                );
                return;
            }

            set_status(
                UpdateStatus::Installing {
                    latest: latest.clone(),
                },
                true,
            );

            let script_path = std::env::temp_dir()
                .join(format!("pulsescope_apply_{}.ps1", std::process::id()));
            let pid = std::process::id();
            let exe_s = current_exe.to_string_lossy();
            let staged_s = staged_path.to_string_lossy();
            let preserve_uiaccess = is_uiaccess_active() || is_in_program_files(&current_exe);

            let script = if preserve_uiaccess {
                build_uiaccess_ps_script(pid, &staged_s, &exe_s, &latest, true, false)
            } else {
                let bak_s = format!("{exe_s}.bak");
                // Save UTF-8 BOM PowerShell script so Cyrillic/space paths work reliably on Russian Windows
                format!(
                    "\u{FEFF}$ErrorActionPreference = 'Stop'\r\n\
                     try {{ Wait-Process -Id {pid} -ErrorAction SilentlyContinue }} catch {{}}\r\n\
                     Start-Sleep -Milliseconds 300\r\n\
                     $exe = {exe_q}\r\n\
                     $staged = {staged_q}\r\n\
                     $bak = {bak_q}\r\n\
                     try {{\r\n\
                       if (Test-Path -LiteralPath $exe) {{ Copy-Item -LiteralPath $exe -Destination $bak -Force }}\r\n\
                       Copy-Item -LiteralPath $staged -Destination $exe -Force\r\n\
                     }} catch {{\r\n\
                       if (Test-Path -LiteralPath $bak) {{ Copy-Item -LiteralPath $bak -Destination $exe -Force }}\r\n\
                     }} finally {{\r\n\
                       Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue\r\n\
                     }}\r\n\
                     Start-Process -FilePath $exe\r\n\
                     Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n",
                    exe_q = ps_quote(&exe_s),
                    staged_q = ps_quote(&staged_s),
                    bak_q = ps_quote(&bak_s),
                )
            };

            if fs::write(&script_path, script).is_err() {
                let _ = fs::remove_file(&staged_path);
                set_status(
                    UpdateStatus::Error("Не удалось подготовить скрипт обновления".to_string()),
                    false,
                );
                return;
            }

            let launched = if preserve_uiaccess {
                spawn_elevated_ps1(&script_path)
            } else {
                Command::new("powershell.exe")
                    .args([
                        "-NoProfile",
                        "-ExecutionPolicy",
                        "Bypass",
                        "-WindowStyle",
                        "Hidden",
                        "-File",
                        &script_path.to_string_lossy(),
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .is_ok()
            };
            if !launched {
                let _ = fs::remove_file(&staged_path);
                let _ = fs::remove_file(&script_path);
                set_status(
                    UpdateStatus::Error("Не удалось запустить установщик".to_string()),
                    false,
                );
                return;
            }

            EXIT_REQUESTED.store(true, AtomicOrdering::Release);
        });
}

// Compact FIPS 180-4 SHA-256 (avoids pulling an extra crate into CI)
struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            let j = i * 4;
            *slot = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for (&k, &wi) in SHA256_K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let next = [a, b, c, d, e, f, g, h];
        for (dst, add) in self.h.iter_mut().zip(next) {
            *dst = dst.wrapping_add(add);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.saturating_add(data.len() as u64);
        while !data.is_empty() {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
    }

    fn finalize_hex(mut self) -> String {
        let bit_len = self.total_len.saturating_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = String::with_capacity(64);
        for word in self.h {
            use std::fmt::Write as _;
            let _ = write!(out, "{word:08x}");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags_correctly() {
        assert_eq!(compare_versions("0.25.0", "v0.26.0"), Ordering::Less);
        assert_eq!(compare_versions("v0.25.0", "0.25.0"), Ordering::Equal);
        assert_eq!(compare_versions("0.25.2", "0.25.1"), Ordering::Greater);
        assert_eq!(compare_versions("0.9.0", "0.10.0"), Ordering::Less);
    }

    #[test]
    fn validates_github_download_hosts_only() {
        assert!(is_allowed_download_url(
            "https://github.com/Oleglog/pulsescope/releases/download/v0.26.0/pulsescope.exe"
        ));
        assert!(is_allowed_download_url(
            "https://objects.githubusercontent.com/abc/pulsescope.exe"
        ));
        assert!(is_allowed_download_url(
            "https://release-assets.githubusercontent.com/abc/pulsescope.exe"
        ));
        assert!(!is_allowed_download_url(
            "http://github.com/Oleglog/pulsescope/releases/download/v0.26.0/pulsescope.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/other/repo/releases/download/v1.0.0/pulsescope.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com:443/Oleglog/pulsescope/releases/download/v1.0.0/pulsescope.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com@evil.example/pulsescope.exe"
        ));
        assert!(!is_allowed_download_url(
            "https://objects.githubusercontent.com/../evil.exe"
        ));
        assert!(!is_allowed_download_url("https://evil.example/pulsescope.exe"));
    }

    #[test]
    fn sha256_matches_nist_abc_vector() {
        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(
            h.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn is_in_program_files_matches_standard_paths() {
        assert!(is_in_program_files(Path::new(r"C:\Program Files\PulseScope\pulsescope.exe")));
        assert!(is_in_program_files(Path::new(r"c:\program files (x86)\PulseScope\pulsescope.exe")));
        assert!(!is_in_program_files(Path::new(r"C:\Users\Admin\Downloads\pulsescope.exe")));
    }

    #[test]
    fn manifest_four_part_version_formats_cleanly() {
        assert_eq!(manifest_four_part_version("0.47.0"), "0.47.0.0");
        assert_eq!(manifest_four_part_version("v1.2.3-beta"), "1.2.3.0");
        assert_eq!(manifest_four_part_version("2.5"), "2.5.0.0");
    }

    #[test]
    fn uiaccess_script_contains_manifest_and_signing() {
        let s = build_uiaccess_ps_script(
            1234,
            r"C:\Temp\a'b.exe",
            r"C:\Program Files\PulseScope\pulsescope.exe",
            "0.47.0",
            true,
            true,
        );
        assert!(s.starts_with('\u{FEFF}'));
        assert!(s.contains("Wait-Process -Id 1234"));
        assert!(s.contains(r"'C:\Temp\a''b.exe'"));
        assert!(s.contains(r#"uiAccess="true""#));
        assert!(s.contains(r#"version="0.47.0.0""#));
        assert!(s.contains("Set-AuthenticodeSignature"));
        assert!(s.contains("$deleteSrc = $true"));
        assert!(s.contains("$createShortcut = $true"));
    }
}
