# Use Cases

Practical ways to use Residue on a Windows PC.

## 1. Check an unknown file before running it

**Situation:** You downloaded an `.exe`, `.msi`, script, archive, or document and want to know what it does without risking your PC.

1. Right-click the file and pick **Analyze with Residue** (or drop it onto the window). Residue reads the file in an isolated worker process and never executes it.
2. Check **About** (signature, hashes, type), **Extracted** (wallets, servers, bots, ransom notes), **URLs / IPs / Paths**, and **Contains** for nested archives or installers.
3. If you want to see live behavior, click **Run in sandbox**, keep **Simulated** network on (nothing leaves your PC), and click **Run**.
4. Review **Findings**, **Graph**, **Requests** (with decrypted HTTPS), **Planted**, **Dropped**, and **Screens**.

## 2. Inspect a suspicious link or download URL

**Situation:** Someone sent you a URL that may host phishing, redirects, or a payload.

1. Click **Open link** (or press `Ctrl+K` and choose **Open link in sandbox**).
2. Choose **Open in browser** to load it in Edge inside the sandbox, or **Download and run** to fetch the payload over the sandbox network and execute it.
3. Use **Simulated** network to keep everything offline, or **Real** (your local LAN stays blocked by Hyper-V ACLs) when you need live server responses.

## 3. Catch stealers and ransomware with planted bait

**Situation:** You want to know if a sample hunts for browser credentials, crypto wallets, SSH keys, or personal files.

1. On the sandbox tab, open **Planted files** and tick **Documents**, **Browsers**, **Wallets**, **Keys**, and **Accounts** (or attach your own decoy files).
2. Optionally set **Disguise** to another **Region** and **Date** to bypass locale or time-delay checks.
3. After the run, open the **Planted** view to see every decoy file that was opened, read, modified, deleted, or exfiltrated over the network, and which process touched it.

## 4. Install an app and remove every leftover later

**Situation:** You want to try an installer and be able to wipe everything it added — files, folders, registry keys, scheduled tasks, and services.

1. Open **Record -> New recording**, pick **Installer**, select the installer, and click **Install**.
2. Finish installing normally, then click **Finish** to save the recording.
3. Later, open the recording to inspect **Changes**, revert modified registry values, or remove every added item with **Undo** safety.
4. For apps that were already installed before Residue, open **Apps**, pick the app, review **Certain** items, and run either its own uninstaller or Residue's uninstaller.

## 5. Watch what a running app does in the background

**Situation:** An installed app uses unexpected disk, registry, or network activity.

1. In the **Analyze** side list, pick the running app (or open its `.exe` and click **Watch**).
2. Start Residue as Administrator if you also want Windows kernel ETW events.
3. Watch **Overview**, **Timeline**, **Files**, **Registry**, **Network**, **Memory**, and **Findings** live, then click **Keep recording** if you want to save it.

## 6. Hunt across recordings and compare versions

**Situation:** You recorded two versions of an app (or several samples) and want to find differences or search across everything.

1. Open **Record -> All recordings**.
2. Run a structured query across every recording, such as:
   - `process:setup.exe action:write path:*.dll | group by folder`
   - `tag:stealer OR domain:example.com`
3. Tick two recordings and click **Compare** to see what appeared only in one or in both.
4. Add custom `.yar` (YARA) or `.yml` (Sigma) rules under **Rules** and click **Test on recordings** to retroactively scan your history.
