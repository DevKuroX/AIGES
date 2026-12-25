<#
.SYNOPSIS
Mengemas data non-Git AIGES menjadi satu ZIP, memeriksanya, dan memulihkannya di mesin lain.

.DESCRIPTION
Satu script untuk Windows PowerShell 5.1 (laptop) dan PowerShell 7 (Ubuntu). File ini ASCII saja.
  pack    -Source <folder> -Out <folder> [-Machine laptop] [-Exclude "a.log;sub/dir"]
  verify  -Archive <file.zip>
  restore -Archive <file.zip> -Dest <folder>
Exit code 0 = berhasil, 1 = ditolak atau tidak cocok. Panduan: docs/operations/dev-environment.md

Isi ZIP: manifest.jsonl (baris 1 identitas snapshot, lalu satu baris per file) dan files/<path>.
SQLite disalin lewat online backup, bukan salinan file mentah.
#>
param(
    [Parameter(Mandatory = $true, Position = 0)][ValidateSet('pack', 'verify', 'restore')][string]$Action,
    [string]$Source, [string]$Out, [string]$Machine, [string]$Exclude,
    [string]$Archive, [string]$Dest
)
Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$Format = 'aiges-data-pack/1'
$OnWindows = [Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT
$Utf8 = New-Object System.Text.UTF8Encoding($false)

function Stop-Pack([string[]]$Problems) {
    throw (New-Object System.InvalidOperationException(($Problems -join "`n")))
}

function Import-Helper {
    if ([IntPtr]::Size -ne 8) { Stop-Pack 'Butuh PowerShell 64-bit.' }
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $lib = 'libsqlite3.so.0'
    if ($OnWindows) { $lib = 'winsqlite3' }
    $code = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'aiges-data.cs')).Replace('__SQLITE__', $lib)
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        # 5.1 menulis array sebagai {"value":[],"Count":0} bila tipe tambahan ini ada.
        Remove-TypeData -TypeName System.Array -ErrorAction SilentlyContinue
        Add-Type -TypeDefinition $code -ReferencedAssemblies ([IO.Compression.ZipArchive].Assembly.Location)
    }
    else { Add-Type -TypeDefinition $code }
}

function Get-FullPath([string]$Path) {
    return $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)
}

function ConvertTo-Line($Object) { return (ConvertTo-Json -InputObject $Object -Compress -Depth 8) }

# Fakta database untuk manifest. Selalu dibaca dari snapshot, bukan dari DB asli.
function Get-DbFact([string]$Path) {
    $check = [AigesSqlite]::Query($Path, 'PRAGMA integrity_check')
    $integrity = (@($check | ForEach-Object { $_[0] }) -join '; ')
    $tables = [ordered]@{}
    $names = @([AigesSqlite]::Query($Path, "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite\_%' ESCAPE '\' ORDER BY name") | ForEach-Object { $_[0] })
    foreach ($n in $names) {
        $tables[$n] = [long]([AigesSqlite]::Query($Path, ('SELECT COUNT(*) FROM "{0}"' -f $n.Replace('"', '""')))[0][0])
    }
    $schema = 'unknown'
    if ($names -contains 'schema_migrations') {
        $v = [AigesSqlite]::Query($Path, 'SELECT MAX(version) FROM schema_migrations')[0][0]
        if ($v) { $schema = [string]$v }
    }
    return [ordered]@{ schema_version = $schema; integrity_check = $integrity; tables = $tables }
}

function Get-DbMarket([string]$Path, $Tables) {
    $queries = [ordered]@{
        intraday_bars = "SELECT symbol,timeframe,MIN(period_start),MAX(period_start),COUNT(*),provider_id||' '||price_basis FROM intraday_bars GROUP BY symbol,timeframe,provider_id,price_basis"
        daily_bars    = "SELECT symbol,'daily',MIN(trade_date),MAX(trade_date),COUNT(*),source_product FROM daily_bars GROUP BY symbol,source_product"
        index_bars    = "SELECT index_name,'daily',MIN(trade_date),MAX(trade_date),COUNT(*),source_product FROM index_bars GROUP BY index_name,source_product"
        tick_segments = "SELECT instrument,'tick',strftime('%Y-%m-%dT%H:%M:%SZ',MIN(min_ts_us)/1000000,'unixepoch'),strftime('%Y-%m-%dT%H:%M:%SZ',MAX(max_ts_us)/1000000,'unixepoch'),SUM(record_count),data_label FROM tick_segments GROUP BY instrument,data_label"
    }
    $list = New-Object System.Collections.ArrayList
    foreach ($t in $queries.Keys) {
        if (-not $Tables.Contains($t) -or $Tables[$t] -eq 0) { continue }
        try { $rows = [AigesSqlite]::Query($Path, $queries[$t]) }
        catch {
            # Skema lain dari yang dikenal: nyatakan tidak diketahui, jangan ditebak.
            [void]$list.Add([ordered]@{ table = $t; symbol = 'unknown'; timeframe = 'unknown'; start = 'unknown'; end = 'unknown'; records = 'unknown'; source = 'unknown' })
            continue
        }
        foreach ($r in $rows) {
            [void]$list.Add([ordered]@{ table = $t; symbol = $r[0]; timeframe = $r[1]; start = $r[2]; end = $r[3]; records = [long]$r[4]; source = $r[5] })
        }
    }
    return , $list.ToArray()
}

