$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Drawing, System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ProfileInput {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, int data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int length);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    public delegate bool EnumProc(IntPtr window, IntPtr parameter);
    public sealed class NativeWindow { public IntPtr Handle; public string Title; public int Width, Height; public bool Visible; }
    public static NativeWindow[] WindowsForProcess(uint process) {
        var windows = new System.Collections.Generic.List<NativeWindow>();
        EnumWindows(delegate(IntPtr window, IntPtr parameter) {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != process) return true;
            var text = new System.Text.StringBuilder(256);
            GetWindowText(window, text, text.Capacity);
            Rect rect;
            GetClientRect(window, out rect);
            windows.Add(new NativeWindow { Handle = window, Title = text.ToString(), Width = rect.Right - rect.Left, Height = rect.Bottom - rect.Top, Visible = IsWindowVisible(window) });
            return true;
        }, IntPtr.Zero);
        return windows.ToArray();
    }
}
'@
[void][ProfileInput]::SetProcessDPIAware()
$project = Split-Path $PSScriptRoot -Parent
$output = Join-Path $project 'target/windows-ui/profile-navigation'
New-Item -ItemType Directory -Force $output | Out-Null
$exe = Join-Path $project 'target/x86_64-pc-windows-msvc/release/rsblox.exe'
$previousFonts = $env:RSBLOX_FONT_DIR
$env:RSBLOX_FONT_DIR = Join-Path $output 'no-fonts'
$process = $null
$window = [IntPtr]::Zero
$automationRoot = $null
$steps = [System.Collections.Generic.List[object]]::new()
$clicks = [System.Collections.Generic.List[object]]::new()
$report = @{ status = 'failed'; fontMode = 'fallback'; steps = $steps; clicks = $clicks; scope = 'Real Windows mouse/keyboard guest Profile, experience Servers, User creator and public 2D Avatar navigation. No authenticated writes or WebView operations.' }

function Find-Control([string]$Name, [System.Windows.Automation.ControlType]$Type = $null) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    if ($null -ne $Type) {
        $condition = [System.Windows.Automation.AndCondition]::new($condition, [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty, $Type))
    }
    return $automationRoot.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}

function Save-Tree([string]$Name = 'automation-tree') {
    $elements = $automationRoot.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    $nodes = @($automationRoot) + @($elements | Select-Object -First 400)
    $nodes | ForEach-Object {
        $node = $_.Current
        @{ name = $node.Name; role = $node.ControlType.ProgrammaticName; framework = $node.FrameworkId; handle = $node.NativeWindowHandle; bounds = [string]$node.BoundingRectangle }
    } | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $output ($Name + '.json'))
}

function Wait-Control([string]$Name, [int]$Seconds = 15, [System.Windows.Automation.ControlType]$Type = $null, [int]$ScrollDirection = 0) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ($process.HasExited) { throw "rsblox exited while waiting for $Name, exit $($process.ExitCode)." }
        $control = Find-Control $Name $Type
        if ($null -ne $control) { return $control }
        if ($ScrollDirection -ne 0) { Wheel $ScrollDirection }
        if ($ScrollDirection -eq 0) { Start-Sleep -Milliseconds 200 }
    }
    return $null
}

