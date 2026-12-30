# Everything Residue does with Hyper-V. The words come as variables, never as part of a command.
# Only the one machine that Residue made is touched, by its number.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$folder = $env:RESIDUE_FOLDER
$ready = 'Ready'
$marker = 'Residue Sandbox.txt'
$disk = if ($folder) { Join-Path $folder 'windows.vhdx' }
$tools = 'Program Files\Residue'
$system = '{c12a7328-f81f-11d2-ba4b-00a0c93ec93b}'

function Say($what) { [Console]::Out.WriteLine($what); [Console]::Out.Flush() }
function Machine { Get-VM -Id ([guid]$env:RESIDUE_MACHINE) }
function Start-Machine {
    try { Start-VM -VM (Machine) }
    catch { if ((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory * 1KB -lt 4.5GB) { throw 'Too little memory is free. Close some apps and try again' }; throw }
}
function Off { $vm = Machine; if ($vm.State -ne 'Off') { Stop-VM -VM $vm -TurnOff -Force -Confirm:$false } }

# Only the links, never what they lead to.
function Clear-Mounts {
    foreach ($name in 'mount-boot', 'mount-main') {
        $path = Join-Path $folder $name
        $link = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
        if ($link -and ($link.Attributes -band [IO.FileAttributes]::ReparsePoint -or -not (Get-ChildItem -LiteralPath $path -Force | Select-Object -First 1))) { try { [IO.Directory]::Delete($path) } catch { } }
    }
}

# Puts the programs for the inside onto the disk of the machine.
function Copy-Tools($windows) {
    $to = Join-Path $windows $tools
    New-Item -ItemType Directory -Force $to | Out-Null
    foreach ($file in $env:RESIDUE_TOOLS -split '\|') { Copy-Item -LiteralPath $file $to -Force }
}

# Unpacks an image and says how far it is. Only a second PowerShell in here can be asked while it works.
function Expand-Image($image, $index, $to) {
    $shell = [PowerShell]::Create()
    try {
        $null = $shell.AddCommand('Expand-WindowsImage').AddParameter('ImagePath', $image).AddParameter('Index', $index).AddParameter('ApplyPath', $to).AddParameter('ErrorAction', 'Stop')
        $work = $shell.BeginInvoke()
        $last = -1
        while (-not $work.AsyncWaitHandle.WaitOne(1000)) {
            $all = $shell.Streams.Progress
            $share = if ($all.Count) { $all[$all.Count - 1].PercentComplete } else { -1 }
            if ($share -gt $last) { $last = $share; Say "share:$share" }
        }
        $null = $shell.EndInvoke($work)
    }
    catch {
        # Damaged data, or a checksum that does not fit.
        for ($why = $_.Exception; $why; $why = $why.InnerException) { if ($why.HResult -in -2147023504, -2147024883, -2147024873) { throw 'The Windows image is damaged. Download it again' }; $first = $why }
        throw $first
    }
    finally { $shell.Dispose() }
}

# A new disk with a Windows that has never started.
function New-Windows($path, $image, $index) {
    Say 'step:disk'
    New-VHD -Path $path -SizeBytes 80GB -Dynamic | Out-Null
    try {
        $number = (Mount-VHD -Path $path -NoDriveLetter -PassThru | Get-Disk).Number
        try {
            Initialize-Disk -Number $number -PartitionStyle GPT
            New-Partition -DiskNumber $number -Size 260MB -GptType $system | Format-Volume -FileSystem FAT32 -NewFileSystemLabel Boot -Confirm:$false | Out-Null
            $main = New-Partition -DiskNumber $number -UseMaximumSize
            $main | Format-Volume -FileSystem NTFS -NewFileSystemLabel Windows -Confirm:$false | Out-Null
            $place = New-Item -ItemType Directory -Force (Join-Path $folder 'mount-main')
            $main | Add-PartitionAccessPath -AccessPath $place.FullName
            Say 'step:unpack'
            Expand-Image $image $index $place.FullName
            $main | Remove-PartitionAccessPath -AccessPath $place.FullName
        }
        finally {
            Dismount-VHD -Path $path
            Clear-Mounts
        }
    }
    catch { Remove-Item -LiteralPath $path -Force; throw }
}

# Makes the disk start.
function Write-Boot($windows, $to) {
    # Its complaints come as text, or they would end this script without a word.
    $said = cmd /d /c "`"$env:SystemRoot\System32\bcdboot.exe`" `"$windows\Windows`" /s `"$to`" /f UEFI 2>&1"
    if ($LASTEXITCODE) { throw "The disk could not be made to start: $($said -join ' ')" }
}

switch ($env:RESIDUE_DO) {
    'disk' {
        # What an attempt that was cut off left behind. Only with our marker, only what we make there, and never the disk of a machine.
        if (Test-Path -LiteralPath $folder) {
            $rest = @(Get-ChildItem -LiteralPath $folder -Force | Where-Object Name -notin $marker, 'windows.vhdx', 'mount-boot', 'mount-main')
            $isUsed = Get-VM | Get-VMHardDiskDrive | Where-Object { $_.Path -like "$([WildcardPattern]::Escape($folder))\*" }
            if ((Test-Path -LiteralPath (Join-Path $folder $marker)) -and -not $rest -and -not $isUsed) {
                if (Test-Path -LiteralPath $disk) {
                    if ((Get-VHD -Path $disk).Attached) { Dismount-VHD -Path $disk }
                    Clear-Mounts
                    Remove-Item -LiteralPath $disk -Force
                }
                Remove-Item -LiteralPath (Join-Path $folder $marker) -Force
            }
            Clear-Mounts
        }
        if (Test-Path -LiteralPath $folder) { if (Get-ChildItem -LiteralPath $folder -Force | Select-Object -First 1) { throw 'The folder is not empty' } }
        New-Item -ItemType Directory -Force $folder | Out-Null
        Set-Content -LiteralPath (Join-Path $folder $marker) 'Made by Residue. Remove it in the settings of Residue.'
        $image = Mount-DiskImage -ImagePath $env:RESIDUE_IMAGE -Access ReadOnly -PassThru
        try {
            $letter = ($image | Get-Volume).DriveLetter
            $file = 'wim', 'esd' | ForEach-Object { "${letter}:\sources\install.$_" } | Where-Object { Test-Path $_ } | Select-Object -First 1
            if (-not $file) { throw 'There is no Windows in this image' }
            $all = @(Get-WindowsImage -ImagePath $file)
            $one = @($all | Where-Object { $_.ImageName -match '^Windows 1\d Pro$' }) + $all | Select-Object -First 1
            Say "windows:$($one.ImageName)"
            Say "size:$((Get-WindowsImage -ImagePath $file -Index $one.ImageIndex).ImageSize)"
            # Only tests keep an unpacked Windows, so that not every try takes so long.
            $base = $env:RESIDUE_BASE
            $unpacked = if ($base) { $base } else { $disk }
            if (-not (Test-Path -LiteralPath $unpacked)) { New-Windows $unpacked $file $one.ImageIndex }
            Say 'step:boot'
            if ($base) { New-VHD -Path $disk -ParentPath $base -Differencing | Out-Null }
            $number = (Mount-VHD -Path $disk -NoDriveLetter -PassThru | Get-Disk).Number
            try {
                # Folders instead of letters, so that no letter of this PC is taken.
                $boot = Get-Partition -DiskNumber $number | Where-Object GptType -eq $system
                $main = Get-Partition -DiskNumber $number | Sort-Object Size -Descending | Select-Object -First 1
                $places = 'boot', 'main' | ForEach-Object { New-Item -ItemType Directory -Force (Join-Path $folder "mount-$_") }
                $boot | Add-PartitionAccessPath -AccessPath $places[0].FullName
                $main | Add-PartitionAccessPath -AccessPath $places[1].FullName
                $windows = $places[1].FullName
                Write-Boot $windows $places[0].FullName
                Copy-Tools $windows
                Set-Content -LiteralPath "$windows\$tools\first.ps1" $env:RESIDUE_FIRST -Encoding UTF8
                New-Item -ItemType Directory -Force "$windows\Windows\Panther" | Out-Null
                Set-Content -LiteralPath "$windows\Windows\Panther\unattend.xml" $env:RESIDUE_ANSWERS -Encoding UTF8
                $boot | Remove-PartitionAccessPath -AccessPath $places[0].FullName
                $main | Remove-PartitionAccessPath -AccessPath $places[1].FullName
            }
            finally {
                Dismount-VHD -Path $disk
                Clear-Mounts
            }
        }
        finally { Dismount-DiskImage -ImagePath $env:RESIDUE_IMAGE | Out-Null }
    }
    'machine' {
        $services = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Virtualization\GuestCommunicationServices'
        New-Item -Path $services -Name $env:RESIDUE_SERVICE -Force | New-ItemProperty -Name ElementName -Value 'Residue' | Out-Null
        # A PC with little memory still has to do its own work next to it.
        $memory = if ((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory -lt 24GB) { 3GB } else { 4GB }
        $vm = New-VM -Name $env:RESIDUE_NAME -Generation 2 -MemoryStartupBytes $memory -VHDPath $disk -Path $folder
        try {
            Get-VMNetworkAdapter -VM $vm | Remove-VMNetworkAdapter
            Set-VMProcessor -VM $vm -Count ([Math]::Max(2, [Math]::Min(4, [Environment]::ProcessorCount / 2)))
            Set-VMMemory -VM $vm -DynamicMemoryEnabled $false
            Set-VM -VM $vm -AutomaticCheckpointsEnabled $false -CheckpointType Standard -AutomaticStartAction Nothing -AutomaticStopAction TurnOff -Notes 'Made by Residue'
            # Nothing that reaches from one side to the other, except our own line. The heartbeat is no more than a sign of life.
            Get-VMIntegrationService -VM $vm | Where-Object { $_.Id -notlike '*84EAAE65-2F2E-45F5-9BB5-0E857DC8EB47' } | Disable-VMIntegrationService
        }
        catch { Remove-VM -VM $vm -Force; throw }
        Say "machine:$($vm.Id)"
    }
    'start' { Start-Machine }
    'keep' {
        $vm = Machine
        Get-VMSnapshot -VM $vm | Remove-VMSnapshot
        Checkpoint-VM -VM $vm -SnapshotName $ready
        Off
    }
    'begin' {
        Off
        $vm = Machine
        Get-VMSnapshot -VM $vm -Name $ready | Restore-VMSnapshot -Confirm:$false
        Start-Machine
        if ($env:RESIDUE_NETWORK -eq 'Real') {
            # The rules come first, and the cable after them.
            $card = Add-VMNetworkAdapter -VM $vm -Name 'Residue' -Passthru
            # Names and an address may be asked for. The network of this home may not be reached.
            $weight = 200
            foreach ($way in @('53', 'UDP'), @('53', 'TCP'), @('67', 'UDP')) {
                Add-VMNetworkAdapterExtendedAcl -VMNetworkAdapter $card -Action Allow -Direction Outbound -RemotePort $way[0] -Protocol $way[1] -Weight ($weight++)
            }
            $weight = 100
            foreach ($place in '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.0.0/16', '100.64.0.0/10', '224.0.0.0/3', '::/0') {
                Add-VMNetworkAdapterExtendedAcl -VMNetworkAdapter $card -Action Deny -Direction Outbound -RemoteIPAddress $place -Weight ($weight++)
            }
            Set-VMNetworkAdapter -VMNetworkAdapter $card -MacAddressSpoofing Off -DhcpGuard On -RouterGuard On
            Connect-VMNetworkAdapter -VMNetworkAdapter $card -SwitchName 'Default Switch'
        }
    }
    'end' { Off }
    # Tells how the machine is, for as long as somebody wants to know.
    'follow' {
        while ((Test-Path -LiteralPath $env:RESIDUE_WATCHED) -and (Get-Process -Id $env:RESIDUE_PROCESS -ErrorAction SilentlyContinue)) {
            $vm = Machine
            Say "up $($vm.State) $([int]$vm.Uptime.TotalSeconds) $($vm.CPUUsage)"
            Start-Sleep 3
        }
    }
    'update' {
        Off
        $vm = Machine
        $clean = Get-VMSnapshot -VM $vm -Name $ready -ErrorAction SilentlyContinue
        if ($clean) {
            $clean | Restore-VMSnapshot -Confirm:$false
            Off
            $clean | Remove-VMSnapshot
        }
        $until = (Get-Date).AddMinutes(10)
        while ((Get-VMHardDiskDrive -VM $vm).Path -ne $disk) {
            if ((Get-Date) -gt $until) { throw 'Hyper-V is still busy with the disk' }
            Start-Sleep 1
        }
        $number = (Mount-VHD -Path $disk -NoDriveLetter -PassThru | Get-Disk).Number
        try {
            $place = New-Item -ItemType Directory -Force (Join-Path $folder 'mount-main')
            $main = Get-Partition -DiskNumber $number | Sort-Object Size -Descending | Select-Object -First 1
            $main | Add-PartitionAccessPath -AccessPath $place.FullName
            Copy-Tools $place.FullName
            $main | Remove-PartitionAccessPath -AccessPath $place.FullName
            [IO.Directory]::Delete($place.FullName)
        }
        finally { Dismount-VHD -Path $disk }
    }
    'remove' {
        if ($env:RESIDUE_MACHINE) {
            $vm = Get-VM -Id ([guid]$env:RESIDUE_MACHINE) -ErrorAction SilentlyContinue
            if ($vm) {
                Off
                Get-VMSnapshot -VM $vm | Remove-VMSnapshot
                $until = (Get-Date).AddMinutes(10)
                while ((Get-VMHardDiskDrive -VM $vm).Path -ne $disk -and (Get-Date) -lt $until) { Start-Sleep 1 }
                Remove-VM -VM $vm -Force
            }
        }
        # Only a folder that Residue made, and only what belongs to the machine.
        if ($folder -and (Test-Path -LiteralPath (Join-Path $folder $marker))) {
            Get-ChildItem -LiteralPath $folder -Filter *.vhdx | Remove-Item -Force
            Get-ChildItem -LiteralPath $folder -Filter *.avhdx | Remove-Item -Force
            foreach ($name in $env:RESIDUE_NAME, 'Virtual Machines', 'Snapshots' | Where-Object { $_ }) {
                $path = Join-Path $folder $name
                if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
            }
            Clear-Mounts
            Remove-Item -LiteralPath (Join-Path $folder $marker) -Force
            if (-not (Get-ChildItem -LiteralPath $folder -Force | Select-Object -First 1)) { [IO.Directory]::Delete($folder) }
        }
    }
    default { throw 'Unknown' }
}
Say 'done'
