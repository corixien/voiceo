package dev.voiceo.app

import android.content.Context
import android.util.Log
import android.system.Os
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream

/**
 * Voiceo's own small Linux, for Claude Code (the cleanup). Alpine Linux in the app's storage, run through proot.
 * The same approach as Buddy's built-in Linux, reduced to what cleanup needs: Node.js and Claude Code.
 * proot and its loader are native libraries of the APK (lib*.so): Android only executes files from there.
 */
object Linux {
    private const val ALPINE_URL =
        "https://dl-cdn.alpinelinux.org/alpine/v3.24/releases/aarch64/alpine-minirootfs-3.24.2-aarch64.tar.gz"
    private const val ALPINE_SHA256 = "9bf70a7f18ea44094cbb5f70c58f9af129c8214745743db0e68e5502cc2ce773"
    private const val UNPACKED_MARK = "etc/alpine-release"
    private const val CLAUDE_MARK = "root/.voiceo/claude-ready"
    private const val TOKEN_FILE = "root/.voiceo/token"
    const val SYSTEM_FILE = "root/.voiceo/system.txt"

    /** What the install is doing right now, for the settings screen (empty when idle). */
    @Volatile var busyText = ""
    @Volatile var lastError = ""

    fun root(ctx: Context) = File(ctx.filesDir, "linux/alpine")
    fun unpacked(ctx: Context) = File(root(ctx), UNPACKED_MARK).exists()
    fun claudeInstalled(ctx: Context) = File(root(ctx), CLAUDE_MARK).exists()
    fun file(ctx: Context, rel: String) = File(root(ctx), rel)

    /** Downloads Alpine, unpacks it, installs Node.js and Claude Code. Blocking: call it off the main thread. */
    @Synchronized
    fun install(ctx: Context) {
        lastError = ""
        try {
            if (!unpacked(ctx)) unpack(ctx)
            busyText = "Node.js wird installiert …"
            Log.i("Voiceo", "Linux: unpacked, installing Node.js")
            val apk = run(ctx, "apk update >/dev/null 2>&1; apk add --no-cache nodejs npm 2>&1", 900)
            if (apk.first != 0) throw IOException("apk: ${apk.second.takeLast(400)}")
            busyText = "Claude Code wird installiert …"
            val npm = run(ctx, "npm install -g @anthropic-ai/claude-code 2>&1 && claude --version 2>&1", 900)
            if (npm.first != 0) throw IOException("npm: ${npm.second.takeLast(400)}")
            File(root(ctx), CLAUDE_MARK).apply { parentFile?.mkdirs(); writeText(npm.second.trim()) }
        } catch (e: Exception) {
            Log.e("Voiceo", "Linux install failed", e)
            lastError = e.message ?: e.javaClass.simpleName
            throw e
        } finally {
            busyText = ""
        }
    }

    private fun unpack(ctx: Context) {
        val tgz = File(ctx.cacheDir, "alpine.tar.gz")
        busyText = "Linux wird geladen …"
        download(ALPINE_URL, tgz)
        val sum = sha256(tgz)
        if (sum != ALPINE_SHA256) {
            tgz.delete()
            throw IOException("Linux-Paket beschädigt (SHA-256 $sum)")
        }
        busyText = "Linux wird entpackt …"
        val staging = File(root(ctx).parentFile, "alpine.partial")
        staging.deleteRecursively()
        staging.mkdirs()
        GZIPInputStream(BufferedInputStream(FileInputStream(tgz))).use { untar(it, staging) }
        tgz.delete()
        File(staging, "etc/resolv.conf").writeText("nameserver 8.8.8.8\nnameserver 1.1.1.1\n")
        File(staging, "etc/hosts").writeText("127.0.0.1 localhost\n::1 localhost\n")
        File(staging, "root").mkdirs()
        File(staging, "tmp").mkdirs()
        root(ctx).deleteRecursively()
        if (!staging.renameTo(root(ctx))) throw IOException("Linux konnte nicht eingerichtet werden")
    }

    /** Writes the token and the system prompt where the Claude session reads them (rewritten at each start). */
    fun writeSecrets(ctx: Context, token: String, system: String) {
        File(root(ctx), TOKEN_FILE).apply { parentFile?.mkdirs(); writeText(token.trim()) }
        File(root(ctx), SYSTEM_FILE).apply { parentFile?.mkdirs(); writeText(system) }
    }