function Save-Frame([string]$Name) {
    $rect = [ProfileInput+Rect]::new()
    if (![ProfileInput]::GetClientRect($window, [ref]$rect)) { throw 'Could not read the native client bounds.' }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    if ($width -ne 700 -or $height -ne 600) { throw "Wrong native client size: ${width}x${height}." }
    $origin = [ProfileInput+Point]::new()
    if (![ProfileInput]::ClientToScreen($window, [ref]$origin)) { throw 'Could not locate the native client.' }
    $bitmap = [System.Drawing.Bitmap]::new($width, $height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $path = Join-Path $output ($Name + '.png')
    try {
        $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
    $steps.Add(@{ name = $Name; width = $width; height = $height; sha256 = (Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant() })
}

function Wheel([int]$Direction) {
    $origin = [ProfileInput+Point]::new()
    if (![ProfileInput]::ClientToScreen($window, [ref]$origin)) { throw 'Could not locate the native client.' }
    [void][ProfileInput]::SetCursorPos($origin.X + 666, $origin.Y + 400)
    [ProfileInput]::mouse_event(0x0800, 0, 0, $Direction * 120, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
}

function Click-Control([string]$Name, [int]$ScrollDirection = -1) {
    for ($attempt = 0; $attempt -lt 24; $attempt++) {
        $control = Find-Control $Name
        if ($null -ne $control -and !$control.Current.IsOffscreen -and $control.Current.IsEnabled) {
            $bounds = $control.Current.BoundingRectangle
            Start-Sleep -Milliseconds 250
            $settled = Find-Control $Name
            if ($null -eq $settled -or !$bounds.Equals($settled.Current.BoundingRectangle)) { continue }
            $control = $settled
            $origin = [ProfileInput+Point]::new()
            if (![ProfileInput]::ClientToScreen($window, [ref]$origin)) { throw 'Could not locate the native client.' }
            $visible = [System.Windows.Rect]::Intersect($bounds, [System.Windows.Rect]::new($origin.X + 64, $origin.Y + 86, 604, 492))
            if (!$visible.IsEmpty -and $visible.Width -gt 8 -and $visible.Height -ge [Math]::Min($bounds.Height, 32)) {
                if ([ProfileInput]::GetForegroundWindow() -ne $window) { throw 'The rsblox window is not in the foreground.' }
                $clicks.Add(@{ name = $Name; role = $control.Current.ControlType.ProgrammaticName; bounds = $bounds.ToString(); visible = $visible.ToString(); x = [int]($visible.X + $visible.Width / 2); y = [int]($visible.Y + $visible.Height / 2) })
                [void][ProfileInput]::SetCursorPos([int]($visible.X + $visible.Width / 2), [int]($visible.Y + $visible.Height / 2))
                Start-Sleep -Milliseconds 200
                Save-Frame ('click-' + $clicks.Count + '-hover')
                [ProfileInput]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
                Start-Sleep -Milliseconds 80
                [ProfileInput]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
                Start-Sleep -Milliseconds 400
                return
            }
        }
        Wheel $ScrollDirection
    }
    throw "Could not physically click the visible control: $Name."
}

function Escape {
    if ([ProfileInput]::GetForegroundWindow() -ne $window) { throw 'The rsblox window lost keyboard focus.' }
    [ProfileInput]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [ProfileInput]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500
}

function Invoke-ProfileNavigation {
    if ($null -eq (Wait-Control 'Refresh')) {
        Save-Frame 'controls-unavailable'
        Save-Tree
        throw 'Native Profile controls are not available through Windows UI Automation.'
    }
    if ($null -eq (Wait-Control 'Rocket Arena' 45 $null -1)) {
        Save-Frame 'profile-unavailable'
        $report.status = 'inconclusive'
        $report.reason = 'Roblox did not provide the expected public featured experience. No game click or navigation success is claimed.'
        return
    }
    Save-Frame 'profile'
    Click-Control 'Rocket Arena'
    if ($null -eq (Wait-Control ([string][char]0x2039 + '  Back'))) { throw 'The real game-card click did not open experience details.' }
    if ($null -eq (Wait-Control 'By Roblox' 45 ([System.Windows.Automation.ControlType]::Hyperlink))) {
        Save-Frame 'creator-unavailable'
        Save-Tree
        if ($null -ne (Find-Control 'By Roblox')) { throw 'The creator is present, but its UI Automation role is not Hyperlink.' }
        $report.status = 'inconclusive'
        $report.reason = 'The experience opened, but Roblox did not provide the expected User creator. No creator or return-flow success is claimed.'
        return
    }
    Save-Frame 'experience-before-servers'
    Save-Tree 'experience-before-servers-tree'
    Click-Control 'Servers'
    Save-Frame 'servers-click-attempt'
    if ($null -eq (Wait-Control 'Other Servers')) { throw 'The actual Servers tab click did not show its content.' }
    Wheel -1
    Start-Sleep -Milliseconds 350
    Save-Frame 'servers'
    Click-Control 'By Roblox' 1
    if ($null -eq (Wait-Control 'View Avatar' 45)) { throw 'The actual User creator click did not open internal Profile.' }
    Save-Frame 'creator'
    Click-Control 'View Avatar'
    if ($null -eq (Wait-Control '2D' 45)) { throw 'The actual View Avatar click did not open the public Avatar viewer.' }
    Click-Control '2D'
    Save-Frame 'public-avatar'
    Escape
    if ($null -eq (Wait-Control 'View Avatar')) { throw 'Escape did not return from public Avatar to creator Profile.' }
    Save-Frame 'creator-return'
    Escape
    if ($null -eq (Wait-Control 'Other Servers')) { throw 'Escape did not restore the original experience Servers tab.' }
    Save-Frame 'servers-return'
    Escape
    if ($null -eq (Wait-Control 'View Avatar')) { throw 'Escape did not return to the original Profile.' }
    Save-Frame 'profile-return'
    $report.status = 'passed'
}

try {
    $process = Start-Process -FilePath $exe -WorkingDirectory $project -ArgumentList @('--profile', '1', '--theme', 'dark', '--size', '700x600') -RedirectStandardOutput (Join-Path $output 'app.stdout.log') -RedirectStandardError (Join-Path $output 'app.stderr.log') -PassThru
    $null = $process.Handle
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while ($window -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline) {
        if ($process.HasExited) { throw "rsblox exited before showing its window: $($process.ExitCode)." }
        $candidate = [ProfileInput]::WindowsForProcess($process.Id) | Where-Object { $_.Title -eq 'rsblox' -and $_.Visible } | Select-Object -First 1
        if ($null -ne $candidate) {
            [void][ProfileInput]::ShowWindow($candidate.Handle, 9)
            $client = [ProfileInput+Rect]::new()
            if ([ProfileInput]::GetClientRect($candidate.Handle, [ref]$client) -and $client.Right -gt 0 -and $client.Bottom -gt 0) { $window = $candidate.Handle }
        }
        Start-Sleep -Milliseconds 200
    }
    [ProfileInput]::WindowsForProcess($process.Id) | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 (Join-Path $output 'native-windows.json')
    if ($window -eq [IntPtr]::Zero) { throw 'The native rsblox window did not appear.' }
    [void][ProfileInput]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, 0, 0, 0x0005)
    [void][ProfileInput]::SetForegroundWindow($window)
    Start-Sleep -Milliseconds 500
    Save-Frame 'initial-window'
    $automationRoot = [System.Windows.Automation.AutomationElement]::FromHandle($window)
    Invoke-ProfileNavigation
} catch {
    $failure = $_
    $report.reason = $failure.Exception.Message
    if ($window -ne [IntPtr]::Zero -and $null -ne $process -and !$process.HasExited) {
        try {
            Save-Frame 'failure'
            if ($null -ne $automationRoot) { Save-Tree 'failure-tree' }
        } catch {
            $report.diagnosticError = $_.Exception.Message
        }
    }
    throw $failure
} finally {
    if ($null -ne $process -and !$process.HasExited) {
        if ($window -ne [IntPtr]::Zero) { [void][ProfileInput]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) }
        if ($window -eq [IntPtr]::Zero) { [void]$process.CloseMainWindow() }
        if (!$process.WaitForExit(20000)) {
            $process.Kill()
            $process.WaitForExit()
            $report.status = 'failed'
            $report.reason = "$($report.reason) The native application did not close normally."
        }
    }
    if ($null -ne $process) {
        $process.WaitForExit()
        $report.exitCode = $process.ExitCode
        if ($process.ExitCode -ne 0) { $report.status = 'failed'; $report.reason = "$($report.reason) Native exit code: $($process.ExitCode)." }
        $process.Dispose()
    }
    $env:RSBLOX_FONT_DIR = $previousFonts
    $report | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 (Join-Path $output 'navigation.json')
}
if ($report.status -eq 'failed') { throw $report.reason }
Write-Output "Windows guest navigation: $($report.status)."
