# 生成本机开发用自签名代码签名证书（仅用于本机/测试，不会消除其它机器的 SmartScreen 提示）
# 正式分发请使用 CA 签发的代码签名证书（PFX 或证书存储指纹），见 scripts/sign.ps1 说明。
$ErrorActionPreference = "Stop"

$existing = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
  Where-Object { $_.HasPrivateKey -and $_.Subject -like "CN=LumoLink*" } |
  Sort-Object NotAfter -Descending |
  Select-Object -First 1

if ($existing) {
  $cert = $existing
  Write-Host "已存在代码签名证书，跳过生成。"
} else {
  $cert = New-SelfSignedCertificate -Type CodeSigningCert `
    -Subject "CN=LumoLink, O=LumoLink, C=CN" `
    -FriendlyName "LumoLink Code Signing (Self-Signed)" `
    -CertStoreLocation "Cert:\CurrentUser\My" `
    -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 `
    -NotAfter (Get-Date).AddYears(3) -KeyExportPolicy Exportable
  Write-Host "已生成自签名代码签名证书。"
}

$cerDir = Join-Path (Split-Path -Parent $PSScriptRoot) "assets\signing"
New-Item -ItemType Directory -Force -Path $cerDir | Out-Null
$cerPath = Join-Path $cerDir "lumolink-codesign.cer"
Export-Certificate -Cert $cert -FilePath $cerPath -Type CERT | Out-Null

Write-Host "主题：$($cert.Subject)"
Write-Host "指纹：$($cert.Thumbprint)"
Write-Host "有效期至：$($cert.NotAfter)"
Write-Host "公钥证书已导出：$cerPath"
Write-Host "如需让本机完全信任该签名，可双击 .cer 安装到「受信任的根证书颁发机构」。"
