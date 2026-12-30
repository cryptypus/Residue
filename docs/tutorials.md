# Tutorials

Step-by-step guides for setting up and using Residue.

## 1. First-time sandbox setup

Residue creates and manages a dedicated Hyper-V virtual machine with its own virtual network card (`wintun.dll`), HTTPS inspection certificate, and clean snapshot.

1. Launch Residue. On first start, the setup flow walks through layout, theme, right-click menu entries, and sandbox setup. (You can reopen it any time from **Settings -> Sandbox** or `Ctrl+K` -> **Set up**.)
2. Check **Hyper-V**:
   - If it shows **Off**, click **Turn on** and restart Windows when prompted.
   - If it shows **On** and asks for elevation, click **Restart as administrator**.
3. Choose a Windows image:
   - **Download:** downloads Windows 11 Enterprise Evaluation (8.2 GB, valid for 90 days) directly from Microsoft in the background. You can pause, resume, or cancel at any time.
   - **Own image:** select an existing Windows 10/11 `.iso` on your PC.
4. Pick a destination folder on a drive with at least **40 GB** free (**49 GB** when downloading). SSD storage is strongly recommended.
5. Accept Microsoft's licence terms and click **Set up**.
6. Watch how far it is, in percent and step by step, under **Settings -> Sandbox** or by clicking the status at the top. An SSD takes about 15 minutes, a hard disk an hour or more. Residue unpacks Windows, configures unattended login, installs its guest tools, waits for Windows background tasks to settle, takes a clean baseline, and saves the **Ready** checkpoint.
   - This cold setup happens once (and again only when you click **Update** after a Residue upgrade).
   - Every normal sandbox run resumes directly from the saved **Ready** checkpoint and turns the VM off when finished, freeing all VM RAM immediately.

## 2. Static file analysis

1. Drag a file onto Residue, click **Open file**, or right-click in Explorer -> **Analyze with Residue**.
2. Locked `.zip` / archive files prompt for their password.
3. Use the view list on the left to inspect:
   - **About:** file type, size, hashes (SHA-256), digital signature status.
   - **Extracted:** automatically detected wallets, servers, Tor addresses, bot tokens, email addresses, and ransom notes.
   - **Disassembly & Compare:** all code on one page with a mini map, or as a **Graph** of up to 2,500 boxes at once (arrows show the next part, wheel zooms, drag moves, double-click opens the list). Click a call or jump to follow it. **Functions** shows only the ones you tick, **Pages** shows 100 at a time. Function similarity comparison against another binary.
   - **Sections / Imports / Exports / Resources / Strings / Bytes:** PE structure, all bytes on one page with a mini map to scroll, hex search (`4d 5a` or `0x100`), and extracted URLs, IPs, registry keys, and paths.
   - **Contains:** click any nested archive, installer, script, macro, PDF, .NET, Java, Python, or Electron file to open it in its own tab.
4. Every table supports instant search, column filters, inline charts, column resizing, copy, and export without row limits.

## 3. Running a file or link in the sandbox

1. Open a file tab and click **Run in sandbox**, or open the **Sandbox** page (`Ctrl+5`) and drop a file / click **Open link**.
2. Pick a **Config** preset (`Balanced`, `Quick`, `Thorough`, `Offline`, or save your own in **New config**) or adjust options directly:
   - **Network:**
     - **Off:** no network adapter.
     - **Simulated:** fake DNS/HTTP/HTTPS internet inside the VM; nothing leaves your PC.
     - **Real:** live internet via Hyper-V Default Switch with outbound ACLs blocking your local LAN (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, link-local, and IPv6).
   - **Decrypt HTTPS:** intercepts TLS inside the VM using an ephemeral per-VM root CA so headers, URLs, and bodies are visible.
   - **Traffic:** add latency (`delay`), bandwidth cap (`speed`), packet loss, blocked/allow-only domains/IPs/ports, custom local mock servers, or an upstream proxy (in **Real** mode).
   - **Run:** duration (5 seconds to 1 hour), **Click through installers** (auto-clicks standard wizard buttons like *I accept*, *Next*, *Install*, *Finish*).
   - **Planted files & Disguise:** plant fake documents/browsers/wallets/keys/accounts or your own files, and spoof Windows region and clock date.
3. Click **Run**. While running, you can watch the live screen, click/type directly inside the VM screen, add **+1 min / +5 min**, or click **Stop** early.
4. When finished, the recording opens automatically with **Overview**, **Findings**, **Graph**, **Timeline**, **Replay**, **Screens**, **Changes**, **Dropped**, **Planted**, **Extracted**, and **Requests** (plus `packets.pcapng` export).

## 4. Recording an installer or app and uninstalling

1. Click **Record -> New recording**.
2. Pick a preset (**Installer**, **App**, **Game**, **Script**, or **By hand**).
3. Choose the file and click **Install / Record**.
4. Perform the installation or actions, then click **Finish**.
5. Open the saved recording to view **Changes** (files, folders, registry keys/values, services, scheduled tasks).
6. To revert or remove items, tick the entries and click **Remove** (removed items are held in Residue's trash so you can **Undo** until permanently deleted).

## 5. Custom YARA and Sigma rules

1. Open **Rules** from the left bar.
2. Open the rules folder and add `.yar` (YARA) or `.yml` (Sigma) files. Residue reloads them automatically without restarting.
3. Toggle individual rules on/off, check syntax errors inline, and click **Test on recordings** to run your rules across all past recordings.
4. Active YARA rules are automatically copied into the sandbox on every run to scan dropped files and process memory.

## 6. Exporting reports and keyboard shortcuts

- In any recording, click **Report** to export **HTML**, **JSON**, **STIX 2.1**, **PCAP**, or everything bundled in a **password-protected ZIP**.
- Press `Ctrl+K` for the command palette (commands, open tabs, apps, recordings) or `Ctrl+Shift+P` for commands only.
- Press `Ctrl+F` to focus search in the active table, and customize all shortcuts under **Settings -> Shortcuts**.
