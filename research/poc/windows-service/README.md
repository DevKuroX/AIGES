# PoC-02 — Engine berjalan sebagai Windows Service

| Atribut | Nilai |
|---|---|
| PoC | PoC-02 ([`docs/roadmap/ROADMAP.md`](../../../docs/roadmap/ROADMAP.md) Bab 6), task `T0-18` |
| Pertanyaan | Apakah engine dapat di-build dan berjalan sebagai Windows Service? |
| Requirement terkait | `FR-PLAT-01`, `FR-PLAT-03`, `NFR-04`; ARCHITECTURE Bab 5.1 |
| Status | **Sebagian — implementasi dan pengujian build/test selesai; langkah PoC a–e (instalasi service, uji crash, restart OS tanpa login, stop bersih, uninstall) belum dijalankan karena sesi ini non-admin dan restart OS dijalankan bersama owner** |
| Tanggal | 20 Desember 2026 |

## Lingkungan eksekusi

| Komponen | Nilai |
|---|---|
| OS | Microsoft Windows 10 Pro, versi 10.0.19045, build 19045, x86_64 |
| Toolchain | `stable-x86_64-pc-windows-msvc`, `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1` |
| Elevasi sesi agen | `IsAdmin=False` (bukan Administrator) |
| Binary release | `target/release/aiges-worker.exe` (6.109.696 byte; build release `--locked` dari bersih 5m 00s, incremental terakhir 41,75 dtk) |
| Dependency baru | `windows-service = "0.8"` (0.8.1), hanya `[target.'cfg(windows)'.dependencies]` di `apps/worker` |

## Implementasi (T0-18)

- `service-run`: dijalankan SCM; memakai `run_daemon` yang sudah ada dengan data dir tetap, default `C:\ProgramData\AIGES\engine`. Status dilaporkan berurutan `StartPending → Running → StopPending → Stopped`.
- Kontrol SCM `Stop`/`Shutdown` meminta stop bersih lewat mekanisme stop yang sudah ada (file `engine.stop` di data dir, dikonsumsi loop daemon). `Interrogate` melaporkan status; kontrol lain `NotImplemented`.
- Lock instance tetap memakai `File::try_lock` OS (`engine.lock`); dilepas otomatis saat proses mati sehingga crash tidak menyisakan lock yang menghalangi start ulang.
- Log service ditulis append ke `<data_dir>\engine.log` dengan timestamp UTC (`2026-12-20T01:02:03.000Z [INFO] ...`), karena service tidak punya console.
- `service-install` (butuh admin): data dir wajib berada di direktori khusus bernama `AIGES` (default `C:\ProgramData\AIGES\engine`; layout lain ditolak agar ACL folder sistem tidak pernah diubah). ACL `C:\ProgramData\AIGES` diganti tanpa warisan dari `C:\ProgramData` (warisan bawaan memberi `BUILTIN\Users` hak menambah file/folder): hanya SYSTEM dan Administrators (Full), LocalService RX, dan LocalService Modify khusus pada data dir; lalu ACL diverifikasi lewat SID (tidak bergantung bahasa Windows) dan instalasi ditolak bila Users/Everyone/Authenticated Users/Interactive masih punya akses. Binary disalin ke `%ProgramFiles%\AIGES\bin\aiges-worker.exe` (bawaan hanya admin yang dapat menulis, sehingga user biasa tidak dapat menaruh DLL di samping exe service) dan diverifikasi tidak dapat ditulis principal luas; mendaftarkan service `AIGESEngine` start type otomatis, akun `NT AUTHORITY\LocalService` (tanpa fallback LocalSystem), lalu memverifikasi hasil konfigurasi; gagal verifikasi → rollback dan lapor error. Recovery action: restart otomatis 5 dtk / 30 dtk / 60 dtk, reset 24 jam, aktif juga untuk non-crash failure.
- `service-uninstall` (butuh admin): stop bersih bila berjalan lalu hapus service; data dir dan database tidak dihapus.
- `submit-job` / `job-status`: entry point operator sementara (sampai Engine API `FR-PLAT-02`) untuk mengantrekan job ke DB service dan memeriksa job/report.
- Kode khusus Windows berada di belakang `cfg(windows)` (`apps/worker/src/service_windows.rs`); logika tidak bergantung SCM ada di `apps/worker/src/service.rs` (pemetaan kontrol, state machine lifecycle, path data dir, format log) dan diuji lintas platform.

