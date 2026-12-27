# Marks store mods as checked after review. Usage: scripts\sign-mods.ps1 <file.txt|file.rhai>...
# Writes the file's SHA-256 into mods\verified.txt and signs that list (mods\verified.sig) with the owner's key
# (%USERPROFILE%\.winrust\update-signing.key, tools/winrust-sign). WinRust shows "Checked by a moderator" only for a mod
# whose downloaded bytes match the signed hash. A file changed later loses the mark until it is checked and signed again.
# -Moderators: the moderators' list (mods\checked.txt, checked.sig) and key instead; .github/workflows/sign-mod.yml runs that.
param([Parameter(Mandatory)][string[]]$Files, [switch]$Moderators)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$mods = Join-Path $root 'mods'
$name = if ($Moderators) { 'checked' } else { 'verified' }
$list = Join-Path $mods "$name.txt"
$sig = Join-Path $mods "$name.sig"
# never the owner's update key for the moderators' list
if ($Moderators -and -not $env:WINRUST_SIGNING_KEY) { throw 'WINRUST_SIGNING_KEY must name the file with the moderators'' key' }
cargo build --release -p winrust-sign --manifest-path (Join-Path $root 'Cargo.toml'); if ($LASTEXITCODE) { throw 'winrust-sign build failed' }
$tool = Join-Path $root 'target\release\winrust-sign.exe'
$pub = Join-Path $root 'mods-key.pub'
$map = @{}
if (Test-Path $list) {
    if ($Moderators) {
        # signing keeps the entries that are there: without this, one added by hand or by a bad merge would become valid
        & $tool verify $list $sig $pub
        if ($LASTEXITCODE) { throw 'mods\checked.txt does not match checked.sig and mods-key.pub, so its entries cannot be kept. Restore both files, or delete both to start a new list.' }
    }
    Get-Content $list -Encoding UTF8 | Select-Object -Skip 1 | ForEach-Object { $h, $f = $_ -split ' ', 2; if ($f) { $map[$f] = $h } }
} elseif ($Moderators -and (Test-Path $sig)) {
    # half deleted: a new list here would drop the marks of all the other mods without a word
    throw 'mods\checked.txt is missing but checked.sig is there. Restore both files, or delete both to start a new list.'
}
$index = Get-Content (Join-Path $mods 'index.txt') -Encoding UTF8
foreach ($f in $Files) {
    $f = Split-Path $f -Leaf
    $p = Join-Path $mods $f
    if (-not (Test-Path $p)) { throw "$f is not in mods\" }
    if (-not ($index | Where-Object { ($_ -split '\|')[0].Trim() -eq $f })) { throw "$f is not listed in mods\index.txt" }
    if ([IO.File]::ReadAllText($p).Contains("`r")) { throw "$f has CRLF line ends: GitHub serves it with LF, the hash would not match" }
    $map[$f] = (Get-FileHash $p -Algorithm SHA256).Hash.ToLower()
    "checked: $f"
}
$lines = $map.Keys | Where-Object { Test-Path (Join-Path $mods $_) } | Sort-Object | ForEach-Object { "$($map[$_]) $_" }
[IO.File]::WriteAllText($list, "winrust-mods 1`n" + (($lines -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
& $tool sign $list $sig
if ($LASTEXITCODE) { throw 'signing failed (no key?)' }
if ($Moderators) {
    # a key that does not belong to mods-key.pub would leave every mod of the list unchecked, without a word
    & $tool verify $list $sig $pub
    if ($LASTEXITCODE) { throw 'the private key does not belong to mods-key.pub' }
}
"signed: mods\$name.txt, mods\$name.sig. Commit both together with the mod."
