package app.lanroll.android.kit

import app.lanroll.shared.Fingerprint
import app.lanroll.shared.HttpRequest
import app.lanroll.shared.NasAddress
import app.lanroll.shared.ScannedCode
import app.lanroll.shared.ThumbSize
import app.lanroll.shared.toHex
import kotlinx.coroutines.runBlocking
import org.junit.Assume.assumeTrue
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * The app's logic against the real Lanroll server, over real TLS. Skipped unless a simulated NAS runs:
 * `dev/sim-nas.sh start`, then `LANROLL_SIM_QR="$(dev/sim-nas.sh code --new)" ./gradlew :android:testDebugUnitTest`.
 */
class SimulatedNasTest {
    private class Phone {
        val keys = SoftwareKeys()
        val photos = FakePhotos()
        private val config = ConfigStore(tempFile("nas"))
        fun identity() = ClientIdentity(parseCertificate(config.load()!!.certificate), keys.connectionKey()!!)
        val model = AppModel(AppDependencies(config, keys, keys, FileSyncStore(tempFile("log")), photos, { true }))
        val error get() = model.state.value.error
    }

    @Test fun aWholeLife() = runBlocking {
        val qr = System.getenv("LANROLL_SIM_QR").orEmpty()
        assumeTrue("no simulated NAS", qr.isNotEmpty())
        // An emulator calls this computer 10.0.2.2.
        fun local(text: String) = text.replace("10.0.2.2:", "127.0.0.1:")

        // An impostor with another key gets nothing, not even the pairing code.
        val code = Phone().model.scan(local(qr)) as ScannedCode.Pairing
        val wrong = Fingerprint.parse("0".repeat(64))
        assertFalse(Phone().model.pair(code.copy(fingerprint = wrong), "Fooled"))

        // Without a certificate the library is closed.
        val stranger = PinnedTransport(code.address, code.fingerprint) { null }.send(HttpRequest("GET", "/v1/assets"))
        assertTrue(stranger.networkError != null || stranger.status == 401, "status ${stranger.status}")
        val asksVersion = PinnedTransport(code.address, code.fingerprint) { null }.send(HttpRequest("GET", "/v1/info"))
        assertFalse("server_version" in asksVersion.text(), "strangers don't learn the version")

        // Pair and back up: a big file in several chunks, and a duplicate.
        val a = Phone()
        assertTrue(a.model.pair(code, "Phone A"), a.error)
        val oldSheet = assertNotNull(a.model.state.value.sheet)
        assertFalse(Phone().model.pair(code, "Again"), "a pairing code works once")
        val asked = PinnedTransport(code.address, code.fingerprint) { a.identity() }
        assertTrue("\"server_version\":\"" in asked.send(HttpRequest("GET", "/v1/info")).text())
        assertTrue(a.model.checkNas())
        val big = Random.nextBytes(20 * 1024 * 1024 + 7)
        a.photos.files["big"] = big
        a.photos.files["small"] = Random.nextBytes(1000)
        a.photos.files["copy"] = a.photos.files.getValue("small")
        val summary = assertNotNull(a.model.sync())
        assertEquals(listOf(2, 1, 0, 0), summary.run { listOf(uploaded, alreadyThere, failed, remaining) })

        // Browse and download the original.
        val assets = a.model.assets(null)!!.assets
        val bigAsset = assets.single { it.sha256 == sha256(big).toHex() }
        assertContentEquals(byteArrayOf(-1, -40, -1, 1), a.model.thumbnail(bigAsset.id, ThumbSize.MEDIUM))
        val saved = MemoryTarget()
        assertTrue(a.model.download(bigAsset) { saved }, a.error)
        assertContentEquals(big, saved.bytes.toByteArray())

        // Delete needs the approval key; Trash, restore, delete for good.
        a.keys.cancelPrompt = true
        assertFalse(a.model.delete(bigAsset))
        assertEquals(2, a.model.assets(null)!!.assets.size)
        a.keys.cancelPrompt = false
        assertTrue(a.model.delete(bigAsset), a.error)
        assertTrue(a.model.restore(a.model.trash()!!.single()), a.error)
        assertTrue(a.model.delete(bigAsset) && a.model.purge(null), a.error)
        assertEquals(1, a.model.assets(null)!!.assets.size)

        // A second phone joins with approval, sees the library, and is then removed.
        val b = Phone()
        assertTrue(b.model.requestJoin((b.model.scan(a.model.nasQrText()!!) as ScannedCode.Nas).qr, "Phone B"), b.error)
        b.model.checkJoin()
        assertFalse(b.model.state.value.paired)
        val request = a.model.pendingRequests()!!.single()
        assertEquals(b.model.state.value.joinRequest!!.code, request.code)
        assertTrue(a.model.approve(request), a.error)
        b.model.checkJoin()
        assertTrue(b.model.state.value.paired, b.error)
        assertEquals(1, b.model.assets(null)!!.assets.size)
        assertTrue(a.model.revoke(a.model.devices()!!.single { !it.thisDevice }), a.error)
        assertNull(b.model.assets(null), "a removed phone is refused at once")

        // Phone A is lost: the sheet pairs a new one, cuts A off, and works only once.
        val c = Phone()
        val sheet = (c.model.scan(oldSheet.qrText) as ScannedCode.Recovery).sheet
        assertTrue(c.model.checkRecovery(sheet)!!.userName.startsWith("Test"), c.error)
        assertTrue(c.model.recover(sheet, emptySet(), "Phone C"), c.error)
        assertEquals(1, c.model.assets(null)!!.assets.size)
        assertNull(a.model.assets(null), "the lost phone is refused")
        assertNull(Phone().model.checkRecovery(sheet), "a used sheet is refused")
        assertEquals(NasAddress.parse(c.model.state.value.sheet!!.address), code.address)
    }
}
