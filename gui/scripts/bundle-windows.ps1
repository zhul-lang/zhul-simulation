# Package zs-gui for Windows (.exe portable archive + WiX .wxs / .msi).
[CmdletBinding()]
param(
    [string]$Version = $(if ($env:ZS_GUI_VERSION) { $env:ZS_GUI_VERSION } else { "0.6.0" }),
    [string]$Arch = $(if ($env:ZS_WINDOWS_ARCH) { $env:ZS_WINDOWS_ARCH } else { "x86_64" })
)

$ErrorActionPreference = "Stop"

$GuiDir = Split-Path -Parent $PSScriptRoot
Push-Location $GuiDir

try {
    cargo build --release --offline

    $BinPath = Join-Path $GuiDir "target\release\zs-gui.exe"
    if (-not (Test-Path $BinPath)) {
        throw "Binary not found: $BinPath"
    }

    $DistDir = Join-Path $GuiDir "target\dist"
    $StageDir = Join-Path $DistDir "windows"
    if (Test-Path $StageDir) {
        Remove-Item -Recurse -Force $StageDir
    }
    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

    Copy-Item -Force $BinPath (Join-Path $StageDir "zs-gui.exe")
    Copy-Item -Recurse -Force (Join-Path $GuiDir "..\components") (Join-Path $StageDir "components")
    Copy-Item -Recurse -Force (Join-Path $GuiDir "scenes") (Join-Path $StageDir "scenes")

    $VizSrc = Join-Path $GuiDir "..\assets\viz"
    if (Test-Path $VizSrc) {
        $VizDst = Join-Path $StageDir "assets\viz"
        New-Item -ItemType Directory -Force -Path $VizDst | Out-Null
        Copy-Item -Recurse -Force (Join-Path $VizSrc "*") $VizDst
    }

    $IconPng = Join-Path $GuiDir "assets\app-icon-1024.png"
    if (Test-Path $IconPng) {
        Copy-Item -Force $IconPng (Join-Path $StageDir "app-icon-1024.png")
    }

    $PortableExe = Join-Path $DistDir "zhul-schematic-$Version-windows-$Arch.exe"
    Copy-Item -Force $BinPath $PortableExe

    $PortableZip = Join-Path $DistDir "zhul-schematic-$Version-windows-$Arch-portable.zip"
    if (Test-Path $PortableZip) {
        Remove-Item -Force $PortableZip
    }
    Compress-Archive -Path (Join-Path $StageDir "*") -DestinationPath $PortableZip -Force
    Write-Host "Generated portable EXE: $PortableExe"
    Write-Host "Generated portable ZIP: $PortableZip"

    $WxsPath = Join-Path $DistDir "zhul-schematic.wxs"
    $MsiPath = Join-Path $DistDir "zhul-schematic-$Version-windows-$Arch.msi"
    $AssetsFilesXml = if (Test-Path (Join-Path $StageDir "assets")) {
        "      <Files Include=`"$StageDir\assets\**`" Directory=`"AssetsDir`" />"
    } else {
        ""
    }
    $WxsContent = @"
<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Package Name="Zhul Schematic"
           Manufacturer="zhul-simulation"
           Version="$Version"
           UpgradeCode="7A4B2E10-9B4C-4D2E-A1F0-202612130001"
           Scope="perMachine">
    <MajorUpgrade DowngradeErrorMessage="A newer version of Zhul Schematic is already installed." />
    <MediaTemplate EmbedCab="yes" />
    <StandardDirectory Id="ProgramFiles6432Folder">
      <Directory Id="INSTALLFOLDER" Name="Zhul Schematic">
        <Directory Id="ComponentsDir" Name="components" />
        <Directory Id="ScenesDir" Name="scenes" />
        <Directory Id="AssetsDir" Name="assets" />
      </Directory>
    </StandardDirectory>
    <StandardDirectory Id="ProgramMenuFolder" />
    <ComponentGroup Id="AppComponents">
      <Component Id="MainExecutable" Directory="INSTALLFOLDER" Guid="7A4B2E10-9B4C-4D2E-A1F0-202612130002">
        <File Id="ZsGuiExe" Source="$StageDir\zs-gui.exe" KeyPath="yes" />
      </Component>
      <Component Id="StartMenuShortcut" Directory="ProgramMenuFolder" Guid="7A4B2E10-9B4C-4D2E-A1F0-202612130003">
        <Shortcut Id="ZhulShortcut"
                  Name="Zhul Schematic"
                  Target="[INSTALLFOLDER]zs-gui.exe"
                  WorkingDirectory="INSTALLFOLDER" />
        <RegistryValue Root="HKCU" Key="Software\zhul-simulation\ZhulSchematic" Name="installed" Type="integer" Value="1" KeyPath="yes" />
      </Component>
      <Files Include="$StageDir\components\**" Directory="ComponentsDir" />
      <Files Include="$StageDir\scenes\**" Directory="ScenesDir" />
$AssetsFilesXml
    </ComponentGroup>
    <Feature Id="MainFeature" Title="Zhul Schematic" Level="1">
      <ComponentGroupRef Id="AppComponents" />
    </Feature>
  </Package>
</Wix>
"@
    Set-Content -Path $WxsPath -Value $WxsContent -Encoding UTF8
    Write-Host "Generated WiX manifest: $WxsPath"

    $WixCmd = Get-Command wix -ErrorAction SilentlyContinue
    if ($WixCmd) {
        & wix build $WxsPath -o $MsiPath
        Write-Host "Generated MSI installer: $MsiPath"
    } elseif ((Get-Command candle -ErrorAction SilentlyContinue) -and (Get-Command light -ErrorAction SilentlyContinue)) {
        $WixObj = Join-Path $DistDir "zhul-schematic.wixobj"
        & candle $WxsPath -out $WixObj
        & light $WixObj -out $MsiPath
        Write-Host "Generated MSI installer: $MsiPath"
    } elseif ($env:ZS_REQUIRE_MSI -eq "1") {
        throw "WiX toolset (wix or candle+light) is required when ZS_REQUIRE_MSI=1."
    } else {
        Write-Host "WiX toolset not found; run: wix build `"$WxsPath`" -o `"$MsiPath`""
    }
} finally {
    Pop-Location
}
