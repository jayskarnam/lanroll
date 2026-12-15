package io.github.jayskarnam.lanroll.shared

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

class SyncEngineTest {
    private val nas = FakeNas()
    private val media = FakeMedia(mutableMapOf("one" to ByteArray(10) { it.toByte() }, "two" to ByteArray(3) { 7 }))
    private val store = MemoryStore()
    private val client = LanrollClient(nas, RecordingSigner(), fakeSha)
    private fun engine(chunk: Int = 4) = SyncEngine(client, media, store, chunk)

    @Test
    fun uploadsInChunksThenThumbnails() = runSuspend {
        val progress = mutableListOf<String>()
        val report = engine().sync(listOf(media.item("one"), media.item("two")), { i, n, sent, size -> progress += "$i/$n $sent/$size" })
        assertEquals(SyncReport(uploaded = 2, bytesSent = 13), report)
        assertEquals(listOf("0/2 4/10", "0/2 8/10", "0/2 10/10", "1/2 3/3"), progress)
        assertEquals(3, nas.requests.count { it.startsWith("PATCH /v1/uploads/p_1") })
        assertEquals(2, nas.assets.size)
        val done = assertIs<ItemState.Uploaded>(store.map["one"])
        assertTrue(done.thumbnailsDone && done.finished)
        assertEquals(4, nas.thumbnails.size)
        assertTrue(nas.thumbnails.keys.containsAll(listOf("${done.assetId}-s", "${done.assetId}-m")))
    }

    @Test
    fun finishedItemsAreSkippedWithoutTalkingToTheNas() = runSuspend {
        engine().sync(listOf(media.item("one")))
        nas.requests.clear()
        val report = engine().sync(listOf(media.item("one")))
        assertEquals(SyncReport(), report)
        assertTrue(nas.requests.isEmpty())
        assertEquals(1, media.hashed)
    }

    @Test
    fun duplicatesAndDeletedItemsAreNotSent() = runSuspend {
        nas.assets[fakeHashHex(media.files.getValue("one"))] = "a_9"
        nas.purged += fakeHashHex(media.files.getValue("two"))
        val report = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(SyncReport(alreadyThere = 1, skippedDeletedOnNas = 1), report)
        assertTrue(nas.requests.none { it.startsWith("PATCH") })
        assertEquals("a_9", assertIs<ItemState.Uploaded>(store.map["one"]).assetId)
        assertTrue(store.map.getValue("two").finished)
        assertIs<ItemState.DeletedOnNas>(store.map["two"])
        // Thumbnails are still sent for an item another phone uploaded.
        assertEquals(setOf("a_9-s", "a_9-m"), nas.thumbnails.keys)
    }

    @Test
    fun resumesAfterTheConnectionDrops() = runSuspend {
        nas.dropAfter = 2 // begin and one PATCH succeed; the second PATCH fails
        val first = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(StopReason.CONNECTION_LOST, first.stoppedBecause)
        assertIs<ItemState.Uploading>(store.map["one"])
        assertEquals(4, nas.uploads.values.single().data.size)

        nas.dropAfter = null
        nas.requests.clear()
        val second = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(SyncReport(uploaded = 2, bytesSent = 9), second)
        // It carried on from byte 4 instead of starting again, and didn't hash again.
        assertEquals("PATCH /v1/uploads/p_1", nas.requests[1])
        assertEquals(2, media.hashed)
    }

    @Test
    fun recoversWhenAChunkLandedButItsAnswerWasLost() = runSuspend {
        nas.loseNextPatchAnswer = true
        val report = engine().sync(listOf(media.item("one")))
        assertEquals(1, report.uploaded)
        assertTrue("HEAD /v1/uploads/p_1" in nas.requests)
        assertEquals(1, nas.assets.size)
    }

    @Test
    fun aFileThatChangedIsHashedAgainNextTime() = runSuspend {
        nas.intercept = { r -> if (r.path.endsWith("/complete")) err(422, "hash_mismatch") else null }
        val report = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(2, report.failed)
        assertNull(store.map["one"])
        nas.intercept = null
        nas.uploads.clear()
        assertEquals(2, engine().sync(listOf(media.item("one"), media.item("two"))).uploaded)
        assertEquals(4, media.hashed)
    }

    @Test
    fun aRevokedPhoneStopsAtOnce() = runSuspend {
        nas.intercept = { err(403, "revoked") }
        val report = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(StopReason.PHONE_REMOVED, report.stoppedBecause)
        assertEquals(1, nas.requests.size)
    }