    /** proot command line for `cmd` inside Alpine (same flags as Buddy's Linux). */
    fun builder(ctx: Context, vararg cmd: String): ProcessBuilder {
        val lib = ctx.applicationInfo.nativeLibraryDir
        val tmp = File(ctx.cacheDir, "proot").apply { mkdirs() }
        val args = arrayListOf(
            "$lib/libproot.so", "--kill-on-exit", "--link2symlink", "-0",
            "-r", root(ctx).absolutePath, "-b", "/dev", "-b", "/proc", "-b", "/sys", "-w", "/root",
            "/usr/bin/env", "-i", "HOME=/root", "LANG=C.UTF-8", "TERM=dumb",
            "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        )
        args.addAll(cmd)
        val pb = ProcessBuilder(args)
        pb.environment()["PROOT_LOADER"] = "$lib/libproot-loader.so"
        pb.environment()["PROOT_TMP_DIR"] = tmp.absolutePath
        pb.environment()["LD_LIBRARY_PATH"] = lib
        pb.redirectErrorStream(true)
        return pb
    }

    /** Runs a shell line inside Alpine. Returns (exit code, output); -1 when it ran out of time. */
    fun run(ctx: Context, shell: String, timeoutSec: Long): Pair<Int, String> {
        val p = builder(ctx, "/bin/sh", "-c", shell).start()
        p.outputStream.close()
        val out = ByteArrayOutputStream()
        val reader = Thread {
            try {
                p.inputStream.use { ins ->
                    val buf = ByteArray(8192)
                    while (true) {
                        val n = ins.read(buf)
                        if (n < 0) break
                        synchronized(out) { if (out.size() < 200_000) out.write(buf, 0, n) }
                    }
                }
            } catch (_: IOException) {
            }
        }
        reader.start()
        val done = p.waitFor(timeoutSec, TimeUnit.SECONDS)
        if (!done) p.destroyForcibly()
        reader.join(2000)
        val text = synchronized(out) { String(out.toByteArray(), Charsets.UTF_8) }
        return (if (done) p.exitValue() else -1) to text
    }

    // ------------------------------------------------------------------ download, checksum, tar

    private fun download(url: String, to: File) {
        val con = URL(url).openConnection() as HttpURLConnection
        con.connectTimeout = 20_000
        con.readTimeout = 60_000
        try {
            if (con.responseCode != 200) throw IOException("Download fehlgeschlagen (HTTP ${con.responseCode})")
            con.inputStream.use { ins -> FileOutputStream(to).use { ins.copyTo(it) } }
        } finally {
            con.disconnect()
        }
    }

    private fun sha256(f: File): String {
        val md = MessageDigest.getInstance("SHA-256")
        FileInputStream(f).use { ins ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = ins.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        return md.digest().joinToString("") { "%02x".format(it) }
    }

    /** Minimal tar reader: regular files, directories, symlinks, hard links, GNU long names. Other entries are skipped. */
    private fun untar(input: InputStream, dest: File) {
        val header = ByteArray(512)
        var longName: String? = null
        val destPath = dest.canonicalPath
        while (true) {
            readFully(input, header)
            if (header.all { it == 0.toByte() }) break
            var name = cstr(header, 0, 100)
            val mode = octal(header, 100, 8)
            val size = octal(header, 124, 12)
            val type = header[156].toInt().toChar()
            val link = cstr(header, 157, 100)
            if (String(header, 257, 6, Charsets.US_ASCII).startsWith("ustar")) {
                val prefix = cstr(header, 345, 155)
                if (prefix.isNotEmpty()) name = "$prefix/$name"
            }
            val data = ByteArray(size.toInt())
            readFully(input, data)
            skip(input, (512 - size % 512) % 512)
            if (type == 'L') { longName = String(data, Charsets.UTF_8).trimEnd('\u0000'); continue }
            if (type == 'x' || type == 'g') continue // pax headers: names are plain in Alpine's archive
            if (longName != null) { name = longName; longName = null }
            val target = File(dest, name.trimEnd('/'))
            if (!target.canonicalPath.startsWith(destPath)) continue // never write outside the Linux folder
            when (type) {
                '5' -> target.mkdirs()
                '2' -> {
                    target.parentFile?.mkdirs(); target.delete()
                    Os.symlink(link, target.path)
                }
                '1' -> {
                    target.parentFile?.mkdirs(); target.delete()
                    val src = File(dest, link)
                    if (runCatching { Os.link(src.path, target.path) }.isFailure && src.exists()) src.copyTo(target, overwrite = true)
                }
                '0', '\u0000' -> {
                    target.parentFile?.mkdirs()
                    FileOutputStream(target).use { it.write(data) }
                    target.setReadable(true, false)
                    if (mode and 0x49L != 0L) target.setExecutable(true, false)
                }
            }
        }
    }

    private fun readFully(input: InputStream, buf: ByteArray) {
        var off = 0
        while (off < buf.size) {
            val n = input.read(buf, off, buf.size - off)
            if (n < 0) throw IOException("Archiv unvollständig")
            off += n
        }
    }

    private fun skip(input: InputStream, n: Long) {
        var left = n
        while (left > 0) {
            val s = input.skip(left)
            if (s <= 0) { if (input.read() < 0) throw IOException("Archiv unvollständig"); left-- } else left -= s
        }
    }

    private fun cstr(b: ByteArray, off: Int, len: Int): String {
        var end = off
        while (end < off + len && b[end] != 0.toByte()) end++
        return String(b, off, end - off, Charsets.UTF_8)
    }

    private fun octal(b: ByteArray, off: Int, len: Int): Long {
        val s = cstr(b, off, len).trim()
        return if (s.isEmpty()) 0L else s.toLong(8)
    }
}