## Bukti yang sudah diverifikasi (20 Desember 2026)

| Pemeriksaan | Hasil |
|---|---|
| `cargo build --workspace --locked` | Lulus |
| `cargo test --workspace --locked` | 162 test lulus, 0 gagal (161 dijalankan; 1 test E2E BEI self-skip tanpa sampel) |
| `AIGES_BEI_SAMPLES_DIR=data/bei-samples cargo test --workspace --locked` | 162 test lulus, 0 gagal (CI Windows setelah revisi ACL) |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Bersih |
| `rustfmt --check` file diubah | Bersih |
| `cargo build --release -p aiges-worker --locked` (msvc) | Lulus; `target/release/aiges-worker.exe` 6.109.696 byte |
| `aiges-worker.exe service-run --data-dir target/tmp-service-run-test` dari console | Gagal tertutup (exit 1): `service-run must be started by the Windows Service Control Manager ...`; tidak membuat data dir, lock, atau log |
| Unit test lintas platform (`service.rs`) | 8 lulus (setelah revisi ACL 20 Des): path data dir default/override, bin dir di Program Files, penolakan layout data dir tanpa direktori `AIGES`, deteksi hak tulis (nama dan mask generik), penolakan principal luas, pemetaan Stop/Shutdown→clean stop, urutan lifecycle, format log UTC + append |
| Unit test Windows (`service_windows.rs`) | 4 lulus: pemetaan `ServiceControl`, status per fase, recovery actions restart, akun LocalService (bukan LocalSystem) |
| Integrasi `t0_18_service.rs` | 3 lulus: `submit-job` ke daemon berjalan diproses dan report tercatat via `job-status`; payload tidak sesuai kontrak ditolak; `service-run` di luar SCM gagal tertutup |
| Digest BEI | pipeline `7b708dc0a69064a31958c622b4863afb1db7c5f74654302d0c7c6336e4f261ba`, SQLite `60762d53a85e7a57a73804a612bc3d764a387973affcb65da4524a94be0bc0dd` (identik) |
| Digest sintetis | pipeline `2fb5d6aa055b09335d99169dc44b4b52d73ec2526969d5fa58b3637c0f53bdcc`, SQLite `9f65f8630889037403f9a57b9881cda7b37d2fcf2da90b72633178db13bfb103`, golden replay `bf9aba8bfca01eee1eae8e1c85131eff9dadc55e0204d3a63f28cf72316a590f` (identik) |

## Langkah PoC untuk owner (butuh PowerShell Administrator dan restart OS)

Jalankan langkah berikut di PC target, di PowerShell **Run as Administrator**. Simpan bukti di `C:\ProgramData\AIGES\poc02-evidence`.

### a. Build release msvc, install service, start

