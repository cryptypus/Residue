# Limits

What Residue does not do, and where Windows or hardware sets a boundary.

## Watching and processes

- Watching injects a small library (`residue-probe64.dll` / `residue-probe32.dll`) into the target app. Without administrator rights, kernel ETW events from Windows are missing.
- Windows system processes, Protected Processes (PPL), antivirus software, and kernel anti-cheat games are left alone.
- Child processes that enforce Code Integrity Guard or run in an isolated sandbox (such as browser renderer sandboxes) are watched from outside only.
- Freed memory cannot be read back after it is released.

## Sandbox

- Requires **Hyper-V** or **Windows Sandbox**, at least **40 GB** of free disk space (**49 GB** when downloading Windows), and **4 GB** of free RAM when starting a machine (**3 GB** reserved while running on PCs under 24 GB RAM; **4 GB** on 24 GB+ PCs).
- Only Windows x64/x86 programs and scripts run in the sandbox. Android, Linux, and macOS environments are not supported.
- The downloaded Windows 11 Enterprise Evaluation image works for **90 days**. After that it shuts itself down every hour and needs a fresh machine.
- Background requests made by Windows itself (and Edge background services when opening links) are hidden from the request list and kept only in `packets.pcapng`, unless the sample itself contacted the same host.
- Programs that pin their own TLS certificates will refuse the sandbox's local HTTPS certificate; those connections appear as TLS entries with JA3 fingerprints and hostnames.
- Dropped files are capped at **64 MB** per file, **512 MB** total, and **1,000** kept files (**20,000** listed). Larger or locked files are listed and noted as a gap.
- Maximum run length is **1 hour** (extendable during a run).

## Static analysis

- Very large binaries show a capped subset of functions when disassembly would exceed practical limits.
- Text, URLs, IPs, and wallets extracted from a file are mentions inside the binary, not proof that the program uses them at runtime.
- Outside the sandbox, HTTPS pages visited by a live-watched app are encrypted, so only hosts and addresses are shown.
- Malware families are named only when one of your YARA rules matches and names them. Residue does not ship a signature database of malware families.

## Uninstalling and reverting

- Changed registry values from a recording can be reverted; modified file contents cannot be reverted, only newly created items removed.
- Windows system files, kernel drivers, and firewall rules are shown for visibility and never removed by Residue.
- Microsoft Store apps and `.msi` packages are handed to Windows' own uninstaller.
- Only items marked **Certain** are ticked by default.

## Left out on purpose

- Android, Linux, and macOS sandboxes.
- Cloud uploads, public report sharing, and team/multi-user features.
- Bundled third-party malware-family signature feeds.
