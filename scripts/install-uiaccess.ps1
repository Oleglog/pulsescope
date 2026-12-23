param(
    [string]$SourceExe = ""
)

$ErrorActionPreference = "Stop"

# Re-launch elevated if not running as Administrator
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"")
    if ($SourceExe) { $argList += @("-SourceExe", "`"$SourceExe`"") }
    Start-Process -FilePath "powershell.exe" -Verb RunAs -ArgumentList $argList
    exit 0
}

if (-not $SourceExe) {
    $candidates = @(
        (Join-Path $PSScriptRoot "..\target\release\pulsescope.exe"),
        (Join-Path $env:USERPROFILE "Downloads\pulsescope.exe"),
        "C:\Program Files\PulseScope\pulsescope.exe"
    )
    $SourceExe = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}

if (-not $SourceExe -or -not (Test-Path -LiteralPath $SourceExe)) {
    throw "pulsescope.exe not found. Pass -SourceExe <path-to-pulsescope.exe>."
}

$dstDir = Join-Path $env:ProgramFiles "PulseScope"
$dstExe = Join-Path $dstDir "pulsescope.exe"
$bakExe = "$dstExe.bak"
New-Item -ItemType Directory -Path $dstDir -Force | Out-Null

Get-Process -Name "pulsescope*" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 350

$samePath = [string]::Equals(
    [System.IO.Path]::GetFullPath($SourceExe),
    [System.IO.Path]::GetFullPath($dstExe),
    [System.StringComparison]::OrdinalIgnoreCase
)
if (Test-Path -LiteralPath $dstExe) {
    Copy-Item -LiteralPath $dstExe -Destination $bakExe -Force
}
if (-not $samePath) {
    Copy-Item -LiteralPath $SourceExe -Destination $dstExe -Force
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class PulseScopePeManifestCli {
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
  <assemblyIdentity version="0.47.0.0" processorArchitecture="amd64" name="PulseScope" type="win32" />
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

[PulseScopePeManifestCli]::Embed($dstExe, [System.Text.Encoding]::UTF8.GetBytes($manifestXml))

$certSubject = "CN=PulseScope Local UIAccess"
$cert = Get-ChildItem Cert:\LocalMachine\My | Where-Object { $_.Subject -eq $certSubject -and $_.HasPrivateKey } | Sort-Object NotAfter -Descending | Select-Object -First 1
if (-not $cert) {
    $cert = New-SelfSignedCertificate -Subject $certSubject -Type CodeSigningCert -CertStoreLocation "Cert:\LocalMachine\My" -NotAfter (Get-Date).AddYears(10)
}
$thumb = $cert.Thumbprint
$hasRoot = @(Get-ChildItem Cert:\LocalMachine\Root | Where-Object { $_.Thumbprint -eq $thumb }).Count -gt 0
$hasPub = @(Get-ChildItem Cert:\LocalMachine\TrustedPublisher | Where-Object { $_.Thumbprint -eq $thumb }).Count -gt 0
if (-not $hasRoot -or -not $hasPub) {
    $cerPath = Join-Path $env:TEMP ("pulsescope_uia_" + $PID + ".cer")
    try {
        Export-Certificate -Cert $cert -FilePath $cerPath -Force | Out-Null
        if (-not $hasRoot) { Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\Root" | Out-Null }
        if (-not $hasPub) { Import-Certificate -FilePath $cerPath -CertStoreLocation "Cert:\LocalMachine\TrustedPublisher" | Out-Null }
    } finally {
        Remove-Item -LiteralPath $cerPath -Force -ErrorAction SilentlyContinue
    }
}

$sig = Set-AuthenticodeSignature -FilePath $dstExe -Certificate $cert
if ($sig.Status -ne "Valid") {
    if (Test-Path -LiteralPath $bakExe) {
        Copy-Item -LiteralPath $bakExe -Destination $dstExe -Force -ErrorAction SilentlyContinue
    }
    throw "Authenticode signature failed: $($sig.Status) $($sig.StatusMessage)"
}

$ws = New-Object -ComObject WScript.Shell
foreach ($dir in @([Environment]::GetFolderPath("Desktop"), (Join-Path $env:ProgramData "Microsoft\Windows\Start Menu\Programs"))) {
    if ($dir -and (Test-Path -LiteralPath $dir)) {
        $lnk = $ws.CreateShortcut((Join-Path $dir "PulseScope.lnk"))
        $lnk.TargetPath = $dstExe
        $lnk.WorkingDirectory = $dstDir
        $lnk.Description = "PulseScope (UIAccess)"
        $lnk.Save()
    }
}

Write-Host "Installed signed UIAccess PulseScope -> $dstExe (Thumbprint: $thumb)"
Start-Process -FilePath $dstExe
