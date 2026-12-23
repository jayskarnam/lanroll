package app.lanroll.android.kit

import app.lanroll.shared.Asset
import app.lanroll.shared.HttpResponse
import app.lanroll.shared.Kind
import app.lanroll.shared.ScannedCode
import app.lanroll.shared.StopReason
import app.lanroll.shared.ThumbSize
import app.lanroll.shared.toHex
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class AppModelTest {
    private val nas = FakeNas()
    private val keys = SoftwareKeys()
    private val photos = FakePhotos()
    private val configFile = tempFile("nas.properties")
    private val storeFile = tempFile("backup.log")
    private var access = true

    private val pin = pinOf(nasCertificate).hex
    private val recovery = "ABCD-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567"
    private val cert = b64(phoneCertificate.certificate.encoded)
    private val sheetJson = """{"nas_fingerprint":"$pin","code":"$recovery"}"""
    private val pairQr = """{"v":1,"addr":"192.168.1.10:8443","fpr":"$pin","code":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","exp":2000}"""
    private val joinQr = """{"v":1,"kind":"nas","addr":"192.168.1.10:8443","fpr":"$pin"}"""
    private val recoverQr = """{"v":1,"kind":"recovery","addr":"192.168.1.10:8443","fpr":"$pin","code":"$recovery"}"""

    private fun model() = AppModel(
        AppDependencies(ConfigStore(configFile), keys, keys, FileSyncStore(storeFile), photos, { access }, { _, _, id -> id(); nas }, { 1_000_000 }),
    )

    private suspend fun paired(sheet: String = "null"): AppModel {
        nas.on("POST /v1/pair") { ok("""{"device_id":"d_1","user_id":"u_1","client_cert":"$cert","recovery_sheet":$sheet}""", 201) }
        val m = model()
        assertTrue(m.pair(m.scan(pairQr) as ScannedCode.Pairing, "  Ana's phone  "), m.state.value.error)
        return m
    }

    private fun asset(id: String, bytes: ByteArray, sha: String = sha256(bytes).toHex()) =
        Asset(id, sha, bytes.size.toLong(), Kind.PHOTO, "x.jpg", null, 0, null, null)

    @Test fun pairingSavesTheNasAndShowsTheSheetOnce() = runBlocking {
        val m = paired(sheetJson)
        assertTrue(m.state.value.paired)
        assertEquals("Ana's phone", m.state.value.deviceName)
        assertFalse(m.state.value.busy)
        val sheet = assertNotNull(m.state.value.sheet)
        assertEquals(recovery, sheet.code)
        assertEquals("192.168.1.10:8443", sheet.address)
        assertTrue(""""kind":"recovery"""" in sheet.qrText)
        assertEquals(16, sheet.fingerprint.split(" ").size)
        assertFalse(recovery in m.state.value.toString(), "the code can't reach a log")
        m.dismissSheet()
        assertNull(m.state.value.sheet)
        assertTrue(model().state.value.paired, "remembered after a restart")
        assertTrue(""""kind":"nas"""" in assertNotNull(m.nasQrText()))
    }

    @Test fun badCodesAndExpiry() {
        val m = model()
        assertNull(m.scan("hello"))
        assertNotNull(m.state.value.error)
        m.dismissError()
        assertNull(m.state.value.error)
        assertNull(m.nasQrText())
        assertFalse(m.isExpired(m.scan(pairQr) as ScannedCode.Pairing))
        assertTrue(m.isExpired(m.scan(pairQr.replace("2000", "999")) as ScannedCode.Pairing))
    }

    @Test fun pairingFailuresLeaveThePhoneUnpaired() = runBlocking {
        val m = model()
        val code = m.scan(pairQr) as ScannedCode.Pairing
        nas.on("POST /v1/pair") { refused(403, "secret_invalid") }
        assertFalse(m.pair(code, "x"))
        assertEquals(ErrorText.message("secret_invalid"), m.state.value.error)
        nas.on("POST /v1/pair") { ok("""{"device_id":"d","user_id":"u","client_cert":"${b64(byteArrayOf(1))}"}""") }
        assertFalse(m.pair(code, "x"))
        nas.on("POST /v1/pair") { HttpResponse.failed("down") }
        assertFalse(m.pair(code, "x"))
        keys.failure = KeyException(KeyException.Reason.NO_SCREEN_LOCK)
        assertFalse(m.pair(code, "x"))
        assertTrue("screen lock" in m.state.value.error!!)
        assertFalse(m.state.value.paired || configFile.exists())
    }

    @Test fun aSavedPairingThatCantBeUsedAsksToPairAgain() = runBlocking {
        paired()
        val saved = ConfigStore(configFile).load()!!
        fun with(address: String = saved.address, certificate: ByteArray = saved.certificate) {
            ConfigStore(configFile).save(PairedConfig(address, saved.fingerprint, "d", "u", "n", certificate))
            assertFalse(model().state.value.paired)
        }
        with(address = "junk")
        with(certificate = byteArrayOf(1))
        keys.delete()
        with()
    }

    @Test fun backsUpEverythingOnce() = runBlocking {
        val m = paired()
        repeat(25) { photos.files["p$it"] = byteArrayOf(it.toByte(), 1) }
        photos.files["empty"] = ByteArray(0)
        photos.files["copy"] = byteArrayOf(3, 1)
        photos.unreadable += "p7"
        m.backUpNow()
        val s = assertNotNull(m.state.value.lastSync)
        assertEquals(listOf(24, 1, 2, 2), listOf(s.uploaded, s.alreadyThere, s.failed, s.remaining))
        assertNull(s.stopped)
        assertEquals(24, nas.assets.size)
        assertEquals(25, m.state.value.backedUp)
        assertEquals(1_000_000, m.state.value.lastSyncAt)
        assertFalse(m.state.value.syncing)
        nas.requests.clear()
        assertEquals(0, m.sync()!!.uploaded)
        assertTrue(nas.requests.all { it.path == "/v1/info" }, "no photo is sent twice")
    }

    @Test fun backupPausesAndNeedsPermissionAndPairing() = runBlocking {
        assertNull(model().sync())
        val m = paired()
        photos.files["a"] = byteArrayOf(1)
        assertEquals(StopReason.CANCELLED, m.sync { true }!!.stopped)
        nas.on("POST /v1/uploads") { HttpResponse.failed("down") }
        assertEquals(StopReason.CONNECTION_LOST, m.sync()!!.stopped)
        assertTrue(m.state.value.paired)
        nas.answers.remove("POST /v1/uploads")
        var again: SyncSummary? = SyncSummary()
        nas.on("POST /v1/approval/nonce") { ok() }
        m.sync { runBlocking { again = m.sync() }; m.stopSync(); false }
        assertNull(again, "one backup at a time")
        access = false
        assertNull(m.sync())
        m.backUpNow()
        assertTrue("Allow Lanroll" in m.state.value.error!!)
    }

    @Test fun saysWhatToUpdateInsteadOfBackingUp() = runBlocking {
        val m = model()
        assertTrue(m.checkNas(), "nothing to check before pairing")
        paired().run {
            photos.files["a"] = byteArrayOf(1)
            nas.on("GET /v1/info") { ok("""{"server_version":"9.0.0","api_versions":[2],"features":[]}""") }
            nas.requests.clear()
            assertNull(sync())
            assertEquals(listOf("/v1/info"), nas.requests.map { it.path }, "nothing is sent")
            assertTrue("Update Lanroll on this phone" in state.value.updateNeeded!!)
            assertFalse(state.value.syncing)
            nas.on("GET /v1/info") { HttpResponse.failed("down") }
            assertFalse(checkNas(), "no answer changes nothing")
            nas.on("GET /v1/info") { ok("""{"server_version":"9.0.1","api_versions":[1,2],"features":[]}""") }
            assertEquals(1, sync()!!.uploaded)
            assertNull(state.value.updateNeeded)
            nas.on("GET /v1/info") { HttpResponse.failed("down") }
            assertTrue(checkNas())
            nas.on("GET /v1/info") { throw CancellationException() }
            assertFailsWith<CancellationException> { checkNas() }
            nas.on("GET /v1/info") { forget(); ok("""{"server_version":"9.0.0","api_versions":[2],"features":[]}""") }
            checkNas()
            assertNull(state.value.updateNeeded, "unpaired meanwhile")
        }
    }

    @Test fun aRemovedPhoneStopsAndForgetsTheNas() = runBlocking {
        val m = paired()
        photos.files["a"] = byteArrayOf(1)
        nas.on("POST /v1/uploads") { refused(401, "revoked") }
        assertEquals(StopReason.PHONE_REMOVED, m.sync()!!.stopped)
        assertFalse(m.state.value.paired)
        assertTrue("removed" in m.state.value.error!!)
        assertNull(keys.connectionKey())
        assertFalse(configFile.exists())
        val again = paired()
        nas.on("GET /v1/devices") { refused(401, "not_paired") }
        assertNull(again.devices())
        assertFalse(again.state.value.paired)
        assertNull(again.trash())
        assertNull(again.thumbnail("a", ThumbSize.SMALL))
    }

    @Test fun joiningWaitsForApproval() = runBlocking {
        val m = model()
        val qr = (m.scan(joinQr) as ScannedCode.Nas).qr
        nas.on("POST /v1/pair/request") { ok("""{"request_id":"r_1","code":"123456"}""", 201) }
        fun status(s: String) = nas.on("GET /v1/pair/status") { ok(s) }
        m.checkJoin()
        assertTrue(m.requestJoin(qr, ""))
        assertEquals("123456", m.state.value.joinRequest?.code)
        status("""{"state":"waiting"}""")
        m.checkJoin()
        nas.on("GET /v1/pair/status") { HttpResponse.failed("down") }
        m.checkJoin()
        assertNotNull(m.state.value.joinRequest, "a dropped connection isn't an answer")
        for (end in listOf("denied", "expired")) {
            status("""{"state":"$end"}""")
            m.checkJoin()
            assertTrue(end.take(4) in m.state.value.error!! || "declined" in m.state.value.error!!)
            assertNull(m.state.value.joinRequest)
            m.requestJoin(qr, "")
        }
        nas.on("GET /v1/pair/status") { refused(429, "rate_limited") }
        m.checkJoin()
        assertNull(m.state.value.joinRequest)
        m.requestJoin(qr, "")
        nas.on("GET /v1/pair/status") { m.cancelJoin(); ok("""{"state":"denied"}""") }
        m.dismissError()
        m.checkJoin()
        assertNull(m.state.value.error, "cancelled meanwhile")
        m.requestJoin(qr, "")
        status("""{"state":"approved","device_id":"d_2","user_id":"u_1","client_cert":"$cert"}""")
        m.checkJoin()
        assertTrue(m.state.value.paired)
        assertEquals("Android phone", m.state.value.deviceName)
    }

    @Test fun recovering() = runBlocking {
        val m = model()
        val sheet = (m.scan(recoverQr) as ScannedCode.Recovery).sheet
        nas.on("POST /v1/recover/check") { ok("""{"user_name":"Ana","devices":[{"id":"d_1","name":"Old","last_seen":5}]}""") }
        assertEquals("Ana", m.checkRecovery(sheet)?.userName)
        nas.on("POST /v1/recover") { ok("""{"device_id":"d_3","user_id":"u_1","client_cert":"$cert","new_recovery_sheet":$sheetJson,"revoked":1}""") }
        assertTrue(m.recover(sheet, setOf("d_9"), "New"))
        assertTrue(""""keep_device_ids":["d_9"]""" in nas.requests.last().body!!.decodeToString())
        assertNotNull(m.state.value.sheet)
        nas.on("POST /v1/recover/check") { refused(403, "locked_out") }
        assertNull(m.checkRecovery(sheet))
    }

    @Test fun dangerousActionsAreSignedAndCancellable() = runBlocking {
        val m = paired()
        val a = asset("a_1", byteArrayOf(1))
        nas.on("DELETE /v1/assets/a_1") { HttpResponse(204) }
        nas.on("POST /v1/trash/purge") { ok("""{"purged":1}""") }
        nas.on("POST /v1/pair/approve") { ok("""{"device_id":"d_2"}""") }
        nas.on("DELETE /v1/devices/d_1") { HttpResponse(204) }
        nas.on("DELETE /v1/devices/d_2") { HttpResponse(204) }
        nas.on("GET /v1/devices") { ok("""[{"id":"d_1","name":"A","created_at":1,"this_device":true},{"id":"d_2","name":"B","created_at":1}]""") }
        nas.on("GET /v1/pair/requests") { ok("""[{"request_id":"r","device_name":"N","code":"111111","created_at":1}]""") }
        val request = m.pendingRequests()!!.single()
        val (me, other) = m.devices()!!
        keys.cancelPrompt = true
        nas.requests.clear()
        assertFalse(m.delete(a) || m.purge(null) || m.approve(request) || m.revoke(other))
        assertNull(m.state.value.error, "cancelling isn't an error")
        assertTrue(nas.requests.all { it.path == "/v1/approval/nonce" }, "nothing is sent without approval")
        keys.cancelPrompt = false
        val actions = listOf<suspend () -> Boolean>({ m.delete(a) }, { m.purge(listOf("a_1")) }, { m.approve(request) }, { m.revoke(other) }, { m.revoke(me) })
        for (action in actions) {
            assertTrue(action())
            assertTrue("Lanroll-Approval" in nas.requests.last().headers)
        }
        assertFalse(m.state.value.paired, "removing this phone forgets the NAS")
    }

    @Test fun readsTheLibrary() = runBlocking {
        val m = paired()
        nas.on("GET /v1/assets") { ok("""{"assets":[],"next_cursor":null}""") }
        nas.on("GET /v1/trash") { ok("[]") }
        nas.on("GET /v1/activity") { ok("""[{"at":1,"event":"paired","detail":""}]""") }
        nas.on("POST /v1/trash/a_1/restore") { HttpResponse(204) }
        nas.on("POST /v1/pair/deny") { HttpResponse(204) }
        nas.on("GET /v1/pair/requests") { ok("""[{"request_id":"r","device_name":"N","code":"111111","created_at":1}]""") }
        assertEquals(0, m.assets(null)?.assets?.size)
        assertEquals(0, m.trash()?.size)
        assertEquals(1, m.activity()?.size)
        assertTrue(m.restore(asset("a_1", byteArrayOf(1))))
        assertTrue(m.deny(m.pendingRequests()!!.single()))
        nas.on("GET /v1/assets/a_1/thumbnail/s") { HttpResponse(200, body = byteArrayOf(9)) }
        assertContentEquals(byteArrayOf(9), m.thumbnail("a_1", ThumbSize.SMALL))
        nas.on("GET /v1/assets/a_1/thumbnail/s") { HttpResponse.failed("down") }
        assertNull(m.thumbnail("a_1", ThumbSize.SMALL))
        nas.on("GET /v1/assets/a_1/thumbnail/s") { throw CancellationException() }
        assertFailsWith<CancellationException> { m.thumbnail("a_1", ThumbSize.SMALL) }
        nas.on("GET /v1/trash") { throw CancellationException() }
        assertFailsWith<CancellationException> { m.trash() }
        Unit
    }

    @Test fun downloadsAreCheckedBeforeTheyAreKept() = runBlocking {
        val m = paired()
        val bytes = ByteArray(9 * 1024 * 1024) { it.toByte() }
        nas.assets["a_1"] = bytes
        val good = MemoryTarget()
        assertTrue(m.download(asset("a_1", bytes)) { good })
        assertContentEquals(bytes, good.bytes.toByteArray())
        assertTrue(good.finished && !good.discarded)
        val damaged = MemoryTarget()
        assertFalse(m.download(asset("a_1", bytes, sha = "0".repeat(64))) { damaged })
        assertTrue(damaged.discarded && !damaged.finished)
        nas.on("GET /v1/assets/a_1/original") { HttpResponse(200, body = byteArrayOf(1)) }
        val short = MemoryTarget()
        assertFalse(m.download(asset("a_1", bytes)) { short })
        assertTrue(short.discarded && short.bytes.size() == 0)
    }
}
