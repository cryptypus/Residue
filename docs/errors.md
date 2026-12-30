# Errors and Troubleshooting

Common messages from Residue, why they happen, and how to fix them.

## Sandbox and Hyper-V

### `Hyper-V needs administrator rights`
Hyper-V management and VHDX mounting require elevation.
- Click **Restart as administrator** in the banner or **Settings -> Sandbox**.

### `There is no sandbox yet. Set one up in the settings` / `Hyper-V` shows **Off** or **Not in this Windows**
- If Hyper-V is **Off**, click **Turn on** in **Settings -> Sandbox** (requires a Windows restart) or enable `Microsoft-Hyper-V-All` in Windows Features.
- Hyper-V requires Windows 10/11 **Pro, Enterprise, or Education** (64-bit) with CPU virtualization enabled in BIOS/UEFI. Windows Home does not include Hyper-V.

### `Too little memory is free. Close some apps and try again` / `Waiting for 4 GB of free memory`
- Starting a fresh or updated machine waits for at least **4 GB** of available physical RAM; running the VM reserves **3 GB** (on PCs under 24 GB RAM) or **4 GB** (24 GB+ RAM).
- Close memory-heavy browsers or apps and retry. Once a sandbox run ends, the VM turns off and returns all RAM to Windows.

### `It needs 40 GB of free space` / `It needs 49 GB of free space`
- The target drive needs **40 GB** free for the virtual disk and checkpoints (**49 GB** when downloading the 8.2 GB Windows ISO alongside it).
- Pick a drive with more space under **Settings -> Sandbox**.

### `The folder is not empty`
- Residue only creates a machine inside an empty folder so it never touches existing files. Pick a new or empty folder. What an interrupted setup left there is removed by itself.

### `The Windows image is damaged. Download it again` / `There is no Windows in this image`
- The ISO failed verification or does not contain `sources\install.wim` or `sources\install.esd`.
- Re-download the image or choose a standard Windows 10/11 x64 installation ISO.

### `Hyper-V is still busy with the disk`
- After removing a checkpoint during `Update`, Hyper-V merges `.avhdx` differencing disks in the background. On a slow HDD this can take several minutes.
- Wait a minute for disk activity to drop in Hyper-V Manager and click **Update** again.

### `The machine does not answer as it should` or timeout (`os error 10060`) during setup
- First-time Windows installation inside the VM did not finish before the timeout (most often on a slow mechanical HDD or low RAM).
- Make sure at least 4 GB RAM is free, place the sandbox folder on an SSD if available, and retry. Failed setup attempts clean up automatically.

### `Update the machine in the settings first`
- Residue was upgraded and the guest tools inside the VM are from an older protocol version.
- Open **Settings -> Sandbox** and click **Update** on the machine.

### `The Windows in the machine has expired.`
- The Microsoft Windows 11 Enterprise Evaluation licence lasts 90 days.
- Remove the old machine in **Settings -> Sandbox** and create a new one.

### `<file> is missing` (`wintun.dll`, `residue-guest.exe`, `residue-worker.exe`, `residue-probe64.dll`, `residue-probe32.dll`)
- A required bundled component is missing next to `residue-app.exe`.
- Reinstall Residue using the installer (`Residue_0.1.0_x64-setup.exe`), or check whether antivirus quarantined one of the files.

---

## Networking and HTTPS

### `wintun.dll is missing, so no network.` / `This network is not possible here`
- Simulated and Real sandbox networking require `wintun.dll` next to `residue-app.exe`.
- Real networking also requires a Hyper-V machine (Windows Sandbox only supports **Off** and **Simulated**).

### `The network card got no address`
- In **Real** network mode, Hyper-V's `Default Switch` did not assign an IPv4 address / DNS server within 45 seconds.
- Verify the **Default Switch** exists and has internet access in Hyper-V Virtual Switch Manager, and that the host PC is online.

### `Kept inside: an address of this network`
- Not an error. In **Real** mode, the sample tried to connect to a private/local address (such as your router `192.168.1.1`) and Residue blocked it to protect your home network.

### `The program did not accept the certificate of the machine`
- The program uses certificate pinning or its own CA bundle and rejected the sandbox's ephemeral HTTPS root CA.
- The connection is still recorded with its hostname, IP, port, and JA3 fingerprint. Turn off **Decrypt HTTPS** if you want the program to complete its TLS handshake directly in **Real** mode.

### `The link gave no file`
- In **Download and run** mode, `curl.exe` inside the sandbox received an HTTP error, redirect failure, timeout (120s), or a file larger than 512 MB.
- Check the **Requests** view or switch to **Real** network if the URL requires live internet access.

---

## Watching, analysis, and gaps

### `Without administrator rights, Windows' own events are missing`
- Live watching still captures injected user-mode calls, but Windows kernel ETW telemetry needs elevation. Restart Residue as Administrator for full visibility.

### `It runs in a sandbox of its own` / `It lets no foreign code in`
- The target process (for example, browser renderers or protected processes) blocks DLL injection by design. Residue continues tracking it externally where possible.

### `N written files were too large, too many or in use`
- One or more dropped files exceeded **64 MB**, exceeded the **512 MB / 1,000 files** total cap, or remained exclusively locked by another process. The file paths and sizes are still listed in **Dropped**.

### `Some of its functions: there are too many, or they are endless`
- Large binaries (such as Electron/Chromium executables) cap automatic function disassembly so the UI stays responsive. Use search filters (e.g. `blocks:>30`) to inspect specific functions.

### Right-click entries do not appear on Windows 11
- On Windows 11, classic Explorer shell entries appear under **Show more options** (`Shift + Right-click`).
- You can toggle **Analyze with Residue** and **Run in sandbox** in **Settings -> General**.
