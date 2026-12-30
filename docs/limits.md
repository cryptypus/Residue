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

## macOS Watch

On macOS, Watch attaches to an already-running executable and samples its process
family every 250 milliseconds. It samples open regular files, directories and
IPv4/IPv6 socket endpoints about once a second using macOS's libproc-backed
`lsof`. New observations appear in the timeline with Snapshot origin. A file
being open does not prove a read or write occurred; an observed connection does
not include traffic, byte counts, DNS requests or TLS content. No administrator
restart or injected probe is required for these snapshots.

Each open-file snapshot has a two-second timeout and an 8 MiB output limit. At
most 256 processes are inspected per pass; failures and this limit appear in the
process list's coverage notes. Sampling can delay process observations while a
snapshot is collected. macOS may hide descriptors of processes you cannot
inspect. Empty results do not prove that no activity occurred.

Read memory uses read-only Mach APIs and the existing bounded memory analysis
pipeline. macOS must authorize task access and the target must permit debugging.
Protected targets remain inaccessible; the UI reports denied access. The
Debugging Tool entitlement is included in the macOS signing configuration, but
an appropriately signed build and target permissions are still required.
Windows-specific changed-image-page detection is not available on macOS.

Processes and descriptors that appear and disappear between samples can be
missed. Observation timestamps are not exact operation times; exit statuses are
unknown. PID or descriptor reuse between samples can hide changes. Stop and
Save recording use the normal Watch workflow. Start the application separately,
then choose Watch; launching under a probe and Windows sandboxing are unavailable.

Full event collection and system-call tracing are not implemented. An Endpoint
Security collector requires an Apple-approved entitlement and signed deployment;
that API exposes security events rather than every system call. This build does
not request that unavailable entitlement or alter macOS protections.
