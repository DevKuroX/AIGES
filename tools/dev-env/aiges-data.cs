// Helper for aiges-data.ps1, compiled at run time by Add-Type.
// Windows PowerShell 5.1 ships a C# 5 compiler: keep this file C# 5 and ASCII only.
// __SQLITE__ is replaced by the caller: winsqlite3 (part of Windows 10+) or libsqlite3.so.0 (Ubuntu).
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

public static class AigesSqlite
{
    const string Lib = "__SQLITE__";
    const int Row = 100, Done = 101, Busy = 5, Locked = 6;

    [DllImport(Lib)] static extern int sqlite3_open_v2(byte[] file, out IntPtr db, int flags, IntPtr vfs);
    [DllImport(Lib)] static extern int sqlite3_close(IntPtr db);
    [DllImport(Lib)] static extern int sqlite3_busy_timeout(IntPtr db, int ms);
    [DllImport(Lib)] static extern IntPtr sqlite3_errmsg(IntPtr db);
    [DllImport(Lib)] static extern IntPtr sqlite3_libversion();
    [DllImport(Lib)] static extern int sqlite3_prepare_v2(IntPtr db, byte[] sql, int len, out IntPtr stmt, IntPtr tail);
    [DllImport(Lib)] static extern int sqlite3_step(IntPtr stmt);
    [DllImport(Lib)] static extern int sqlite3_finalize(IntPtr stmt);
    [DllImport(Lib)] static extern int sqlite3_column_count(IntPtr stmt);
    [DllImport(Lib)] static extern IntPtr sqlite3_column_text(IntPtr stmt, int col);
    [DllImport(Lib)] static extern int sqlite3_column_bytes(IntPtr stmt, int col);
    [DllImport(Lib)] static extern IntPtr sqlite3_backup_init(IntPtr dst, byte[] dstName, IntPtr src, byte[] srcName);
    [DllImport(Lib)] static extern int sqlite3_backup_step(IntPtr backup, int pages);
    [DllImport(Lib)] static extern int sqlite3_backup_finish(IntPtr backup);

    static byte[] Utf8(string s) { return Encoding.UTF8.GetBytes(s + "\0"); }

    static string Text(IntPtr p)
    {
        if (p == IntPtr.Zero) return null;
        int n = 0;
        while (Marshal.ReadByte(p, n) != 0) n++;
        byte[] b = new byte[n];
        Marshal.Copy(p, b, 0, n);
        return Encoding.UTF8.GetString(b);
    }

    public static string Version() { return Text(sqlite3_libversion()); }

    static IntPtr Open(string path, int flags)
    {
        IntPtr db;
        int rc = sqlite3_open_v2(Utf8(path), out db, flags, IntPtr.Zero);
        if (rc != 0)
        {
            string m = db == IntPtr.Zero ? "" : Text(sqlite3_errmsg(db));
            sqlite3_close(db);
            throw new IOException("sqlite open rc=" + rc + " " + m + ": " + path);
        }
        sqlite3_busy_timeout(db, 10000);
        return db;
    }

    static List<string[]> Run(IntPtr db, string sql)
    {
        IntPtr st;
        if (sqlite3_prepare_v2(db, Utf8(sql), -1, out st, IntPtr.Zero) != 0)
            throw new IOException("sqlite prepare: " + Text(sqlite3_errmsg(db)));
        try
        {
            List<string[]> rows = new List<string[]>();
            int rc;
            while ((rc = sqlite3_step(st)) == Row)
            {
                string[] r = new string[sqlite3_column_count(st)];
                for (int i = 0; i < r.Length; i++)
                {
                    IntPtr p = sqlite3_column_text(st, i);
                    if (p == IntPtr.Zero) continue;
                    byte[] b = new byte[sqlite3_column_bytes(st, i)];
                    Marshal.Copy(p, b, 0, b.Length);
                    r[i] = Encoding.UTF8.GetString(b);
                }
                rows.Add(r);
            }
            if (rc != Done) throw new IOException("sqlite step rc=" + rc + ": " + Text(sqlite3_errmsg(db)));
            return rows;
        }
        finally { sqlite3_finalize(st); }
    }

