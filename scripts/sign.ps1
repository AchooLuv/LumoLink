param(
  [Parameter(ValueFromRemainingArguments = $true)]
  [string[]]$Files
)

# LumoLink 代码签名脚本
# - 由 Tauri 的 bundle.windows.signCommand 在打包过程中调用（传入 %1 二进制路径）
# - 也可手动运行：npm run sign（默认签 target/release/lumolink.exe 与 NSIS 安装包）
#
# 证书选择优先级：
#   1. 环境变量 LUMOLINK_SIGN_PFX + LUMOLINK_SIGN_PFX_PASSWORD（PFX 文件，推荐正式证书）
#   2. 环境变量 LUMOLINK_SIGN_THUMBPRINT（当前用户证书存储中的 SHA1 指纹）
#   3. 当前用户证书存储中主题以 CN=LumoLink 开头、带私钥的代码签名证书（默认使用本机自签名证书）
# 时间戳服务器：LUMOLINK_SIGN_TIMESTAMP（默认依次尝试 sectigo、digicert）

$ErrorActionPreference = "Stop"

function Resolve-SigningCert {
  if ($env:LUMOLINK_SIGN_PFX) {
    $pwd = if ($env:LUMOLINK_SIGN_PFX_PASSWORD) {
      ConvertTo-SecureString -String $env:LUMOLINK_SIGN_PFX_PASSWORD -AsPlainText -Force
    } else {
      New-Object System.Security.SecureString
    }
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($env:LUMOLINK_SIGN_PFX, $pwd)
    if (-not $cert.HasPrivateKey) { throw "PFX 中没有私钥：$($env:LUMOLINK_SIGN_PFX)" }
    return $cert
  }

  if ($env:LUMOLINK_SIGN_THUMBPRINT) {
    $cert = Get-Item "Cert:\CurrentUser\My\$($env:LUMOLINK_SIGN_THUMBPRINT)"
    if (-not $cert.HasPrivateKey) { throw "证书没有私钥：$($env:LUMOLINK_SIGN_THUMBPRINT)" }
    return $cert
  }

  $cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.HasPrivateKey -and $_.Subject -like "CN=LumoLink*" } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1
  if (-not $cert) {
    throw "未找到代码签名证书。请先运行 scripts/init-dev-cert.ps1 生成开发证书，或设置 LUMOLINK_SIGN_PFX / LUMOLINK_SIGN_THUMBPRINT。"
  }
  return $cert
}

function Resolve-Targets {
  if ($Files -and $Files.Count -gt 0) {
    return @($Files | Where-Object { $_ })
  }
  $root = Split-Path -Parent $PSScriptRoot
  $targets = @()
  $exe = Join-Path $root "target\release\lumolink.exe"
  if (Test-Path $exe) { $targets += $exe }
  $nsisDir = Join-Path $root "target\release\bundle\nsis"
  if (Test-Path $nsisDir) {
    $targets += Get-ChildItem $nsisDir -Filter *.exe | ForEach-Object { $_.FullName }
  }
  return $targets
}

$cert = Resolve-SigningCert
$targets = Resolve-Targets
if (-not $targets -or $targets.Count -eq 0) {
  Write-Host "没有需要签名的文件。"
  exit 0
}

$servers = if ($env:LUMOLINK_SIGN_TIMESTAMP) {
  @($env:LUMOLINK_SIGN_TIMESTAMP)
} else {
  @("http://timestamp.sectigo.com", "http://timestamp.digicert.com")
}
$failed = 0

Write-Host "签名证书：$($cert.Subject) [$($cert.Thumbprint)]"

foreach ($file in $targets) {
  if (-not (Test-Path -LiteralPath $file)) {
    Write-Warning "文件不存在，跳过：$file"
    continue
  }
  $sig = $null
  foreach ($ts in $servers) {
    try {
      $candidate = Set-AuthenticodeSignature -FilePath $file -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $ts -ErrorAction Stop
      if ($candidate -and $candidate.SignerCertificate) {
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
    $sig = Set-AuthenticodeSignature -FilePath $file -Certificate $cert -HashAlgorithm SHA256
  }
  if (-not $sig -or -not $sig.SignerCertificate) {
    Write-Host "签名失败：$file — $($sig.StatusMessage)" -ForegroundColor Red
    $failed++
  } else {
    Write-Host "已签名 [$($sig.Status)] $file"
  }
}

if ($failed -gt 0) { exit 1 }
