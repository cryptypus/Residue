//! Names of MITRE ATT&CK techniques. Those that are not here still show their number.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Technique {
    /// "T1547.001"
    pub id: String,
    pub name: String,
    pub tactic: String,
}

const TABLE: &str = "\
T1003|OS Credential Dumping|Credential Access
T1003.001|LSASS Memory|Credential Access
T1003.002|Security Account Manager|Credential Access
T1005|Data from Local System|Collection
T1007|System Service Discovery|Discovery
T1010|Application Window Discovery|Discovery
T1012|Query Registry|Discovery
T1014|Rootkit|Defense Evasion
T1016|System Network Configuration Discovery|Discovery
T1018|Remote System Discovery|Discovery
T1021|Remote Services|Lateral Movement
T1027|Obfuscated Files or Information|Defense Evasion
T1027.002|Software Packing|Defense Evasion
T1033|System Owner/User Discovery|Discovery
T1036|Masquerading|Defense Evasion
T1036.003|Rename Legitimate Utilities|Defense Evasion
T1036.005|Match Legitimate Resource Name or Location|Defense Evasion
T1036.007|Double File Extension|Defense Evasion
T1037.001|Logon Script (Windows)|Persistence
T1041|Exfiltration Over C2 Channel|Exfiltration
T1046|Network Service Discovery|Discovery
T1047|Windows Management Instrumentation|Execution
T1048|Exfiltration Over Alternative Protocol|Exfiltration
T1049|System Network Connections Discovery|Discovery
T1053|Scheduled Task/Job|Persistence
T1053.005|Scheduled Task|Persistence
T1055|Process Injection|Defense Evasion
T1055.001|Dynamic-link Library Injection|Defense Evasion
T1055.004|Asynchronous Procedure Call|Defense Evasion
T1055.012|Process Hollowing|Defense Evasion
T1056|Input Capture|Collection
T1056.001|Keylogging|Collection
T1057|Process Discovery|Discovery
T1059|Command and Scripting Interpreter|Execution
T1059.001|PowerShell|Execution
T1059.003|Windows Command Shell|Execution
T1059.005|Visual Basic|Execution
T1059.006|Python|Execution
T1059.007|JavaScript|Execution
T1068|Exploitation for Privilege Escalation|Privilege Escalation
T1069|Permission Groups Discovery|Discovery
T1070|Indicator Removal|Defense Evasion
T1070.001|Clear Windows Event Logs|Defense Evasion
T1070.004|File Deletion|Defense Evasion
T1071|Application Layer Protocol|Command and Control
T1071.001|Web Protocols|Command and Control
T1071.004|DNS|Command and Control
T1074|Data Staged|Collection
T1078|Valid Accounts|Defense Evasion
T1082|System Information Discovery|Discovery
T1083|File and Directory Discovery|Discovery
T1087|Account Discovery|Discovery
T1090|Proxy|Command and Control
T1090.003|Multi-hop Proxy|Command and Control
T1095|Non-Application Layer Protocol|Command and Control
T1098|Account Manipulation|Persistence
T1102|Web Service|Command and Control
T1105|Ingress Tool Transfer|Command and Control
T1106|Native API|Execution
T1112|Modify Registry|Defense Evasion
T1113|Screen Capture|Collection
T1114|Email Collection|Collection
T1115|Clipboard Data|Collection
T1119|Automated Collection|Collection
T1123|Audio Capture|Collection
T1124|System Time Discovery|Discovery
T1125|Video Capture|Collection
T1127|Trusted Developer Utilities Proxy Execution|Defense Evasion
T1127.001|MSBuild|Defense Evasion
T1129|Shared Modules|Execution
T1132|Data Encoding|Command and Control
T1132.001|Standard Encoding|Command and Control
T1134|Access Token Manipulation|Defense Evasion
T1135|Network Share Discovery|Discovery
T1136|Create Account|Persistence
T1136.001|Local Account|Persistence
T1137|Office Application Startup|Persistence
T1140|Deobfuscate/Decode Files or Information|Defense Evasion
T1176|Software Extensions|Persistence
T1185|Browser Session Hijacking|Collection
T1187|Forced Authentication|Credential Access
T1190|Exploit Public-Facing Application|Initial Access
T1197|BITS Jobs|Defense Evasion
T1202|Indirect Command Execution|Defense Evasion
T1203|Exploitation for Client Execution|Execution
T1204|User Execution|Execution
T1204.002|Malicious File|Execution
T1207|Rogue Domain Controller|Defense Evasion
T1210|Exploitation of Remote Services|Lateral Movement
T1217|Browser Information Discovery|Discovery
T1218|System Binary Proxy Execution|Defense Evasion
T1218.003|CMSTP|Defense Evasion
T1218.004|InstallUtil|Defense Evasion
T1218.005|Mshta|Defense Evasion
T1218.007|Msiexec|Defense Evasion
T1218.010|Regsvr32|Defense Evasion
T1218.011|Rundll32|Defense Evasion
T1219|Remote Access Tools|Command and Control
T1222|File and Directory Permissions Modification|Defense Evasion
T1222.001|Windows File and Directory Permissions Modification|Defense Evasion
T1482|Domain Trust Discovery|Discovery
T1484|Domain or Tenant Policy Modification|Defense Evasion
T1485|Data Destruction|Impact
T1486|Data Encrypted for Impact|Impact
T1489|Service Stop|Impact
T1490|Inhibit System Recovery|Impact
T1491|Defacement|Impact
T1491.001|Internal Defacement|Impact
T1496|Resource Hijacking|Impact
T1497|Virtualization/Sandbox Evasion|Defense Evasion
T1497.001|System Checks|Defense Evasion
T1505|Server Software Component|Persistence
T1518|Software Discovery|Discovery
T1518.001|Security Software Discovery|Discovery
T1528|Steal Application Access Token|Credential Access
T1529|System Shutdown/Reboot|Impact
T1539|Steal Web Session Cookie|Credential Access
T1542|Pre-OS Boot|Persistence
T1543|Create or Modify System Process|Persistence
T1543.003|Windows Service|Persistence
T1546|Event Triggered Execution|Persistence
T1546.001|Change Default File Association|Persistence
T1546.002|Screensaver|Persistence
T1546.003|Windows Management Instrumentation Event Subscription|Persistence
T1546.007|Netsh Helper DLL|Persistence
T1546.008|Accessibility Features|Persistence
T1546.009|AppCert DLLs|Persistence
T1546.010|AppInit DLLs|Persistence
T1546.011|Application Shimming|Persistence
T1546.012|Image File Execution Options Injection|Persistence
T1546.013|PowerShell Profile|Persistence
T1546.015|Component Object Model Hijacking|Persistence
T1547|Boot or Logon Autostart Execution|Persistence
T1547.001|Registry Run Keys / Startup Folder|Persistence
T1547.002|Authentication Package|Persistence
T1547.004|Winlogon Helper DLL|Persistence
T1547.005|Security Support Provider|Persistence
T1547.009|Shortcut Modification|Persistence
T1547.010|Port Monitors|Persistence
T1547.014|Active Setup|Persistence
T1548|Abuse Elevation Control Mechanism|Privilege Escalation
T1548.002|Bypass User Account Control|Privilege Escalation
T1550|Use Alternate Authentication Material|Defense Evasion
T1552|Unsecured Credentials|Credential Access
T1552.001|Credentials In Files|Credential Access
T1552.002|Credentials in Registry|Credential Access
T1552.004|Private Keys|Credential Access
T1553|Subvert Trust Controls|Defense Evasion
T1553.004|Install Root Certificate|Defense Evasion
T1553.005|Mark-of-the-Web Bypass|Defense Evasion
T1555|Credentials from Password Stores|Credential Access
T1555.003|Credentials from Web Browsers|Credential Access
T1555.004|Windows Credential Manager|Credential Access
T1557|Adversary-in-the-Middle|Credential Access
T1558|Steal or Forge Kerberos Tickets|Credential Access
T1559|Inter-Process Communication|Execution
T1559.001|Component Object Model|Execution
T1560|Archive Collected Data|Collection
T1561|Disk Wipe|Impact
T1562|Impair Defenses|Defense Evasion
T1562.001|Disable or Modify Tools|Defense Evasion
T1562.002|Disable Windows Event Logging|Defense Evasion
T1562.004|Disable or Modify System Firewall|Defense Evasion
T1564|Hide Artifacts|Defense Evasion
T1564.001|Hidden Files and Directories|Defense Evasion
T1564.003|Hidden Window|Defense Evasion
T1564.004|NTFS File Attributes|Defense Evasion
T1565|Data Manipulation|Impact
T1566|Phishing|Initial Access
T1566.001|Spearphishing Attachment|Initial Access
T1567|Exfiltration Over Web Service|Exfiltration
T1567.002|Exfiltration to Cloud Storage|Exfiltration
T1568|Dynamic Resolution|Command and Control
T1569|System Services|Execution
T1569.002|Service Execution|Execution
T1570|Lateral Tool Transfer|Lateral Movement
T1571|Non-Standard Port|Command and Control
T1572|Protocol Tunneling|Command and Control
T1573|Encrypted Channel|Command and Control
T1574|Hijack Execution Flow|Persistence
T1574.001|DLL|Persistence
T1587|Develop Capabilities|Resource Development
T1588|Obtain Capabilities|Resource Development
T1614|System Location Discovery|Discovery
T1614.001|System Language Discovery|Discovery
T1620|Reflective Code Loading|Defense Evasion
T1622|Debugger Evasion|Defense Evasion
T1649|Steal or Forge Authentication Certificates|Credential Access
T1654|Log Enumeration|Discovery";

impl Technique {
    pub fn new(id: &str) -> Self {
        let find = |id: &str| TABLE.lines().find_map(|line| {
            let mut parts = line.split('|');
            (parts.next() == Some(id)).then(|| (parts.next().unwrap_or_default().to_owned(), parts.next().unwrap_or_default().to_owned()))
        });
        // A part of a technique that is not known here still belongs to something known.
        let (name, tactic) = find(id).or_else(|| find(id.split('.').next().unwrap_or_default())).unwrap_or_default();
        Self { id: id.to_owned(), name, tactic }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_whole() {
        for line in TABLE.lines() {
            assert_eq!(line.split('|').filter(|part| !part.is_empty()).count(), 3, "{line}");
        }
        assert_eq!(Technique::new("T1547.001").tactic, "Persistence");
        assert_eq!(Technique::new("T1547.099").name, "Boot or Logon Autostart Execution");
        assert_eq!(Technique::new("T9999").name, "");
    }
}