    // Read-only: never migrates and never checkpoints the database it reads.
    public static string[][] Query(string path, string sql)
    {
        IntPtr db = Open(path, 1);
        try { return Run(db, sql).ToArray(); }
        finally { sqlite3_close(db); }
    }

    // Online backup in one step, so the copy is one read transaction even while a writer is active.
    public static void Backup(string source, string target)
    {
        if (File.Exists(target)) throw new IOException("snapshot target exists: " + target);
        IntPtr src = Open(source, 1);
        try
        {
            IntPtr dst = Open(target, 2 | 4);
            try
            {
                IntPtr b = sqlite3_backup_init(dst, Utf8("main"), src, Utf8("main"));
                if (b == IntPtr.Zero) throw new IOException("sqlite backup init: " + Text(sqlite3_errmsg(dst)));
                int rc = 0;
                for (int i = 0; i < 30; i++)
                {
                    rc = sqlite3_backup_step(b, -1);
                    if (rc != Busy && rc != Locked) break;
                    Thread.Sleep(500);
                }
                int fin = sqlite3_backup_finish(b);
                if (rc != Done || fin != 0) throw new IOException("sqlite backup rc=" + rc + "/" + fin + ": " + source);
                // Self-contained single file: no -wal/-shm needed to read the snapshot.
                if (Run(dst, "PRAGMA journal_mode=DELETE")[0][0] != "delete")
                    throw new IOException("snapshot journal_mode is not delete");
            }
            finally { sqlite3_close(dst); }
        }
        finally { sqlite3_close(src); }
    }
}

public class AigesScan
{
    public long Size;
    public string Sha256;
    public bool IsSqlite;
    public bool Opaque;                 // compressed data this scanner cannot read
    public List<string> Rules = new List<string>();
}

public static class AigesFiles
{
    static readonly Encoding Latin1 = Encoding.GetEncoding(28591);

    static Regex Rx(string p) { return new Regex(p, RegexOptions.Compiled | RegexOptions.CultureInvariant); }

    // Same families as `aiges-audit secret-scan` (apps/worker/src/bin/aiges-audit), plus cloud/AI keys.
    static readonly KeyValuePair<string, Regex>[] Content = new KeyValuePair<string, Regex>[] {
        new KeyValuePair<string, Regex>("pem_private_key", Rx("-----BEGIN [A-Z0-9 ]{0,40}PRIVATE" + " KEY-----")),
        new KeyValuePair<string, Regex>("exness_api_key_token", Rx("exnsk-[A-Za-z0-9_-]{12}")),
        new KeyValuePair<string, Regex>("aws_access_key", Rx("(?<![A-Za-z0-9])(AKIA|ASIA)[0-9A-Z]{16}(?![A-Za-z0-9])")),
        new KeyValuePair<string, Regex>("github_token", Rx("(gh[pousr]_[A-Za-z0-9]{30}|github_pat_[A-Za-z0-9_]{30})")),
        new KeyValuePair<string, Regex>("google_key", Rx("(AIza[0-9A-Za-z_-]{35}|GOCSPX-[0-9A-Za-z_-]{20}|ya29\\.[0-9A-Za-z_-]{20})")),
        new KeyValuePair<string, Regex>("ai_provider_key", Rx("(?<![A-Za-z0-9])sk-(ant|proj)-[A-Za-z0-9_-]{16}")),
        new KeyValuePair<string, Regex>("jwt", Rx("eyJ[A-Za-z0-9_-]{10,2000}\\.eyJ[A-Za-z0-9_-]{10,2000}\\.[A-Za-z0-9_-]{10}")),
    };
    // Not used on SQLite bytes: two adjacent SHA-256 columns look the same as a 128-hex key.
    static readonly Regex Hex128 = Rx("(?<![0-9A-Za-z])[0-9a-fA-F]{128}(?![0-9A-Za-z])");
    static readonly Regex Assignment = new Regex(
        "(api[_-]?key|api[_-]?secret|secret[_-]?key|private[_-]?key|client[_-]?secret|access[_-]?token|refresh[_-]?token"
        + "|exn_pub_key|passwd|password|passphrase)[\"'\\\\]{0,3}[ \\t]{0,3}[:=][ \\t]{0,3}[\"'\\\\]{0,3}([^\\s\"'\\\\,;]{8,200})",
        RegexOptions.Compiled | RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);
    static readonly Regex Placeholder = new Regex("redacted|placeholder|example|changeme|your_|\\*\\*\\*|^https?://|^[$<{]",
        RegexOptions.Compiled | RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);