    @Test
    fun otherErrorsSkipTheItemAndCarryOn() = runSuspend {
        nas.intercept = { r -> if (r.method == "POST" && r.path == "/v1/uploads" && nas.requests.size == 1) err(409, "upload_busy") else null }
        val report = engine().sync(listOf(media.item("one"), media.item("two")))
        assertEquals(1 to 1, report.failed to report.uploaded)
    }

    @Test
    fun badServerAnswersCountAsFailures() = runSuspend {
        nas.intercept = { r -> if (r.path == "/v1/uploads") ok("{}") else null }
        assertEquals(2, engine().sync(listOf(media.item("one"), media.item("two"))).failed)
    }

    @Test
    fun aFileShorterThanReportedFails() = runSuspend {
        val item = media.item("one").copy(size = 12)
        nas.intercept = { r -> if (r.path == "/v1/uploads") ok("""{"upload_id":"p_x","offset":0}""") else if (r.method == "PATCH") ok("""{"offset":${r.headers["Upload-Offset"]!!.toLong() + r.body!!.size}}""") else null }
        assertEquals(1, engine().sync(listOf(item)).failed)
    }

    @Test
    fun stopsWhenAskedBetweenItemsOrChunks() = runSuspend {
        var checks = 0
        val stopBetweenChunks = engine().sync(listOf(media.item("one"), media.item("two")), shouldStop = { ++checks > 2 })
        assertEquals(StopReason.CANCELLED, stopBetweenChunks.stoppedBecause)
        assertIs<ItemState.Uploading>(store.map["one"])
        val stopAtStart = engine().sync(listOf(media.item("two")), shouldStop = { true })
        assertEquals(SyncReport(stoppedBecause = StopReason.CANCELLED), stopAtStart)
    }

    @Test
    fun thumbnailProblemsAreRetriedLater() = runSuspend {
        nas.intercept = { r -> if (r.method == "PUT") err(500, "internal") else null }
        engine().sync(listOf(media.item("one")))
        val state = assertIs<ItemState.Uploaded>(store.map["one"])
        assertFalse(state.thumbnailsDone || state.finished)

        nas.intercept = null
        nas.requests.clear()
        assertEquals(SyncReport(), engine().sync(listOf(media.item("one"))))
        assertEquals(2, nas.requests.size) // just the two thumbnails
        assertTrue(assertIs<ItemState.Uploaded>(store.map["one"]).thumbnailsDone)
    }

    @Test
    fun revokedWhileSendingThumbnailsStops() = runSuspend {
        nas.intercept = { r -> if (r.method == "PUT") err(403, "revoked") else null }
        assertEquals(StopReason.PHONE_REMOVED, engine().sync(listOf(media.item("one"))).stoppedBecause)
    }

    @Test
    fun missingOrOversizedThumbnailsAreSkipped() = runSuspend {
        media.thumbnailBytes = ByteArray(MAX_THUMBNAIL_BYTES + 1)
        engine().sync(listOf(media.item("one")))
        media.thumbnailBytes = null
        engine().sync(listOf(media.item("two")))
        assertTrue(nas.thumbnails.isEmpty())
        assertTrue(store.map.values.all { it.finished })
    }

    @Test
    fun chunkSizeMustFitTheServerLimit() {
        assertFailsWith<IllegalArgumentException> { engine(chunk = 0) }
        SyncEngine(client, media, store, MAX_CHUNK_BYTES.toInt())
    }

    @Test
    fun restorePlanSkipsWhatThePhoneHas() {
        fun a(id: String, sha: String) = Asset(id, sha, 1, Kind.PHOTO, "f", null, 0, null, null)
        val nasItems = listOf(a("a_1", "x"), a("a_2", "y"), a("a_3", "y"), a("a_4", "z"))
        assertEquals(listOf("a_2", "a_4"), missingOnPhone(nasItems, setOf("x")).map { it.id })
    }

    @Test
    fun unreadableItemsFailWithoutStoppingTheRun() = runSuspend {
        media.unreadable += "one"
        media.unreadable += "read:two"
        assertEquals(2, engine().sync(listOf(media.item("one"), media.item("two"))).failed)
        assertTrue(nas.requests.none { it.startsWith("PATCH") })
    }

    @Test
    fun itemsHideFilenames() {
        assertEquals("LocalItem(one)", media.item("one").toString())
    }
}