```powershell
# (boleh di shell biasa)
cd C:\Users\devkurox\workspace\AIGES
rustup show                      # pastikan stable-x86_64-pc-windows-msvc aktif
cargo build --release -p aiges-worker --locked

# PowerShell Administrator
$ev = "C:\ProgramData\AIGES\poc02-evidence"
New-Item -ItemType Directory -Force -Path $ev | Out-Null
cd C:\Users\devkurox\workspace\AIGES
.\target\release\aiges-worker.exe service-install | Tee-Object "$ev\service-install.json"

sc.exe qc AIGESEngine | Out-File "$ev\sc-qc.txt" -Encoding utf8
sc.exe qfailure AIGESEngine | Out-File "$ev\sc-qfailure.txt" -Encoding utf8
Start-Service -Name AIGESEngine
Get-Service -Name AIGESEngine | Format-List Name, Status, StartType | Tee-Object "$ev\service-status-a.txt"
Get-Content C:\ProgramData\AIGES\engine\engine.log -Tail 20

# Bukti ACL (SID, tidak bergantung bahasa Windows)
foreach ($d in 'C:\ProgramData\AIGES','C:\ProgramData\AIGES\engine',"$env:ProgramFiles\AIGES\bin") {
    "== $d"
    (Get-Acl -LiteralPath $d).Access | ForEach-Object {
        $r = $_
        $sid = try { $r.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value } catch { $r.IdentityReference.Value }
        "$sid | $($r.IdentityReference) | $($r.AccessControlType) | $($r.FileSystemRights)"
    }
} | Tee-Object "$ev\acl.txt"
```

Bukti yang diharapkan:
- `acl.txt`: pada `C:\ProgramData\AIGES` dan `...\engine` hanya `S-1-5-18` (SYSTEM), `S-1-5-32-544` (Administrators), dan `S-1-5-19` (LocalService; Modify hanya di `engine`); **tidak ada** `S-1-5-32-545` (Users), `S-1-1-0`, `S-1-5-11`, `S-1-5-4`. Pada bin dir, Users boleh ada tetapi hanya baca/eksekusi.
- Output `service-install`: `installed: true`, `account: "NT AUTHORITY\\LocalService"`, `start_type: "AUTO_START"`, `recovery_actions` berisi 3 restart (5/30/60 dtk), `installed_executable: C:\Program Files\AIGES\bin\aiges-worker.exe`.
- `sc.exe qc AIGESEngine`: `START_TYPE : 2 AUTO_START`, `SERVICE_START_NAME : NT AUTHORITY\LocalService`.
- `sc.exe qfailure AIGESEngine`: `RESTART` dengan delay 5000/30000/60000 ms.
- `Get-Service`: `Status : Running`.
- `engine.log`: baris ber-timestamp UTC `service AIGESEngine starting ...`, `service running; engine daemon loop starting`, `engine daemon starting ...`, `instance lock acquired ...`.
- Jika `service-install` gagal: catat pesan error-nya. Skrip tidak pernah beralih ke LocalSystem.

### b. Submit satu job ke DB service dan pastikan diproses

```powershell
# Salin sampel BEI ke data dir agar dapat dibaca akun LocalService (warisan ACL dari service-install)
Copy-Item -Recurse -Force C:\Users\devkurox\workspace\AIGES\data\bei-samples C:\ProgramData\AIGES\engine\bei-samples

# submit-job/job-status ditulis ke DB service: jalankan di PowerShell Administrator
# (data dir tidak lagi dapat ditulis user biasa).
$worker = "$env:ProgramFiles\AIGES\bin\aiges-worker.exe"
$db = "C:\ProgramData\AIGES\engine\aiges.sqlite"
$paramsFile = "$ev\poc02-verify-params.json"
'{"dir":"C:\\ProgramData\\AIGES\\engine\\bei-samples"}' | Set-Content -Path $paramsFile -Encoding utf8
& $worker submit-job --db $db --job-type verify_reproducibility --params-file $paramsFile `
    --input-ref "dir:C:\ProgramData\AIGES\engine\bei-samples" `
    --idempotency-key "poc02-verify-1" --timeout-seconds 600 | Tee-Object "$ev\submit-job.json"
```

Ambil `job_id` dari output, lalu tunggu ±20–60 detik dan periksa (ulangi bila masih `RUNNING`/`QUEUED`):

```powershell
& $worker job-status --db $db --job-id "<JOB_ID>" | Tee-Object "$ev\job-status.json"
Get-Content C:\ProgramData\AIGES\engine\engine.log -Tail 20
```

