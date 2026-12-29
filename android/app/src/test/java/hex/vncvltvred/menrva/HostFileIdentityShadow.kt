package hex.vncvltvred.menrva

import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import android.system.StructStat
import android.system.StructTimespec
import java.io.FileDescriptor
import java.io.IOException
import java.nio.file.AccessDeniedException
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.NoSuchFileException
import java.nio.file.Path
import java.nio.file.Paths
import java.nio.file.attribute.FileTime
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.util.ReflectionHelpers

/**
 * Test-only stat bridge for the two Linux-host file-identity integration tests.
 *
 * Robolectric 4.16.1's ShadowLinux returns zero device/inode and fstat(null).
 * Use actual host metadata instead: lstat never follows a symlink, while fstat
 * follows the Linux procfs link for the live host descriptor, not its original
 * filename. A rename, unlink or same-size replacement cannot retarget the fd.
 * No identity fallback: an unavailable host stat fails the test's admission.
 */
@Implements(Os::class, minSdk = 27)
class HostFileIdentityShadow {
    companion object {
        @JvmStatic
        @Implementation
        fun lstat(path: String): StructStat =
            hostStat("lstat", Paths.get(path), LinkOption.NOFOLLOW_LINKS)

        @JvmStatic
        @Implementation
        fun fstat(fd: FileDescriptor): StructStat {
            if (!fd.valid()) throw ErrnoException("fstat", OsConstants.EBADF)
            // Robolectric's ShadowParcelFileDescriptor also gets this actual
            // JVM FileDescriptor field; it owns a real RandomAccessFile.
            val number = ReflectionHelpers.getField<Int>(fd, "fd")
            if (number < 0) throw ErrnoException("fstat", OsConstants.EBADF)
            return hostStat("fstat", Paths.get("/proc/self/fd", number.toString()))
        }

        private fun hostStat(op: String, path: Path, vararg links: LinkOption): StructStat {
            val info = try {
                Files.readAttributes(path, "unix:dev,ino,mode,nlink,uid,gid,size,lastAccessTime,lastModifiedTime,ctime", *links)
            } catch (failure: NoSuchFileException) {
                throw ErrnoException(op, if (op == "fstat") OsConstants.EBADF else OsConstants.ENOENT, failure)
            } catch (failure: AccessDeniedException) {
                throw ErrnoException(op, OsConstants.EACCES, failure)
            } catch (failure: IOException) {
                throw ErrnoException(op, OsConstants.EIO, failure)
            }
            fun number(field: String) = info.getValue(field) as Number
            fun time(field: String): StructTimespec {
                val instant = (info.getValue(field) as FileTime).toInstant()
                return StructTimespec(instant.epochSecond, instant.nano.toLong())
            }
            // rdev, preferred block size and block count are not exposed by the
            // JDK Unix view and are unused by these regular-file/directory tests.
            return StructStat(
                number("dev").toLong(), number("ino").toLong(), number("mode").toInt(),
                number("nlink").toLong(), number("uid").toInt(), number("gid").toInt(),
                0L, number("size").toLong(), time("lastAccessTime"),
                time("lastModifiedTime"), time("ctime"), 0L, 0L,
            )
        }
    }
}
