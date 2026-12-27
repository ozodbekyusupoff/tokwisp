# Installs TokWisp for the current user:  irm https://tokwisp.web.app/install.ps1 | iex
# Environment: TOKWISP_INSTALL_DIR (default ~\.local\bin), TOKWISP_BASE_URL (another release server).
# Needs no administrator and changes no environment variable. Everything is in a function, so a cut download runs nothing.

function Install-TokWisp {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $base = if ($env:TOKWISP_BASE_URL) { $env:TOKWISP_BASE_URL.TrimEnd('/') } else { 'https://github.com/ozodbekyusupoff/tokwisp/releases' }
    if ($base -notmatch '^(https://|http://(127\.0\.0\.1|localhost):)') { throw 'TOKWISP_BASE_URL must start with https://' }
    $dir = if ($env:TOKWISP_INSTALL_DIR) { $env:TOKWISP_INSTALL_DIR } else { Join-Path $HOME '.local\bin' }
    if (-not [IO.Path]::IsPathRooted($dir)) { throw 'TOKWISP_INSTALL_DIR must be an absolute path' }
    if (-not [Environment]::Is64BitOperatingSystem) { throw 'There is no ready-made build for 32-bit Windows; build it with cargo' }

    # Windows on ARM runs this build through its x64 emulation.
    $asset = 'tokwisp-x86_64-pc-windows-gnu.zip'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('tokwisp-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        Write-Host 'Downloading TokWisp for Windows'
        Invoke-WebRequest -UseBasicParsing -Uri "$base/latest/download/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')
        Invoke-WebRequest -UseBasicParsing -Uri "$base/latest/download/$asset" -OutFile (Join-Path $tmp $asset)

        $want = $null
        foreach ($line in Get-Content (Join-Path $tmp 'SHA256SUMS')) {
            $part = $line -split '\s+', 2
            if ($part.Count -eq 2 -and $part[1].Trim().TrimStart('*') -eq $asset) { $want = $part[0]; break }
        }
        if (-not $want) { throw "The release has no checksum for $asset" }
        $have = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $tmp $asset)).Hash
        if ($have -ne $want) { throw "The checksum of $asset does not match; nothing was installed" }

        Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath (Join-Path $tmp 'files')
        $program = Get-ChildItem -Path (Join-Path $tmp 'files') -Recurse -Filter 'tokwisp.exe' | Select-Object -First 1
        if (-not $program) { throw 'The archive has no tokwisp.exe' }
        $version = & $program.FullName --version
        if ($LASTEXITCODE -ne 0) { throw 'The program does not start on this system' }

        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        Set-TokWispFile $program.FullName (Join-Path $dir 'tokwisp.exe')
        Write-Host "Installed $version to $dir\tokwisp.exe"

        # The short name, unless it already belongs to another program.
        $tw = Join-Path $dir 'tw.exe'
        $found = Get-Command tw -ErrorAction SilentlyContinue | Select-Object -First 1
        $names = @()
        if (Test-Path $tw) { $names += $tw }
        if ($found) { $names += if ($found.Source) { $found.Source } else { $found.Name } }
        $other = $null
        foreach ($name in $names) {
            $ours = $false
            try { $ours = "$(& $name --version 2>$null)" -match 'tokwisp' } catch { $ours = $false }
            if (-not $ours) { $other = $name; break }
        }
        if (-not $other) {
            Set-TokWispFile $program.FullName $tw
            Write-Host 'The short name is tw'
        } else {
            Write-Host "The short name tw was not created: $other is another program. Use tokwisp instead."
        }
    } finally {
        Remove-Item -Recurse -Force -Path $tmp -ErrorAction SilentlyContinue
    }

    $onPath = ($env:PATH -split ';' | ForEach-Object { $_.TrimEnd('\') }) -contains $dir.TrimEnd('\')
    if (-not $onPath) {
        Write-Host ''
        Write-Host "$dir is not on your PATH. Add it for your account with:"
        Write-Host "  [Environment]::SetEnvironmentVariable('Path', [Environment]::GetEnvironmentVariable('Path', 'User') + ';$($dir -replace "'", "''")', 'User')"
    }
    Write-Host ''
    Write-Host 'Next: connect your agents (shows the plan and asks first)'
    Write-Host '  tokwisp init'
}

# A running .exe cannot be overwritten, but it can be renamed.
function Set-TokWispFile($from, $to) {
    $old = "$to.old"
    Remove-Item -Force -Path $old -ErrorAction SilentlyContinue
    if (Test-Path $to) { Move-Item -Force -Path $to -Destination $old }
    try {
        Copy-Item -Path $from -Destination $to
    } catch {
        if (Test-Path $old) { Move-Item -Force -Path $old -Destination $to }
        throw
    }
    Remove-Item -Force -Path $old -ErrorAction SilentlyContinue
}

Install-TokWisp