    static readonly Regex SecretName = new Regex(
        "^(\\.env(\\..*)?|.*\\.env|.*\\.(pem|key|p12|pfx|keystore|jks|ppk|kdbx|secrets?|token)|id_(rsa|dsa|ecdsa|ed25519)(\\..*)?"
        + "|(credentials?|secrets?)(\\.(json|ya?ml|toml|ini|txt))?|token.*|.*(access-token|refresh-token|api[-_]?key).*"
        + "|\\.(npmrc|netrc|pgpass|pypirc|git-credentials)|_netrc|\\.ssh|\\.aws|\\.gnupg)$",
        RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);
    static readonly Regex Device = new Regex("^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\\..*)?$",
        RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);

    // Null when `rel` is a plain relative path that is valid on both Windows and Linux.
    public static string PathProblem(string rel)
    {
        if (string.IsNullOrEmpty(rel) || rel.Length > 1000) return "kosong atau terlalu panjang";
        foreach (char c in rel)
            if (c < 32 || "\\:*?\"<>|".IndexOf(c) >= 0) return "karakter terlarang";
        foreach (string s in rel.Split('/'))
        {
            if (s.Length == 0 || s == "." || s == "..") return "path keluar folder atau segmen kosong";
            if (s.EndsWith(".") || s.EndsWith(" ") || Device.IsMatch(s)) return "nama tidak sah di Windows";
        }
        return null;
    }

    public static bool HasSecretName(string rel)
    {
        foreach (string s in rel.Split('/')) if (SecretName.IsMatch(s)) return true;
        return false;
    }

    static void Hit(AigesScan r, string rule) { if (!r.Rules.Contains(rule)) r.Rules.Add(rule); }

    static void ScanText(string t, AigesScan r)
    {
        foreach (KeyValuePair<string, Regex> k in Content) if (k.Value.IsMatch(t)) Hit(r, k.Key);
        if (!r.IsSqlite && Hex128.IsMatch(t)) Hit(r, "ed25519_hex_128_key");
        for (Match m = Assignment.Match(t); m.Success; m = m.NextMatch())
            if (!Placeholder.IsMatch(m.Groups[2].Value)) { Hit(r, "credential_assignment"); break; }
    }

    static bool Starts(byte[] b, int n, params byte[] magic)
    {
        if (n < magic.Length) return false;
        for (int i = 0; i < magic.Length; i++) if (b[i] != magic[i]) return false;
        return true;
    }

    // Reads the stream once: size, SHA-256 (when asked) and content rules. Returns the first bytes.
    static byte[] ScanStream(Stream s, AigesScan r, SHA256 sha)
    {
        const int Chunk = 1 << 20, Keep = 8192;
        byte[] buf = new byte[Keep + Chunk];
        byte[] head = new byte[0];
        int kept = 0, n;
        bool first = true;
        while ((n = s.Read(buf, kept, Chunk)) > 0)
        {
            if (sha != null) { sha.TransformBlock(buf, kept, n, null, 0); r.Size += n; }
            if (first)
            {
                first = false;
                head = new byte[Math.Min(n, 16)];
                Array.Copy(buf, 0, head, 0, head.Length);
                if (sha != null) r.IsSqlite = Latin1.GetString(head) == "SQLite format 3\0";
            }
            int len = kept + n;
            string t = Latin1.GetString(buf, 0, len);
            ScanText(t, r);
            if (t.IndexOf('\0') >= 0) ScanText(t.Replace("\0", ""), r);   // UTF-16 text (PowerShell 5.1 `>`)
            kept = Math.Min(Keep, len);
            Buffer.BlockCopy(buf, len - kept, buf, 0, kept);
        }
        return head;
    }

