$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $project 'target/x86_64-pc-windows-msvc/release/rsblox.exe'
$output = Join-Path $project 'target/windows-ui'
New-Item -ItemType Directory -Force $output | Out-Null
$captures = @(
    @{ Name = 'home-desktop'; Arguments = @('--size', '1440x1000') },
    @{ Name = 'home-narrow'; Arguments = @('--size', '700x500') },
    @{ Name = 'avatar-signed-out'; Arguments = @('--offline', '--avatar', '--size', '1440x1000') }
)
$results = foreach ($capture in $captures) {
    $image = Join-Path $output ($capture.Name + '.png')
    Remove-Item $image -ErrorAction SilentlyContinue
    $start = [System.Diagnostics.ProcessStartInfo]::new($exe)
    $start.WorkingDirectory = $project
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in ($capture.Arguments + @('--screenshot', $image))) {
        $start.ArgumentList.Add($argument)
    }
    $process = [System.Diagnostics.Process]::new()
    $process.StartInfo = $start
    if (!$process.Start()) { throw "Could not start $($capture.Name)." }
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $finished = $process.WaitForExit(60000)
    if (!$finished) {
        $process.Kill()
        $process.WaitForExit()
    }
    $stdout.GetAwaiter().GetResult() | Set-Content (Join-Path $output ($capture.Name + '.stdout.log'))
    $stderr.GetAwaiter().GetResult() | Set-Content (Join-Path $output ($capture.Name + '.stderr.log'))
    if (!$finished) { throw "Windows UI capture timed out: $($capture.Name)." }
    if ($process.ExitCode -ne 0) { throw "Windows UI capture failed: $($capture.Name), exit $($process.ExitCode)." }
    if (!(Test-Path $image)) { throw "Windows UI capture did not write $image." }
    $bytes = [System.IO.File]::ReadAllBytes($image)
    if ([Convert]::ToHexString([byte[]]($bytes[0..7])) -ne '89504E470D0A1A0A') { throw "Invalid PNG: $image." }
    [Array]::Reverse($bytes, 16, 4)
    [Array]::Reverse($bytes, 20, 4)
    $width = [BitConverter]::ToUInt32($bytes, 16)
    $height = [BitConverter]::ToUInt32($bytes, 20)
    $requestedSize = $capture.Arguments[-1].Split('x')
    if ($width -ne [uint32]$requestedSize[0] -or $height -ne [uint32]$requestedSize[1]) {
        throw "Wrong capture size for $($capture.Name): ${width}x${height}, expected $($requestedSize -join 'x')."
    }
    @{
        name = $capture.Name
        arguments = $capture.Arguments
        exitCode = $process.ExitCode
        width = $width
        height = $height
        sha256 = (Get-FileHash $image -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $process.Dispose()
}
$results | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $output 'captures.json')
$results | Format-Table name, width, height, exitCode
