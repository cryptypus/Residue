<div align="center">

<img src="docs/images/banner.png" alt="Residue, noun. What is left behind when the rest is gone." width="100%" />

<br />
<br />

<img src="docs/images/icon.svg" alt="Residue icon" width="84" />

# Residue

**Shows what files and running apps do on Windows, and removes what they leave behind. Built in Rust.**

![Version](https://img.shields.io/badge/VERSION-0.1.0-e4e4e2?style=for-the-badge&labelColor=2b313a)
![Platform](https://img.shields.io/badge/PLATFORM-WINDOWS%20X64-2563eb?style=for-the-badge&labelColor=2b313a)
[![License](https://img.shields.io/badge/LICENSE-MIT-64748b?style=for-the-badge&labelColor=2b313a)](LICENSE)

![Rust](https://img.shields.io/badge/Rust-2024-b7410e?style=flat-square&logo=rust&logoColor=white&labelColor=1c2026)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8D8?style=flat-square&logo=tauri&logoColor=24C8D8&labelColor=1c2026)
![React](https://img.shields.io/badge/React-19-087ea4?style=flat-square&logo=react&logoColor=61DAFB&labelColor=1c2026)
![TypeScript](https://img.shields.io/badge/TypeScript-7-3178C6?style=flat-square&logo=typescript&logoColor=white&labelColor=1c2026)
![Tailwind](https://img.shields.io/badge/Tailwind-4-06B6D4?style=flat-square&logo=tailwindcss&logoColor=white&labelColor=1c2026)

[Install](#install) • [Screenshots](#screenshots) • [Features](#features) • [How it works](#how-it-works) • [Requirements](#system-requirements) • [Important](#important) • [Docs](#docs) • [Build](#build-from-source) • [Privacy](#privacy)

</div>

---

## Install

Download from [Releases](https://github.com/cryptypus/Residue/releases/latest) and run. The installer is not signed yet, so Windows may show a warning.

| File | Use |
| --- | --- |
| `Residue_0.1.0_x64-setup.exe` | Installer, for your account (bundles worker, probes, sandbox guest and Wintun) |
| `SHA256SUMS.txt` | Checksum of the installer |

<details>
<summary><strong>Verify the download</strong></summary>

```powershell
Get-FileHash .\Residue_0.1.0_x64-setup.exe -Algorithm SHA256
```

The result must match the line in `SHA256SUMS.txt`.

</details>

---

## Screenshots

<p align="center">
  <img src="docs/images/file.png" alt="Addresses and host charts inside steam.exe" width="100%" />
</p>
<p align="center"><strong>File analysis</strong>: read-only PE inspection, URLs and inline host charts (<code>steam.exe</code>)</p>

<table>
  <tr>
    <td width="50%">
      <img src="docs/images/function.png" alt="Disassembly and control-flow graph of a function in qbittorrent.exe" width="100%" />
      <p align="center"><strong>Control flow</strong>: disassembly and function graph (<code>qbittorrent.exe</code>)</p>
    </td>
    <td width="50%">
      <img src="docs/images/apps.png" alt="Files, folders, shortcuts and registry keys belonging to VLC media player" width="100%" />
      <p align="center"><strong>Apps &amp; uninstaller</strong>: full footprint and certainty charts (<code>VLC media player</code>)</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/sandbox.png" alt="Sandbox run configuration for steam.exe with planted files and disguise options" width="100%" />
      <p align="center"><strong>Sandbox</strong>: Hyper-V network, HTTPS decryption, planted files and disguise</p>
    </td>
    <td width="50%">
      <img src="docs/images/rules.png" alt="Built-in detection rules table with severity, ATT&CK techniques and tactics charts" width="100%" />
      <p align="center"><strong>Detection rules</strong>: 84 built-in rules plus your own YARA and Sigma</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/images/light.png" alt="Spotify.exe imports and library charts in the light theme" width="100%" />
      <p align="center"><strong>Light theme</strong>: imports and library charts (<code>Spotify.exe</code>)</p>
    </td>
    <td width="50%">
      <img src="docs/images/commands.png" alt="Command palette showing shortcuts and context-aware table filters" width="100%" />
      <p align="center"><strong>Commands (Ctrl+K)</strong>: commands, filters, open tabs and apps</p>
    </td>
  </tr>
</table>

---

## Use

- **Analyze a file:** drop it on the window, or right-click it and choose **Analyze with Residue**. Locked archives open with their password.
- **Watch an app:** pick it from the running apps, or open its `.exe` and click **Watch**.
- **Uninstall an app:** find it under **Apps**, then pick its own uninstaller or Residue's.
- **Record something:** click **New recording**, pick **Installer**, **App**, **Game**, **Script** or **By hand**, choose the file, then **Finish**.
- **Run an unknown file:** right-click it and choose **Run in sandbox**. It runs in a virtual machine, never on this PC.
- **Open a link:** click **Open link**. It opens in the browser of the machine, or is downloaded and run there.
- **Look back:** **All recordings** searches, compares and replays them.

---

## Features

| | |
| --- | --- |
| **Any file** | Programs, installers, scripts, shortcuts, archives and documents. Read, never run |
| **Timeline** | Every call an app and the programs it starts make, with arguments, result and call stack |
| **Kinds** | Files, registry, network, processes, memory, services, tasks, COM, WMI, clipboard, screen, crypto and injection |
| **Findings** | "Added itself to startup", "read browser data" and more, with ATT&CK and the exact steps |
| **Graph** | Which process started, injected or handed work to which |
| **Rules** | Your own, YARA and Sigma. Reloaded without a restart, tested on old recordings |
| **Programs** | Headers, sections, imports, strings, disassembly, control flow and similar functions |
| **Layers** | Archives, installers, scripts, macros, PDF, .NET, Java, Python and Electron |
| **Memory** | Unpacked code and settings of a watched app |
| **Sandbox** | Hyper-V, reset after each run, up to an hour. Live screen, mouse and keyboard, screenshots |
| **Traffic** | Off, simulated or real. Slow it down, block sites, addresses, ports and protocols, answer with your own servers, use a proxy |
| **Requests** | HTTPS opened in the machine, headers, JA3 and PCAP |
| **Planted files** | Fake documents, passwords, wallets and keys, or your own files, and who touched or sent them |
| **Disguise** | Another region, language and date |
| **Extracted** | Wallets, servers, Tor addresses, bots, mail addresses and ransom notes, from files and memory |
| **Questions** | `process:setup.exe action:write path:*.dll \| group by folder` or `tag:stealer OR domain:example.com` over all recordings |
| **Presets** | Each kind of recording has its own settings: what is recorded, from inside or outside, for how long. Save your own |
| **Compare** | Any two recordings side by side |
| **Reports** | HTML, JSON, STIX 2.1, PCAP, or everything in one locked ZIP |
| **Tables** | Search, filters, charts, sorting, copy and export, without a limit |
| **Tabs** | Several files and apps at once, and a command bar with **Ctrl+K** |
| **Apps** | Files, keys, services, drivers, tasks, file types and more, and how certain each one is |
| **Uninstaller** | Works without the app's own. Only what is certain is ticked |
| **Revert** | Puts back changed registry settings from a recording |
| **Undo** | Removed items are kept until you delete them for good |

---

## How it works

```mermaid
flowchart LR
    U["Interface<br/>React"] <-- Tauri IPC --> A["Residue app"]
    A -- read-only --> W["Isolated worker<br/>static analysis & YARA"]
    A -- probe + ETW --> L["Watched app<br/>files, registry, memory"]
    A <-- Hyper-V socket --> VM["Sandbox VM<br/>guest + Wintun + local CA"]
    VM --> R[("Recordings, PCAP,<br/>dropped files & screens")]
    L --> R
    R --> E["Rules, search,<br/>compare & reports"]
```

Static analysis runs inside a restricted worker process that cannot run the file. Sandbox runs restore a clean Hyper-V checkpoint, capture traffic through Wintun inside the VM, and power the VM off when finished.

---

## System requirements

| | Static analysis & uninstaller | Sandbox (Hyper-V) |
| --- | --- | --- |
| **OS** | Windows 10 or 11 (64-bit) | Windows 10 or 11 **Pro, Enterprise, or Education** (64-bit) |
| **CPU** | x64 | x64 with hardware virtualization (VT-x / AMD-V) enabled in BIOS |
| **RAM** | 2 GB free | **4 GB free** to start setup; VM uses **3 GB** while running on <24 GB PCs (**4 GB** on 24 GB+ PCs) and **0 MB** when idle |
| **Storage** | < 100 MB | **40 GB free** (**49 GB** when downloading Windows). SSD strongly recommended |
| **Privileges** | Standard user (Administrator for kernel ETW events) | Administrator required for Hyper-V setup and runs |
| **Runtime** | Microsoft Edge WebView2 (pre-installed on Windows 11) | Hyper-V (or Windows Sandbox for offline/simulated runs) |

---

## Important

- **Automatic first-run sandbox setup:** Residue can turn on Hyper-V, download Windows 11 Enterprise Evaluation (8.2 GB, valid for 90 days) from Microsoft in the background or use your own Windows ISO, configure Wintun networking and HTTPS decryption, and save a clean **Ready** checkpoint.
- **Cold boot happens once:** creating the machine (or clicking **Update** after upgrading Residue) boots Windows cold and waits for background activity to settle before saving the checkpoint. Normal runs resume directly from that checkpoint and power off afterward, releasing all VM RAM immediately.
- **Keep unknown files in the sandbox:** never run untrusted files on the host PC — use **Analyze with Residue** (read-only) or **Run in sandbox**. In **Real** network mode, Hyper-V outbound ACLs block access to your local network (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, link-local and IPv6).
- **Windows 11 right-click menu:** **Analyze with Residue** and **Run in sandbox** appear under **Show more options** (`Shift + Right-click`) and can be toggled in **Settings -> General**.
- **Protected processes:** Windows system processes, antivirus software and kernel anti-cheat games are left alone.

---

## Docs

[Use cases](docs/use-cases.md) · [Tutorials](docs/tutorials.md) · [Limits](docs/limits.md) · [Errors & troubleshooting](docs/errors.md)

---

## Build from source

Needs Windows x64, Rust (edition 2024), Node 24 and the Visual Studio C++ build tools.

```powershell
scripts\build.ps1
```

The installer is written to `dist\Residue_<version>_x64-setup.exe`.

<details>
<summary><strong>Tests</strong></summary>

Test builds only remove items named `RSTest_`.

```powershell
scripts\test.ps1
```

Watching and services, as administrator:

```powershell
scripts\test-administrator.ps1
```

</details>

---

## Privacy

Nothing leaves this PC. The only download is Windows, if you ask for it. Files in the sandbox reach the internet only if you choose **Real**. Contents are read only in files you analyze. A watch is saved only if you click **Keep recording**. Passwords, keys and typed text are masked.

## Keys

| Key | Does |
| --- | --- |
| Ctrl+K | Commands, apps and tabs |
| Ctrl+Shift+P | Commands only |
| Ctrl+O | Open file |
| Ctrl+N | New recording |
| Ctrl+F | Search in table |
| Ctrl+B | Show or hide side list |
| Ctrl+5 | Sandbox page |
| Ctrl+W | Close tab |

All shortcuts can be changed in **Settings -> Shortcuts**.

## License

[MIT](LICENSE). Geist: SIL Open Font License. Lucide: ISC License. Wintun: its own [prebuilt binaries license](vendor/wintun/LICENSE.txt).
