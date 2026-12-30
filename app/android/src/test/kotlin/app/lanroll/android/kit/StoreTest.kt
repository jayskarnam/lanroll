package app.lanroll.android.kit

import app.lanroll.shared.FormatException
import app.lanroll.shared.ItemState
import app.lanroll.shared.LanrollException
import app.lanroll.shared.NasCompatibility
import app.lanroll.shared.StopReason
import app.lanroll.shared.TransportException
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class StoreTest {
    @Test fun everyStateSurvivesARestart() {
        val file = tempFile("backup.log")
        val states = mapOf(
            "a" to ItemState.Hashed("h1"),
            "b" to ItemState.Uploading("h2", "p_1"),
            "c" to ItemState.Uploaded("h3", "a_1", thumbnailsDone = false),
            "d" to ItemState.Uploaded("h4", "a_2", thumbnailsDone = true),
            "e" to ItemState.DeletedOnNas("h5"),
        )
        FileSyncStore(file).run {
            states.forEach { (id, s) -> put(id, s) }
            put("gone", ItemState.Hashed("x"))
            remove("gone")
            remove("never there")
        }
        repeat(2) {
            val again = FileSyncStore(file)
            states.forEach { (id, s) -> assertEquals(s, again.get(id)) }
            assertNull(again.get("gone"))
            assertEquals(2, again.finishedCount)
            assertTrue(again.isFinished("d"))
            assertFalse(again.isFinished("c") || again.isFinished("gone"))
        }
        assertEquals(5, file.readLines().size, "opening the file tidies it")
        FileSyncStore(file).clear()
        assertNull(FileSyncStore(file).get("a"))
    }

    @Test fun aLineCutShortByACrashIsIgnored() {
        val file = tempFile("backup.log")
        FileSyncStore(file).put("a", ItemState.Hashed("h1"))
        file.appendText("b\tuploading\th2")
        val store = FileSyncStore(file)
        assertEquals(ItemState.Hashed("h1"), store.get("a"))
        assertNull(store.get("b"))
        store.put("c", ItemState.Hashed("h3"))
        assertEquals(ItemState.Hashed("h3"), FileSyncStore(file).get("c"))
    }

    @Test fun configSurvivesARestartAndDamage() {
        val file = tempFile("nas.properties")
        val store = ConfigStore(file)
        assertNull(store.load())
        store.save(PairedConfig("192.168.1.10:8443", "f", "d_1", "u_1", "Ana's phone", byteArrayOf(1, 2)))
        val c = assertNotNull(store.load())
        assertEquals("Ana's phone", c.deviceName)
        assertContentEquals(byteArrayOf(1, 2), c.certificate)
        file.writeText(file.readText().replace("certificate=", "certificate=!"))
        assertNull(store.load())
        file.writeText("address=x")
        assertNull(store.load())
        store.clear()
        assertFalse(file.exists())
    }

    @Test fun filenamesFitTheNasRules() {
        fun clean(s: String) = SyncCoordinator.cleanFilename(s)
        assertEquals("IMG_1.jpg", clean("IMG_1.jpg"))
        assertEquals("a_b_c_.jpg", clean("a/b\\c\n.jpg"))
        assertEquals("unnamed", clean(""))
        for (long in listOf("x".repeat(300) + ".jpg", "é".repeat(300) + ".jpg", "😀".repeat(100) + ".jpg", "y".repeat(400))) {
            val c = clean(long)
            assertTrue(c.encodeToByteArray().size in 250..255, c)
            assertEquals(c, c.encodeToByteArray().decodeToString())
            assertEquals(long.endsWith(".jpg"), c.endsWith(".jpg"))
        }
    }

    @Test fun everyErrorHasAMessageForPeople() {
        val codes = LanrollException.KNOWN.map { ErrorText.message(LanrollException(400, it, "")) }
        val others = KeyException.Reason.entries.map { ErrorText.message(KeyException(it)) } +
            listOf(TransportException("x"), FormatException("x"), DamagedDownload(), IllegalStateException("secret")).map { ErrorText.message(it) }
        (codes + others).forEach { assertTrue(it.length > 15 && "secret" !in it, it) }
        assertNull(ErrorText.message(null as StopReason?))
        assertNull(ErrorText.message(NasCompatibility.OK))
        assertTrue("on your NAS is too old" in ErrorText.message(NasCompatibility.NAS_TOO_OLD)!!)
        assertTrue("this app is too old" in ErrorText.message(NasCompatibility.APP_TOO_OLD)!!)
        StopReason.entries.forEach { assertNotNull(ErrorText.message(it)) }
    }
}