Bukti yang diharapkan: `job.status: "SUCCEEDED"`, `attempt_count: 1`, `report_count: 1`, `reports[0].job_id` sama, `payload_hash_sha256` 64 hex, `reason` dan `source_refs` tidak kosong; `engine.log` mencatat `job ... claimed (type=verify_reproducibility, attempt=1/1)` dan `job ... finished: Recorded`.
Jika job gagal karena akses sampel: `icacls C:\ProgramData\AIGES\engine\bei-samples /grant "*S-1-5-19:(OI)(CI)RX" /T /C`, lalu submit ulang dengan `--idempotency-key "poc02-verify-2"`.

### c. Uji crash (`taskkill /F`)

```powershell
$proc = Get-Process -Name aiges-worker | Sort-Object StartTime | Select-Object -First 1
"PID=$($proc.Id) StartTime=$($proc.StartTime.ToString('o'))" | Tee-Object "$ev\crash-before.txt"
taskkill /F /PID $proc.Id
Start-Sleep -Seconds 15
Get-Service -Name AIGESEngine | Format-List Name, Status | Tee-Object "$ev\crash-after-service.txt"
Get-Process -Name aiges-worker | Select-Object Id, StartTime, @{n='StartTimeUtc';e={$_.StartTime.ToUniversalTime().ToString('o')}} |
    Format-List | Tee-Object "$ev\crash-after-process.txt"
Get-Content C:\ProgramData\AIGES\engine\engine.log -Tail 25
Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Service Control Manager'} |
    Where-Object { $_.Message -match 'AIGESEngine' } |
    Select-Object -First 12 TimeCreated, Id, LevelDisplayName, Message |
    Format-List | Out-File "$ev\scm-crash.txt" -Encoding utf8
```

Bukti yang diharapkan: dalam ±5–15 detik SCM menyalakan ulang service (`Status : Running`, PID/StartTime baru), `engine.log` mencatat start baru dan `instance lock acquired` tanpa perlu menghapus `engine.lock`, Event Log System mencatat penghentian tak terduga (7031/7034) lalu running kembali (7036).

### d. Restart OS tanpa login beberapa menit (kriteria lulus PoC-02)

```powershell
(Get-Date).ToString('o')
(Get-Date).ToUniversalTime().ToString('o')
Restart-Computer -Force
```

**Jangan login selama minimal 3–5 menit** setelah PC selesai boot. Setelah login, segera jalankan:

```powershell
$ev = "C:\ProgramData\AIGES\poc02-evidence"
$os = Get-CimInstance Win32_OperatingSystem
"LastBootUpTime(local)=$($os.LastBootUpTime.ToString('o'))" | Tee-Object "$ev\after-restart.txt"
"Now(local)=$((Get-Date).ToString('o')) UTC=$((Get-Date).ToUniversalTime().ToString('o'))" | Add-Content "$ev\after-restart.txt"
Get-Service -Name AIGESEngine | Format-List Name, Status, StartType | Out-File "$ev\after-restart.txt" -Append -Encoding utf8
Get-Process -Name aiges-worker |
    Select-Object Id, StartTime, @{n='StartTimeUtc';e={$_.StartTime.ToUniversalTime().ToString('o')}} |
    Format-List | Out-File "$ev\after-restart.txt" -Append -Encoding utf8
query user | Out-File "$ev\after-restart.txt" -Append -Encoding utf8
Get-Content C:\ProgramData\AIGES\engine\engine.log -Tail 40 | Out-File "$ev\engine-after-restart.log" -Encoding utf8
Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Service Control Manager'; StartTime=$os.LastBootUpTime.AddMinutes(-1)} |
    Where-Object { $_.Message -match 'AIGESEngine' } |
    Select-Object TimeCreated, Id, Message |
    Format-List | Out-File "$ev\scm-boot.txt" -Encoding utf8
```

