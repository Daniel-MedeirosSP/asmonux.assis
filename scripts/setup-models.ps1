$ErrorActionPreference = "Stop"

$ModelsDir = if ($env:ASMONUX_ASSIS_MODELS_DIR) { $env:ASMONUX_ASSIS_MODELS_DIR } else { Join-Path $HOME ".asmonux.assis\models" }
New-Item -ItemType Directory -Force -Path $ModelsDir | Out-Null

$LlmFile = Join-Path $ModelsDir "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf"
# STT: NVIDIA Parakeet TDT 0.6B v3 (ONNX int8 do sherpa-onnx, CC-BY-4.0), fixado por commit + SHA-256.
$SttBase = "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/ed5d745623472f97cfc2e6c2916ee248798fc5a8"
$SttDir = Join-Path $ModelsDir "parakeet-tdt-0.6b-v3-int8"
$SttFiles = @(
  @{ Name = "encoder.int8.onnx"; Sha = "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479" }
  @{ Name = "decoder.int8.onnx"; Sha = "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5" }
  @{ Name = "joiner.int8.onnx"; Sha = "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98" }
  @{ Name = "tokens.txt"; Sha = "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d" }
)
$TtsFile = Join-Path $ModelsDir "pt_BR-faber-medium.onnx"

Write-Host "==> Baixando modelos offline para $ModelsDir (orcamento LLM <= 2 GiB)..."

if (-not (Test-Path $LlmFile)) {
  Invoke-WebRequest -Uri "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf" -OutFile $LlmFile
}

$Size = (Get-Item $LlmFile).Length
if ($Size -gt 2147483648) {
  throw "Modelo LLM ($Size bytes) excede o orcamento de 2 GiB."
}

New-Item -ItemType Directory -Force -Path $SttDir | Out-Null
foreach ($f in $SttFiles) {
  $dest = Join-Path $SttDir $f.Name
  if (-not (Test-Path $dest)) {
    Invoke-WebRequest -Uri "$SttBase/$($f.Name)" -OutFile "$dest.part"
    if ((Get-FileHash "$dest.part" -Algorithm SHA256).Hash -ne $f.Sha.ToUpper()) {
      Remove-Item "$dest.part"
      throw "SHA-256 de $($f.Name) nao confere."
    }
    Move-Item "$dest.part" $dest
  }
}

if (-not (Test-Path $TtsFile)) {
  Invoke-WebRequest -Uri "https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx" -OutFile $TtsFile
  Invoke-WebRequest -Uri "https://huggingface.co/rhasspy/piper-voices/resolve/main/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx.json" -OutFile "$TtsFile.json"
}

Write-Host "==> Setup offline concluido!"
Get-ChildItem $ModelsDir
