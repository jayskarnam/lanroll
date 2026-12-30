package app.lanroll.shared

import kotlin.io.encoding.Base64
import kotlin.io.encoding.ExperimentalEncodingApi
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

@OptIn(ExperimentalEncodingApi::class)
class ClientTest {
    private val cert = Base64.encode("CERT".encodeToByteArray())
    private val phone = NewPhone("Ana's iPhone", "CONN".encodeToByteArray(), "APPR".encodeToByteArray())
    private val sheetJson = """{"nas_fingerprint":"$FPR","code":"$RCODE"}"""

    private fun client(signer: ApprovalSigner = RecordingSigner(), reply: (HttpRequest) -> HttpResponse) =
        ScriptedTransport(reply).let { it to LanrollClient(it, signer, fakeSha) }

    private fun HttpRequest.json() = Js.obj(body!!.decodeToString())

    @Test
    fun firstPairingSendsKeysAndReturnsTheSheet() = runSuspend {
        val (t, c) = client { ok("""{"device_id":"d_1","user_id":"u_1","client_cert":"$cert","recovery_sheet":$sheetJson}""") }
        val p = c.pair(PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), phone)
        assertEquals("d_1", p.deviceId)
        assertEquals("u_1", p.userId)
        assertContentEquals("CERT".encodeToByteArray(), p.clientCert)
        assertEquals(RecoverySheet(Fingerprint.parse(FPR), RecoveryCode.parse(RCODE)), p.recoverySheet)
        val r = t.requests.single()
        assertEquals("POST" to "/v1/pair", r.method to r.path)
        assertEquals("application/json", r.headers["Content-Type"])
        val body = r.json()
        assertEquals("ABCDEFGHIJKLMNOPQRSTUVWXYZ", body.string("pairing_secret"))
        assertEquals("Ana's iPhone", body.string("device_name"))
        assertEquals(Base64.encode("CONN".encodeToByteArray()), body.string("connection_pubkey"))
        assertEquals(Base64.encode("APPR".encodeToByteArray()), body.string("approval_pubkey"))
    }

    @Test
    fun laterPhonesGetNoSheet() = runSuspend {
        val (_, c) = client { ok("""{"device_id":"d_2","user_id":"u_1","client_cert":"$cert"}""") }
        assertNull(c.pair(PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), phone).recoverySheet)
    }

    @Test
    fun newPhoneRequestAndStatus() = runSuspend {
        var state = """{"state":"waiting"}"""
        val (t, c) = client { r ->
            if (r.path == "/v1/pair/request") ok("""{"request_id":"r_1","code":"123456"}""", 201) else ok(state)
        }
        assertEquals(PairRequestCreated("r_1", "123456"), c.requestPairing(phone))
        assertEquals(PairStatus.Waiting, c.pairStatus("r_1"))
        assertEquals("/v1/pair/status?request_id=r_1", t.requests.last().path)
        state = """{"state":"denied"}"""
        assertEquals(PairStatus.Denied, c.pairStatus("r_1"))
        state = """{"state":"expired"}"""
        assertEquals(PairStatus.Expired, c.pairStatus("r_1"))
        state = """{"state":"approved","device_id":"d_3","user_id":"u_1","client_cert":"$cert"}"""
        val approved = assertIs<PairStatus.Approved>(c.pairStatus("r_1"))
        assertEquals("d_3" to "u_1", approved.deviceId to approved.userId)
        assertContentEquals("CERT".encodeToByteArray(), approved.clientCert)
        state = """{"state":"maybe"}"""
        assertFailsWith<FormatException> { c.pairStatus("r_1") }
    }

    @Test
    fun recoveryChecksThenRecovers() = runSuspend {
        val (t, c) = client { r ->
            when (r.path) {
                "/v1/recover/check" -> ok("""{"user_name":"Ana","devices":[{"id":"d_1","name":"Old","last_seen":5},{"id":"d_2","name":"iPad","last_seen":null}]}""")
                else -> ok("""{"device_id":"d_9","user_id":"u_1","client_cert":"$cert","new_recovery_sheet":$sheetJson,"revoked":1}""")
            }
        }
        val code = RecoveryCode.parse(RCODE)
        val check = c.checkRecovery(code)
        assertEquals(RecoveryCheck("Ana", listOf(DeviceSummary("d_1", "Old", 5), DeviceSummary("d_2", "iPad", null))), check)
        assertEquals(RCODE, t.requests[0].json().string("recovery_secret"))
        val rec = c.recover(code, phone, keepDeviceIds = listOf("d_2"))
        assertEquals("d_9", rec.deviceId)
        assertEquals("u_1", rec.userId)
        assertEquals(1, rec.revoked)
        assertEquals(RCODE, rec.newSheet.code.value)
        assertContentEquals("CERT".encodeToByteArray(), rec.clientCert)
        assertEquals("""["d_2"]""", t.requests[1].json()["keep_device_ids"].toString())
    }

    @Test
    fun recoveryWithoutANewSheetIsAnError() = runSuspend {
        val (_, c) = client { ok("""{"device_id":"d_9","user_id":"u_1","client_cert":"$cert","revoked":1}""") }
        assertFailsWith<FormatException> { c.recover(RecoveryCode.parse(RCODE), phone) }
    }

    @Test
    fun approvalsAreSignedOverTheExactRequest() = runSuspend {
        val signer = RecordingSigner()
        val (t, c) = client(signer) { r ->
            when (r.path) {
                "/v1/approval/nonce" -> ok("""{"nonce":"Tk9OQ0U=","expires_in":60}""")
                "/v1/pair/approve" -> ok("""{"device_id":"d_3"}""")
                else -> HttpResponse(204)
            }
        }
        assertEquals("d_3", c.approve("r_1", "123456"))
        val approve = t.requests.last()
        val body = approve.body!!
        assertEquals("lanroll-approval-v1\nPOST\n/v1/pair/approve\n${fakeHashHex(body)}\nTk9OQ0U=", signer.signed.single())
        assertEquals(Base64.encode("sig".encodeToByteArray()), approve.headers["Lanroll-Approval"])
        assertEquals("Tk9OQ0U=", approve.headers["Lanroll-Nonce"])

        c.revoke("d_1")
        c.delete("a_1")
        assertEquals("DELETE /v1/assets/a_1", t.requests.last().let { "${it.method} ${it.path}" })
        assertEquals("lanroll-approval-v1\nDELETE\n/v1/assets/a_1\n${fakeHashHex(ByteArray(0))}\nTk9OQ0U=", signer.signed.last())
        assertEquals("lanroll-approval-v1\nDELETE\n/v1/devices/d_1\n${fakeHashHex(ByteArray(0))}\nTk9OQ0U=", signer.signed[1])
        // Every signed request fetched its own nonce first.
        assertEquals(3, t.requests.count { it.path == "/v1/approval/nonce" })
    }

    @Test
    fun cancellingFaceIdSendsNothing() = runSuspend {
        val (t, c) = client(RecordingSigner(cancel = true)) { ok("""{"nonce":"Tk9OQ0U=","expires_in":60}""") }
        assertFailsWith<ApprovalCancelled> { c.delete("a_1") }
        assertEquals(listOf("/v1/approval/nonce"), t.requests.map { it.path })
    }

    @Test
    fun purgeSomeOrAll() = runSuspend {
        val (t, c) = client { r -> if (r.path == "/v1/approval/nonce") ok("""{"nonce":"n"}""") else ok("""{"purged":2}""") }
        assertEquals(2, c.purge(listOf("a_1", "a_2")))
        assertEquals("""{"ids":["a_1","a_2"]}""", t.requests.last().body!!.decodeToString())
        c.purge(null)
        assertEquals("""{"all":true}""", t.requests.last().body!!.decodeToString())
    }

    @Test
    fun phonesActivityAndRequests() = runSuspend {
        val (t, c) = client { r ->
            when {
                r.path == "/v1/devices" -> ok("""[{"id":"d_1","name":"iPhone","created_at":1,"last_seen":2,"this_device":true},{"id":"d_2","name":"iPad","created_at":3,"last_seen":null,"this_device":false}]""")
                r.path == "/v1/pair/requests" -> ok("""[{"request_id":"r_1","device_name":"New","code":"123456","created_at":9}]""")
                r.path.startsWith("/v1/activity") -> ok("""[{"at":5,"event":"device_paired","detail":"d_2"}]""")
                else -> HttpResponse(204)
            }
        }
        assertEquals(listOf(Device("d_1", "iPhone", 1, 2, true), Device("d_2", "iPad", 3, null, false)), c.devices())
        assertEquals(listOf(PendingRequest("r_1", "New", "123456", 9)), c.pendingRequests())
        assertEquals(listOf(ActivityEvent(5, "device_paired", "d_2")), c.activity())
        assertEquals("/v1/activity", t.requests.last().path)
        c.activity(since = 4)
        assertEquals("/v1/activity?since=4", t.requests.last().path)
        c.deny("r_1")
        assertEquals("""{"request_id":"r_1"}""", t.requests.last().body!!.decodeToString())
    }

    @Test
    fun nasInfoAndCompatibility() = runSuspend {
        var reply = ok("""{"server_version":"1.2.0","api_versions":[1,2],"features":["albums"],"later":true}""")
        val (t, c) = client { reply }
        val info = c.nasInfo()
        assertEquals("GET /v1/info", t.requests.last().let { "${it.method} ${it.path}" })
        assertEquals(NasInfo("1.2.0", listOf(1, 2), setOf("albums")), info)
        assertTrue(info.supports("albums"))
        assertFalse(info.supports("maps"))
        assertEquals(NasCompatibility.OK, info.compatibility)
        assertEquals(NasCompatibility.APP_TOO_OLD, info.copy(apiVersions = listOf(2, 3)).compatibility)
        assertEquals(NasCompatibility.NAS_TOO_OLD, info.copy(apiVersions = listOf(1)).compatibilityWith(setOf(2, 3)))

        reply = HttpResponse(404, body = """{"error":"not_found","message":""}""".encodeToByteArray())
        assertEquals(NasInfo.BEFORE_INFO, c.nasInfo())
        assertEquals(NasCompatibility.OK, NasInfo.BEFORE_INFO.compatibility)

        reply = HttpResponse(401, body = """{"error":"revoked","message":""}""".encodeToByteArray())
        assertTrue(assertFailsWith<LanrollException> { c.nasInfo() }.phoneRemoved)
        for (bad in listOf(
            """{"server_version":"1","api_versions":[],"features":[]}""",
            """{"server_version":"1","api_versions":["1"],"features":[]}""",
            """{"server_version":"1","api_versions":[[]],"features":[]}""",
            """{"server_version":"1","api_versions":[1.5],"features":[]}""",
            """{"server_version":"1","api_versions":[1],"features":[1]}""",
            """{"server_version":"1","api_versions":[1],"features":[{}]}""",
            """{"api_versions":[1],"features":[]}""",
        )) {
            reply = ok(bad)
            assertFailsWith<FormatException>(bad) { c.nasInfo() }
        }
    }

    @Test
    fun libraryAndTrash() = runSuspend {
        val asset = """{"id":"a_1","sha256":"ab","size":10,"kind":"video","filename":"IMG.MOV","taken_at":null,"created_at":7}"""
        val trashed = """{"id":"a_2","sha256":"cd","size":3,"kind":"photo","filename":"x.jpg","taken_at":4,"created_at":7,"trashed_at":8,"purge_at":9}"""
        val (t, c) = client { r ->
            when {
                r.path.startsWith("/v1/assets?") -> ok("""{"assets":[$asset],"next_cursor":"k:1"}""")
                r.path == "/v1/assets/a_1" -> ok(asset)
                r.path == "/v1/trash" -> ok("[$trashed]")
                r.path.endsWith("/original") -> HttpResponse(206, body = "bytes".encodeToByteArray())
                else -> HttpResponse(204)
            }
        }
        val page = c.assets()
        assertEquals("k:1", page.nextCursor)
        assertEquals("/v1/assets?limit=100", t.requests.last().path)
        c.assets(cursor = "k:1 x", limit = 5)
        assertEquals("/v1/assets?limit=5&cursor=k%3A1%20x", t.requests.last().path)
        val a = c.asset("a_1")
        assertEquals(Asset("a_1", "ab", 10, Kind.VIDEO, "IMG.MOV", null, 7, null, null), a)
        assertEquals("Asset(a_1)", a.toString())
        assertEquals(Asset("a_2", "cd", 3, Kind.PHOTO, "x.jpg", 4, 7, 8, 9), c.trash().single())
        assertContentEquals("bytes".encodeToByteArray(), c.original("a_1"))
        assertNull(t.requests.last().headers["Range"])
        c.original("a_1", from = 5)
        assertEquals("bytes=5-", t.requests.last().headers["Range"])
        c.original("a_1", from = 0, toInclusive = 9)
        assertEquals("bytes=0-9", t.requests.last().headers["Range"])
        c.restore("a_2")
        assertEquals("POST /v1/trash/a_2/restore", t.requests.last().let { "${it.method} ${it.path}" })
    }

    @Test
    fun uploadCalls() = runSuspend {
        var begin = """{"upload_id":"p_1","offset":0}"""
        val (t, c) = client { r ->
            when {
                r.path == "/v1/uploads" -> ok(begin)
                r.method == "PATCH" -> ok("""{"offset":4}""")
                r.method == "HEAD" -> HttpResponse(204, mapOf("upload-offset" to "3", "upload-length" to "4"))
                r.path.endsWith("/complete") -> ok("""{"asset_id":"a_1"}""")
                r.path.contains("/thumbnail/") && r.method == "GET" -> err(404, "not_found")
                else -> HttpResponse(204)
            }
        }
        assertEquals(UploadStart.Started("p_1", 0), c.beginUpload("ab", 4, "x.jpg", 5, Kind.PHOTO))
        val b = t.requests.last().json()
        assertEquals(listOf("ab", "x.jpg", "photo"), listOf(b.string("sha256"), b.string("filename"), b.string("kind")))
        assertEquals(4L to 5L, b.long("size") to b.long("taken_at"))
        begin = """{"asset_id":"a_1","duplicate":true}"""
        assertEquals(UploadStart.AlreadyThere("a_1"), c.beginUpload("ab", 4, "x.jpg", null, Kind.PHOTO))
        begin = """{"duplicate":true,"deleted":true}"""
        assertEquals(UploadStart.DeletedOnNas, c.beginUpload("ab", 4, "x.jpg", null, Kind.PHOTO))

        assertEquals(4, c.appendUpload("p_1", 0, "data".encodeToByteArray()))
        val patch = t.requests.last()
        assertEquals("0", patch.headers["Upload-Offset"])
        assertEquals("application/octet-stream", patch.headers["Content-Type"])
        assertEquals(3, c.uploadOffset("p_1"))
        assertEquals("a_1", c.completeUpload("p_1"))
        c.putThumbnail("a_1", ThumbSize.SMALL, byteArrayOf(-1, -40, -1))
        assertEquals("PUT /v1/assets/a_1/thumbnail/s image/jpeg", t.requests.last().let { "${it.method} ${it.path} ${it.headers["Content-Type"]}" })
        assertNull(c.thumbnail("a_1", ThumbSize.MEDIUM))
    }

    @Test
    fun missingUploadOffsetHeaderIsAnError() = runSuspend {
        val (_, c) = client { HttpResponse(204) }
        assertFailsWith<FormatException> { c.uploadOffset("p_1") }
    }

    @Test
    fun thumbnailErrorsOtherThanMissingAreThrown() = runSuspend {
        val (_, c) = client { r -> if (r.path.endsWith("/m")) err(403, "revoked") else HttpResponse(200, body = byteArrayOf(1)) }
        assertContentEquals(byteArrayOf(1), c.thumbnail("a_1", ThumbSize.SMALL))
        assertTrue(assertFailsWith<LanrollException> { c.thumbnail("a_1", ThumbSize.MEDIUM) }.phoneRemoved)
    }

    @Test
    fun errorsAndBadResponsesSurface() = runSuspend {
        var reply = err(403, "secret_invalid")
        val (_, c) = client { reply }
        val e = assertFailsWith<LanrollException> { c.pair(PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), phone) }
        assertEquals(403 to "secret_invalid", e.status to e.code)
        reply = ok("""{"device_id":"d_1"}""")
        assertFailsWith<FormatException> { c.pair(PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), phone) }
        reply = ok("""{"device_id":"d_1","user_id":"u","client_cert":"!!!"}""")
        assertFailsWith<FormatException> { c.pair(PairingCode.parse("ABCDEFGHIJKLMNOPQRSTUVWXYZ"), phone) }
        reply = ok("""{"id":"a"}""")
        assertFailsWith<FormatException> { c.devices() }
        reply = ok("[1]")
        assertFailsWith<FormatException> { c.devices() }
        reply = ok("""{"assets":[{"id":"a","sha256":"x","size":1,"kind":"gif","filename":"f","created_at":1}]}""")
        assertFailsWith<FormatException> { c.assets() }
    }

    @Test
    fun hugeChunksAreRefusedBeforeSending() = runSuspend {
        assertEquals(64L * 1024 * 1024, MAX_CHUNK_BYTES)
        val (t, c) = client { HttpResponse(204) }
        assertFailsWith<IllegalArgumentException> { c.appendUpload("p", 0, ByteArray(MAX_CHUNK_BYTES.toInt() + 1)) }
        assertTrue(t.requests.isEmpty())
    }

    @Test
    fun helpers() {
        assertEquals("00ff10", byteArrayOf(0, -1, 16).toHex())
        assertEquals("a-Z_0.~%2F%C3%A9", encodeQuery("a-Z_0.~/é"))
        assertEquals("x\nPOST\n/p\nhh\nn", approvalMessage("POST", "/p", "hh", "n").decodeToString().replace("lanroll-approval-v1", "x"))
    }
}