Isi tabel perbandingan waktu (semua waktu dibandingkan dalam UTC; WIB = UTC+7):

| Bukti | Waktu UTC | Waktu lokal (WIB) | Sumber |
|---|---|---|---|
| Engine start (baris pertama `engine.log` setelah boot) | | | `engine-after-restart.log` |
| SCM event 7036 AIGESEngine running | | | `scm-boot.txt` (`TimeCreated`) |
| Proses `aiges-worker` StartTime | | | `after-restart.txt` (`StartTimeUtc`) |
| Logon user | | | `query user` (`LOGON TIME`) |

Kriteria lulus: `Get-Service` = `Running`; waktu engine start (log/SCM/proses) **lebih awal** dari waktu logon user; service sudah berjalan sebelum login.

### e. Stop bersih dan uninstall

```powershell
Stop-Service -Name AIGESEngine
Get-Service -Name AIGESEngine | Format-List Name, Status | Tee-Object "$ev\stop-service.txt"
Get-Content C:\ProgramData\AIGES\engine\engine.log -Tail 15
Get-ChildItem C:\ProgramData\AIGES\engine\engine.stop -ErrorAction SilentlyContinue   # harus tidak ada setelah stop bersih

& "$env:ProgramFiles\AIGES\bin\aiges-worker.exe" service-uninstall | Tee-Object "$ev\service-uninstall.json"
sc.exe query AIGESEngine    # diharapkan gagal: service tidak terpasang (1060)
Get-ChildItem C:\ProgramData\AIGES\engine | Select-Object Name, Length | Out-File "$ev\data-dir-after-uninstall.txt" -Encoding utf8
```

Bukti yang diharapkan: log mencatat `SCM stop/shutdown received; requested clean daemon stop via '...engine.stop'`, `clean stop requested; daemon loop exiting`, `engine daemon stopped; instance lock released`, `engine daemon stopped cleanly`, `service stopped`; `Status : Stopped`; `engine.stop` terhapus; `service-uninstall` mengembalikan `uninstalled: true`; data dir dan database tetap ada.

## Hasil eksekusi langkah a–e

**Belum dijalankan.** Sesi agen berjalan non-admin (`IsAdmin=False`), sehingga `service-install`, `Start-Service`, `taskkill` terhadap service, restart OS, dan `service-uninstall` belum dijalankan. Status PoC-02 tetap **Sebagian** sampai owner menjalankan langkah a–e dan mengisi tabel waktu langkah d di atas.

## Risiko dan keterbatasan

- Stop bersih bersifat kooperatif: bila `Stop-Service` dikirim saat job panjang sedang dieksekusi, loop daemon baru membaca `engine.stop` setelah job selesai (checkpoint job tidak memeriksa stop file). SCM memberi `wait_hint` 30 detik; job yang lebih lama dapat memicu timeout SCM/recovery action.
- `service-install` menyalin binary ke `%ProgramFiles%\AIGES\bin\aiges-worker.exe`; memperbarui binary saat service berjalan harus `service-uninstall` dulu karena file exe terkunci.
- Data dir hanya dapat ditulis SYSTEM, Administrators, dan LocalService; `submit-job`/`job-status` harus dijalankan dari PowerShell Administrator. Akun LocalService hanya diberi hak pada data dir (`engine`) dan bin dir. Job yang merujuk config/data di luar data dir harus memakai path yang dapat dibaca LocalService (mis. disalin ke data dir) atau diberi ACL manual.
- `service-install`/`service-uninstall` memakai `icacls` untuk ACL LocalService; kegagalan ACL menghentikan instalasi (tanpa fallback LocalSystem).
- `submit-job` adalah entry point operator sementara sampai Engine API (`FR-PLAT-02`); ia menulis satu baris job ke SQLite WAL di sela writer daemon (busy timeout 5 dtk).
- Belum ada Engine API, Tauri, maupun Windows Service untuk Linux (systemd) di luar scope T0-18.