    static bool IsPacked(byte[] h)
    {
        int n = h.Length;
        return Starts(h, n, 0x1f, 0x8b) || Starts(h, n, 0x50, 0x4b, 3, 4) || Starts(h, n, 0xfd, 0x37, 0x7a, 0x58)
            || Starts(h, n, 0x37, 0x7a, 0xbc, 0xaf) || Starts(h, n, 0x28, 0xb5, 0x2f, 0xfd) || Starts(h, n, 0x42, 0x5a, 0x68)
            || Starts(h, n, 0x52, 0x61, 0x72, 0x21) || Starts(h, n, 0x5d, 0, 0)
            || Starts(h, n, 0x41, 0x54, 0x4b, 0x53) || Starts(h, n, 0x41, 0x54, 0x4b, 0x32);
    }

    static FileStream OpenShared(string path)
    {
        return new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, 1 << 16);
    }

    public static AigesScan Scan(string path)
    {
        AigesScan r = new AigesScan();
        byte[] head;
        using (SHA256 sha = SHA256.Create())
        using (FileStream f = OpenShared(path))
        {
            head = ScanStream(f, r, sha);
            sha.TransformFinalBlock(new byte[0], 0, 0);
            r.Sha256 = Hex(sha.Hash);
        }
        if (!IsPacked(head)) return r;
        try
        {
            if (head[0] == 0x1f)
            {
                using (FileStream f = OpenShared(path))
                using (GZipStream g = new GZipStream(f, CompressionMode.Decompress))
                    r.Opaque = IsPacked(ScanStream(g, r, null));
            }
            else if (head[0] == 0x50)
            {
                using (FileStream f = OpenShared(path))
                using (ZipArchive z = new ZipArchive(f, ZipArchiveMode.Read))
                    foreach (ZipArchiveEntry e in z.Entries)
                    {
                        if (HasSecretName(e.FullName.TrimEnd('/'))) Hit(r, "secret_file_name_in_zip");
                        using (Stream s = e.Open()) if (IsPacked(ScanStream(s, r, null))) r.Opaque = true;
                    }
            }
            else r.Opaque = true;
        }
        catch (InvalidDataException) { r.Opaque = true; }
        return r;
    }

    static string Hex(byte[] b) { return BitConverter.ToString(b).Replace("-", "").ToLowerInvariant(); }

    // Hashes (and optionally copies) a stream; stops as soon as it grows past `max` bytes.
    public static string HashCopy(Stream s, Stream copy, long max)
    {
        using (SHA256 sha = SHA256.Create())
        {
            byte[] buf = new byte[1 << 20];
            long total = 0;
            int n;
            while ((n = s.Read(buf, 0, buf.Length)) > 0)
            {
                total += n;
                if (total > max) return "lebih-besar-dari-manifest";
                sha.TransformBlock(buf, 0, n, null, 0);
                if (copy != null) copy.Write(buf, 0, n);
            }
            sha.TransformFinalBlock(new byte[0], 0, 0);
            return Hex(sha.Hash);
        }
    }

    public static string HashFileInto(string path, Stream copy)
    {
        using (FileStream f = OpenShared(path)) return HashCopy(f, copy, long.MaxValue);
    }

    static string Micros(long us)
    {
        return new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc).AddTicks(us * 10)
            .ToString("yyyy-MM-ddTHH:mm:ss.ffffffZ", System.Globalization.CultureInfo.InvariantCulture);
    }

    // {start, end, records} from the .atks frame headers (crates/storage/src/tick_segments.rs), or null
    // when the frames do not line up. Headers only: payload checksums stay the engine's job.
    public static string[] AtksRange(string path)
    {
        long min = long.MaxValue, max = long.MinValue, records = 0;
        using (FileStream f = OpenShared(path))
        {
            byte[] h = new byte[68];
            while (f.Position < f.Length)
            {
                int got = 0, n;
                while (got < 68 && (n = f.Read(h, got, 68 - got)) > 0) got += n;
                if (got < 68 || h[0] != 'A' || h[1] != 'T' || h[2] != 'K' || (h[3] != 'S' && h[3] != '2')) return null;
                records += BitConverter.ToUInt32(h, 12);
                min = Math.Min(min, BitConverter.ToInt64(h, 16));
                max = Math.Max(max, BitConverter.ToInt64(h, 24));
                long next = f.Position + BitConverter.ToUInt32(h, 32);
                if (next > f.Length) return null;
                f.Position = next;
            }
        }
        if (records == 0) return null;
        return new string[] { Micros(min), Micros(max), records.ToString(System.Globalization.CultureInfo.InvariantCulture) };
    }
}
