# SPDX-License-Identifier: AGPL-3.0-only
# Installs the package in dist\ for this user, starts Mujam and takes a picture of the screen.
$ErrorActionPreference = 'Stop'

$setup = Get-ChildItem dist\*-setup.exe | Select-Object -First 1
$install = Start-Process -FilePath $setup.FullName -ArgumentList '/S' -Wait -PassThru
if ($install.ExitCode) { throw "The installation failed with $($install.ExitCode)." }
$program = "$env:LOCALAPPDATA\Mujam\mujam.exe"
if (!(Test-Path $program)) { throw "$program is not there." }

$env:MUJAM_DATA_DIR = "$env:RUNNER_TEMP\mujam-data"
$env:MUJAM_CONFIG_DIR = "$env:RUNNER_TEMP\mujam-config"
$window = Start-Process -FilePath $program -ArgumentList '"ذهب الطلاب إلى المكتبة"' -PassThru
Start-Sleep -Seconds 20
$window.Refresh()
if ($window.HasExited) { throw "Mujam ended by itself with $($window.ExitCode)." }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$picture = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
$graphics = [System.Drawing.Graphics]::FromImage($picture)
$graphics.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
$picture.Save("$PWD\window-windows.png")
if ($window.MainWindowTitle -ne 'Mujam') { throw "The title is '$($window.MainWindowTitle)'." }
$window.Kill()

# A silent removal has to leave the user's data alone.
New-Item -ItemType File -Force "$env:MUJAM_DATA_DIR\mine" | Out-Null
Start-Process -FilePath "$env:LOCALAPPDATA\Mujam\uninstall.exe" -ArgumentList '/S' -Wait
Start-Sleep -Seconds 5
if (Test-Path $program) { throw "$program is still there." }
if (!(Test-Path "$env:MUJAM_DATA_DIR\mine")) { throw "The data is gone." }