function Invoke-Pack {
    if (-not $Source -or -not $Out) { Stop-Pack 'pack butuh -Source dan -Out.' }
    $src = (Get-FullPath $Source).TrimEnd('\', '/')
    $outDir = (Get-FullPath $Out).TrimEnd('\', '/')
    if (-not [IO.Directory]::Exists($src)) { Stop-Pack "Folder sumber tidak ada: $src" }
    $sep = [IO.Path]::DirectorySeparatorChar
    if (($outDir + $sep).StartsWith($src + $sep, [StringComparison]::OrdinalIgnoreCase)) { Stop-Pack 'Folder -Out tidak boleh di dalam -Source.' }
    if (-not $Machine) { $Machine = [Environment]::MachineName }
    $Machine = ($Machine -replace '[^A-Za-z0-9-]', '-')
    if ($Machine.Length -gt 40) { $Machine = $Machine.Substring(0, 40) }
    $skip = @()
    if ($Exclude) { $skip = @($Exclude.Split(';') | ForEach-Object { $_.Trim().Replace('\', '/').Trim('/') } | Where-Object { $_ }) }

    $now = [DateTime]::UtcNow
    $id = '{0}-{1}' -f $Machine, $now.ToString('yyyyMMddTHHmmssZ')
    [void][IO.Directory]::CreateDirectory($outDir)
    $zipPath = Join-Path $outDir "aiges-data_$id.zip"
    if ([IO.File]::Exists($zipPath)) { Stop-Pack "Sudah ada: $zipPath" }

    # 1. Daftar file. Link, .git, nama terlarang, dan nama secret menghentikan semuanya.
    $bad = New-Object System.Collections.ArrayList
    $excluded = New-Object System.Collections.ArrayList
    $files = New-Object System.Collections.ArrayList
    $seen = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    $todo = New-Object System.Collections.Stack
    # Path relatif dibangun dari nama tiap tingkat. FullName tidak bisa dipotong: Windows bisa
    # mengembalikan nama panjang walau -Source ditulis dengan nama pendek 8.3 (RUNNER~1).
    $todo.Push('')
    while ($todo.Count -gt 0) {
        $prefix = $todo.Pop()
        foreach ($e in (New-Object IO.DirectoryInfo($src + $sep + $prefix.Replace('/', $sep))).GetFileSystemInfos()) {
            $rel = $prefix + $e.Name
            if ($rel -eq 'manifest.jsonl') { [void]$excluded.Add([ordered]@{ path = $rel; reason = 'identitas snapshot lama' }); continue }
            if ($skip -contains $rel) { [void]$excluded.Add([ordered]@{ path = $rel; reason = 'dikecualikan operator' }); continue }
            $why = [AigesFiles]::PathProblem($rel)
            if ($why) { [void]$bad.Add("path '$rel': $why") }
            elseif ([AigesFiles]::HasSecretName($rel)) { [void]$bad.Add("secret (nama file): $rel") }
            elseif (-not $seen.Add($rel)) { [void]$bad.Add("path ganda bila huruf besar/kecil diabaikan: $rel") }
            elseif (($e.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { [void]$bad.Add("link tidak dikemas: $rel") }
            elseif ($e.Name -eq '.git') { [void]$bad.Add("ini repo Git, bukan folder data: $rel") }
            elseif ($e -is [IO.DirectoryInfo]) { $todo.Push($rel + '/') }
            elseif ($e.Name -eq 'engine.lock' -or $e.Name -eq 'engine.stop') { [void]$excluded.Add([ordered]@{ path = $rel; reason = 'status engine lokal' }) }
            else { [void]$files.Add(@{ Rel = $rel; Full = $src + $sep + $rel.Replace('/', $sep) }) }
        }
    }
    if ($bad.Count) { Stop-Pack $bad.ToArray() }
    if ($files.Count -eq 0) { Stop-Pack 'Tidak ada file untuk dikemas.' }

    $tmp = Join-Path $outDir ('.partial-' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($tmp)
    try {
        # 2. Database dulu, supaya file ticks/ dan raw/ yang dirujuk DB pasti sudah ada saat disalin.
        $isDb = @{}
        $companion = '^(.+)-(wal|shm|journal)$'
        foreach ($f in $files) {
            if ($f.Rel -match $companion) { continue }   # -shm terkunci selama database dipakai
            $fs = New-Object IO.FileStream($f.Full, 'Open', 'Read', 'ReadWrite, Delete')
            try { $b = New-Object byte[] 16; $n = $fs.Read($b, 0, 16) } finally { $fs.Dispose() }
            if ($n -eq 16 -and [Text.Encoding]::ASCII.GetString($b) -eq "SQLite format 3`0") { $isDb[$f.Rel] = $true }
        }
        $plan = New-Object System.Collections.ArrayList
        foreach ($f in $files) {
            $rel = $f.Rel
            if ($rel -match $companion) {
                if (-not $isDb.ContainsKey($Matches[1])) { [void]$bad.Add("file pendamping SQLite tanpa database utama: $rel"); continue }
                [void]$excluded.Add([ordered]@{ path = $rel; reason = 'pendamping SQLite, isinya sudah ikut lewat online backup' }); continue
            }
            $item = @{ Rel = $rel; Full = $f.Full; Read = $f.Full; Db = $null; Market = $null; Scan = $null }
            if ($isDb.ContainsKey($rel)) {
                Write-Host "snapshot SQLite: $rel"
                $item.Read = Join-Path $tmp ('{0}.sqlite' -f $plan.Count)
                [AigesSqlite]::Backup($f.Full, $item.Read)
                $item.Db = Get-DbFact $item.Read
                if ($item.Db.integrity_check -ne 'ok') { [void]$bad.Add("integrity_check ${rel}: $($item.Db.integrity_check)") }
                $item.Market = Get-DbMarket $item.Read $item.Db.tables
            }
            [void]$plan.Add($item)
        }
        # 3. Pindai isi. Hanya nama aturan dan path yang dicetak, tidak pernah nilainya.
        foreach ($i in $plan) {
            $i.Scan = [AigesFiles]::Scan($i.Read)
            if ($i.Scan.Rules.Count) { [void]$bad.Add("secret (isi, aturan $($i.Scan.Rules -join ', ')): $($i.Rel)") }
        }
        if ($bad.Count) { Stop-Pack $bad.ToArray() }

        # 4. Tulis ZIP. Hash saat disalin harus sama dengan hash saat dipindai.
        $lines = New-Object System.Collections.ArrayList
        $part = Join-Path $tmp 'pack.zip'
        $zip = [IO.Compression.ZipFile]::Open($part, 'Create')
        $total = [long]0
        $opaque = 0
        try {
            foreach ($i in $plan) {
                $s = $zip.CreateEntry('files/' + $i.Rel, 'Fastest').Open()
                try { $h = [AigesFiles]::HashFileInto($i.Read, $s) } finally { $s.Dispose() }
                if ($h -ne $i.Scan.Sha256) { Stop-Pack "File berubah saat dikemas (hentikan engine dulu): $($i.Rel)" }
                $row = [ordered]@{ type = 'file'; path = $i.Rel; size = $i.Scan.Size; sha256 = $h; source_path = $i.Full; kind = 'file'; secret_scan = 'clean' }
                if ($i.Scan.Opaque) { $row.secret_scan = 'not-scannable-compressed'; $opaque++ }
                if ($i.Db) { $row.kind = 'sqlite'; $row.db = $i.Db; $row.market = $i.Market }
                else {
                    $m = [ordered]@{ symbol = 'unknown'; timeframe = 'unknown'; start = 'unknown'; end = 'unknown'; records = 'unknown' }
                    if ($i.Rel.EndsWith('.atks')) {
                        $row.kind = 'atks'
                        $a = [AigesFiles]::AtksRange($i.Read)
                        if ($a) { $m.timeframe = 'tick'; $m.start = $a[0]; $m.end = $a[1]; $m.records = [long]$a[2] }
                    }
                    $row.market = [object[]]@($m)
                }
                [void]$lines.Add((ConvertTo-Line $row))
                $total += $i.Scan.Size
            }
            $head = [ordered]@{
                type = 'snapshot'; format = $Format; snapshot_id = $id; role = 'copy-not-primary'
                created_utc = $now.ToString('yyyy-MM-ddTHH:mm:ssZ'); source_machine = $Machine; source_os = [Environment]::OSVersion.VersionString
                source_root = $src; sqlite_library = [AigesSqlite]::Version(); file_count = $plan.Count; total_bytes = $total; excluded = $excluded.ToArray()
            }
            $lines.Insert(0, (ConvertTo-Line $head))
            $s = $zip.CreateEntry('manifest.jsonl').Open()
            try { $b = $Utf8.GetBytes(($lines -join "`n") + "`n"); $s.Write($b, 0, $b.Length) } finally { $s.Dispose() }
        }
        finally { $zip.Dispose() }

        $z = Open-Verified $part
        $z.Zip.Dispose()
        $sum = [AigesFiles]::HashFileInto($part, $null)
        [IO.File]::Move($part, $zipPath)
        [IO.File]::WriteAllText("$zipPath.sha256", "$sum  $([IO.Path]::GetFileName($zipPath))`n", $Utf8)
    }
    finally { if ([IO.Directory]::Exists($tmp)) { [IO.Directory]::Delete($tmp, $true) } }

    foreach ($x in $excluded) { Write-Host "tidak dikemas: $($x.path) ($($x.reason))" }
    if ($opaque) { Write-Host "PERHATIAN: $opaque file terkompresi (mis. .atks, .bi5) tidak bisa dipindai isinya dari secret." }
    Write-Host "OK pack: $($plan.Count) file, $total byte"
    Write-Host "  $zipPath"
    Write-Host "  sha256 $sum"
}

# Memeriksa seluruh ZIP dan mengembalikannya dalam keadaan terbuka. Tidak menulis apa pun.
function Open-Verified([string]$Path) {
    if (-not [IO.File]::Exists($Path)) { Stop-Pack "Arsip tidak ada: $Path" }
    $bad = New-Object System.Collections.ArrayList
    $side = "$Path.sha256"
    if ([IO.File]::Exists($side)) {
        if ([IO.File]::ReadAllText($side).Split(' ')[0].Trim() -ne [AigesFiles]::HashFileInto($Path, $null)) { Stop-Pack 'SHA-256 arsip tidak sama dengan file .sha256.' }
    }
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    $ok = $false
    try {
        $entries = New-Object 'System.Collections.Generic.Dictionary[string,object]' ([StringComparer]::OrdinalIgnoreCase)
        $manifest = $null
        foreach ($e in $zip.Entries) {
            if ($e.FullName -ceq 'manifest.jsonl' -and -not $manifest) { $manifest = $e; continue }
            $why = 'di luar files/'
            if ($e.FullName.StartsWith('files/', [StringComparison]::Ordinal)) { $why = [AigesFiles]::PathProblem($e.FullName.Substring(6)) }
            if ($why) { [void]$bad.Add("entri arsip ditolak '$($e.FullName)': $why"); continue }
            $rel = $e.FullName.Substring(6)
            if ($entries.ContainsKey($rel)) { [void]$bad.Add("entri ganda: $rel"); continue }
            $entries.Add($rel, $e)
        }
        if (-not $manifest) { Stop-Pack 'manifest.jsonl tidak ada.' }
        if ($manifest.Length -gt 512MB) { Stop-Pack 'manifest.jsonl terlalu besar.' }
        $r = New-Object IO.StreamReader($manifest.Open(), $Utf8)
        try { $text = $r.ReadToEnd() } finally { $r.Dispose() }
        $rows = @($text.Split("`n") | Where-Object { $_.Trim() } | ForEach-Object { ConvertFrom-Json $_ })
        if ($rows.Count -lt 2 -or $rows[0].type -ne 'snapshot' -or $rows[0].format -ne $Format) { Stop-Pack 'Format manifest tidak dikenal.' }
        $head = $rows[0]
        if ($head.snapshot_id -cnotmatch '\A[A-Za-z0-9-]{1,40}-[0-9]{8}T[0-9]{6}Z\z') { Stop-Pack 'snapshot_id tidak sah.' }
        $files = @($rows[1..($rows.Count - 1)])
        if ($files.Count -ne $head.file_count) { [void]$bad.Add("manifest menyebut $($head.file_count) file, barisnya $($files.Count)") }
        $listed = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
        foreach ($f in $files) {
            $why = [AigesFiles]::PathProblem($f.path)
            if ($why) { [void]$bad.Add("path manifest ditolak '$($f.path)': $why"); continue }
            if (-not $listed.Add($f.path)) { [void]$bad.Add("path ganda di manifest: $($f.path)"); continue }
            if (-not $entries.ContainsKey($f.path)) { [void]$bad.Add("file hilang dari arsip: $($f.path)"); continue }
            $s = $entries[$f.path].Open()
            try { $h = [AigesFiles]::HashCopy($s, $null, [long]$f.size) } finally { $s.Dispose() }
            if ($h -cne $f.sha256) { [void]$bad.Add("checksum tidak cocok: $($f.path)") }
        }
        foreach ($k in $entries.Keys) { if (-not $listed.Contains($k)) { [void]$bad.Add("file tambahan di luar manifest: $k") } }
        if ($bad.Count) { Stop-Pack $bad.ToArray() }
        $ok = $true
        return @{ Zip = $zip; Entries = $entries; Head = $head; Files = $files; Text = $text }
    }
    finally { if (-not $ok) { $zip.Dispose() } }
}

function Invoke-Restore {
    if (-not $Archive -or -not $Dest) { Stop-Pack 'restore butuh -Archive dan -Dest.' }
    $v = Open-Verified (Get-FullPath $Archive)
    try {
        $root = Get-FullPath $Dest
        $id = $v.Head.snapshot_id
        $target = Join-Path $root $id
        if ([IO.Directory]::Exists($target) -or [IO.File]::Exists($target)) { Stop-Pack "Sudah ada, tidak ditimpa: $target" }
        $tmp = Join-Path $root ('.partial-' + [Guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($tmp)
        try {
            $dbs = New-Object System.Collections.ArrayList
            foreach ($f in $v.Files) {
                $rel = $f.path
                if ($f.kind -eq 'sqlite') {
                    # aiges.sqlite -> aiges.snapshot-<id>.sqlite: nama sendiri, tidak bisa tertukar dengan DB kerja.
                    $ext = [IO.Path]::GetExtension($rel)
                    $rel = $rel.Substring(0, $rel.Length - $ext.Length) + '.snapshot-' + $id + $ext
                    [void]$dbs.Add($rel)
                }
                $path = Join-Path $tmp $rel
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
                $w = New-Object IO.FileStream($path, [IO.FileMode]::CreateNew)
                try {
                    $s = $v.Entries[$f.path].Open()
                    try { $h = [AigesFiles]::HashCopy($s, $w, [long]$f.size) } finally { $s.Dispose() }
                }
                finally { $w.Dispose() }
                if ($h -cne $f.sha256) { Stop-Pack "checksum tidak cocok saat ditulis: $($f.path)" }
                if ($f.kind -eq 'sqlite') {
                    $fact = ConvertTo-Line (Get-DbFact $path)
                    if ($fact -cne (ConvertTo-Line $f.db)) { Stop-Pack "isi database tidak sama dengan manifest (skema, integrity_check, atau jumlah baris): $($f.path)" }
                    (New-Object IO.FileInfo($path)).IsReadOnly = $true
                }
            }
            $w = New-Object IO.FileStream((Join-Path $tmp 'manifest.jsonl'), [IO.FileMode]::CreateNew)
            try { $b = $Utf8.GetBytes($v.Text); $w.Write($b, 0, $b.Length) } finally { $w.Dispose() }
            [IO.Directory]::Move($tmp, $target)
        }
        finally {
            if ([IO.Directory]::Exists($tmp)) {
                foreach ($x in [IO.Directory]::GetFiles($tmp, '*', 'AllDirectories')) { [IO.File]::SetAttributes($x, 'Normal') }
                [IO.Directory]::Delete($tmp, $true)
            }
        }
    }
    finally { $v.Zip.Dispose() }
    Write-Host "OK restore: $($v.Files.Count) file dari $($v.Head.source_machine) -> $target"
    foreach ($d in $dbs) { Write-Host "  DB snapshot (hanya baca, bukan DB utama): $d" }
}

try {
    Import-Helper
    if ($Action -eq 'pack') { Invoke-Pack }
    elseif ($Action -eq 'restore') { Invoke-Restore }
    else {
        if (-not $Archive) { Stop-Pack 'verify butuh -Archive.' }
        $v = Open-Verified (Get-FullPath $Archive)
        $v.Zip.Dispose()
        Write-Host "OK verify: $($v.Files.Count) file, snapshot $($v.Head.snapshot_id) dari $($v.Head.source_machine)"
    }
    exit 0
}
catch {
    $e = $_.Exception
    while ($e.InnerException) { $e = $e.InnerException }
    foreach ($l in $e.Message.Trim().Split("`n")) { [Console]::Error.WriteLine("GAGAL: $l") }
    if ($env:AIGES_DEBUG) { [Console]::Error.WriteLine($_.ScriptStackTrace) }
    exit 1
}
