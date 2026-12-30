# Runs once, inside the machine only.
if (-not (Test-Path HKLM:\SOFTWARE\Residue\Guest) -or (Get-CimInstance Win32_ComputerSystem).Model -ne 'Virtual Machine') { exit 1 }
function Put($key, $name, $value) { New-Item $key -Force -ErrorAction SilentlyContinue | Out-Null; Set-ItemProperty $key $name $value -Type DWord }
$policies = 'HKLM:\SOFTWARE\Policies\Microsoft'
# It never sleeps, never locks and never updates. All of that would only disturb a run.
powercfg /change standby-timeout-ac 0
powercfg /change monitor-timeout-ac 0
powercfg /hibernate off
Put "$policies\Windows\WindowsUpdate\AU" NoAutoUpdate 1
Put "$policies\Windows\Personalization" NoLockScreen 1
Put "$policies\Windows\CloudContent" DisableWindowsConsumerFeatures 1
Put "$policies\Windows\OOBE" DisablePrivacyExperience 1
Put "$policies\Windows\Windows Search" AllowCortana 0
Put "$policies\Edge" HideFirstRunExperience 1
Put 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\System' EnableSmartScreen 0
Put 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' ConsentPromptBehaviorAdmin 0
Put 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' PromptOnSecureDesktop 0
Put 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' HideFileExt 0
# Files that run here are not to be sent anywhere.
Set-MpPreference -SubmitSamplesConsent NeverSend -MAPSReporting Disabled -ErrorAction SilentlyContinue
$do = New-ScheduledTaskAction -Execute 'C:\Program Files\Residue\residue-guest.exe' -Argument 'line'
$when = New-ScheduledTaskTrigger -AtLogOn -User User
# Let the desktop settle briefly; wait_for_calm waits for background setup to finish.
$when.Delay = 'PT30S'
$who = New-ScheduledTaskPrincipal -UserId User -LogonType Interactive -RunLevel Highest
$how = New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -Priority 4
Register-ScheduledTask 'Residue' -Action $do -Trigger $when -Principal $who -Settings $how -Force | Out-Null
# From now on it starts like every day.
shutdown /r /t 5
