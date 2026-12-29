param(
  [switch]$Build,
  [switch]$Release,
  [Parameter(ValueFromRemainingArguments = $true)]
  [string[]]$Files
)

# LumoLink 代码签名脚本
# - npm run tauri:build:signed 先签主程序，再打包并签安装器。
# - npm run sign 可指定文件，默认只签当前版本的主程序及 x64 安装器。
#
# 证书选择优先级：
#   1. 环境变量 LUMOLINK_SIGN_PFX + LUMOLINK_SIGN_PFX_PASSWORD（PFX 文件，推荐正式证书）
#   2. 环境变量 LUMOLINK_SIGN_THUMBPRINT（当前用户证书存储中的 SHA1 指纹）
#   3. 当前用户证书存储中主题以 CN=LumoLink 开头、带私钥的代码签名证书（默认使用本机自签名证书）
# 时间戳服务器：LUMOLINK_SIGN_TIMESTAMP（默认依次尝试 sectigo、digicert）

$ErrorActionPreference = "Stop"
$env:PSModulePath = "$env:WINDIR\System32\WindowsPowerShell\v1.0\Modules;$env:PSModulePath"

function Resolve-SigningCert {
  $store = New-Object System.Security.Cryptography.X509Certificates.X509Store("My", "CurrentUser")
  $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadOnly)
  $installedCerts = @($store.Certificates)
  $store.Close()

  if ($env:LUMOLINK_SIGN_PFX) {
    $password = if ($env:LUMOLINK_SIGN_PFX_PASSWORD) {
      ConvertTo-SecureString -String $env:LUMOLINK_SIGN_PFX_PASSWORD -AsPlainText -Force
    } else {
      New-Object System.Security.SecureString
    }
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($env:LUMOLINK_SIGN_PFX, $password)
    if (-not $cert.HasPrivateKey) { throw "PFX 中没有私钥：$($env:LUMOLINK_SIGN_PFX)" }
    return $cert
  }

  if ($env:LUMOLINK_SIGN_THUMBPRINT) {
    $cert = $installedCerts | Where-Object { $_.Thumbprint -eq $env:LUMOLINK_SIGN_THUMBPRINT } | Select-Object -First 1
    if (-not $cert) { throw "未找到证书：$($env:LUMOLINK_SIGN_THUMBPRINT)" }
    if (-not $cert.HasPrivateKey) { throw "证书没有私钥：$($env:LUMOLINK_SIGN_THUMBPRINT)" }
    return $cert
  }

  $cert = $installedCerts |
    Where-Object {
      $_.HasPrivateKey -and $_.Subject -like "CN=LumoLink*" -and
      $_.NotBefore -le (Get-Date) -and $_.NotAfter -gt (Get-Date) -and
      $_.EnhancedKeyUsageList.ObjectId -contains '1.3.6.1.5.5.7.3.3'
    } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1
  if (-not $cert) {
    throw "未找到代码签名证书。请先运行 scripts/init-dev-cert.ps1 生成开发证书，或设置 LUMOLINK_SIGN_PFX / LUMOLINK_SIGN_THUMBPRINT。"
  }
  return $cert
}

$servers = if ($env:LUMOLINK_SIGN_TIMESTAMP) {
  @($env:LUMOLINK_SIGN_TIMESTAMP)
} else {
  @("http://timestamp.sectigo.com", "http://timestamp.digicert.com")
}

function Set-FileSignature([string]$file) {
  if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "签名文件不存在：$file" }
  $sig = $null
  foreach ($ts in $servers) {
    try {
      $candidate = Set-AuthenticodeSignature -LiteralPath $file -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $ts
      if ($candidate.SignerCertificate.Thumbprint -eq $cert.Thumbprint -and $candidate.TimeStamperCertificate) {
        $sig = $candidate
        break
      }
      Write-Warning "时间戳服务器 $ts 未完成签名：$($candidate.StatusMessage)"
    } catch {
      Write-Warning "时间戳服务器 $ts 签名异常：$($_.Exception.Message)"
    }
  }
  if (-not $sig) {
    Write-Warning "所有时间戳服务器均不可用，改为不带时间戳签名：$file"
    Set-AuthenticodeSignature -LiteralPath $file -Certificate $cert -HashAlgorithm SHA256 | Out-Null
  }
  $check = Get-AuthenticodeSignature -LiteralPath $file
  if ($check.SignerCertificate.Thumbprint -ne $cert.Thumbprint -or $check.Status -notin 'Valid','NotTrusted') {
    throw "签名验证失败：$file — $($check.StatusMessage)"
  }
  if ($check.Status -eq 'NotTrusted') { Write-Warning "本机不信任此证书：$file" }
  Write-Host "已签名 [$($check.Status)] $file"
}

if ($Build -and $Files) { throw '构建模式不接受额外的文件路径。' }
$cert = Resolve-SigningCert
if ($Release) {
  $pin = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'update-signer-sha256.txt') -Raw).Trim()
  $sha = [Security.Cryptography.SHA256]::Create()
  try {
    $fingerprint = [BitConverter]::ToString($sha.ComputeHash($cert.RawData)).Replace('-', '')
  } finally { $sha.Dispose() }
  if ($fingerprint -ne $pin) { throw '发版证书与应用内更新认可的证书不符。请使用当前发布证书。' }
}
Write-Host "签名证书：$($cert.Subject) [$($cert.Thumbprint)]"
if ($Files) {
  foreach ($file in $Files) { Set-FileSignature $file }
  return
}

$root = Split-Path -Parent $PSScriptRoot
$config = Get-Content -LiteralPath "$root\src-tauri\tauri.conf.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$releaseDir = Join-Path $root 'target\release'
if ($Build) {
  # 仅为本次构建补充默认安装位置，优先使用 PATH 中已有的工具链。
  if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) { $env:Path += ";$env:USERPROFILE\.cargo\bin" }
  if (-not (Get-Command dlltool.exe -ErrorAction SilentlyContinue)) { $env:Path += ';C:\msys64\ucrt64\bin' }
  $metadata = cargo.exe metadata --no-deps --format-version 1 | ConvertFrom-Json
  if ($LASTEXITCODE -ne 0) { throw '无法读取 Cargo 构建目录。' }
  $releaseDir = Join-Path $metadata.target_directory 'release'
  $tauri = Join-Path $root 'node_modules\.bin\tauri.cmd'
  & $tauri build --no-bundle --no-sign
  if ($LASTEXITCODE -ne 0) { throw '主程序构建失败。' }
}
$exe = Join-Path $releaseDir 'lumolink.exe'
$installer = Join-Path $releaseDir "bundle\nsis\$($config.productName)_$($config.version)_x64-setup.exe"
if (-not $Build -and -not (Test-Path -LiteralPath $installer)) { throw "未找到当前版本安装器：$installer" }
Set-FileSignature $exe
if ($Build) {
  # Tauri 默认会把包类型写回主程序，这会破坏已有签名。
  $signedHash = (Get-FileHash -LiteralPath $exe).Hash
  & $tauri bundle --bundles nsis --no-sign --no-binary-patching
  if ($LASTEXITCODE -ne 0) { throw 'NSIS 打包失败。' }
  if ((Get-FileHash -LiteralPath $exe).Hash -ne $signedHash) { throw '打包时已签名的主程序发生了变化。' }
}
Set-FileSignature $installer
